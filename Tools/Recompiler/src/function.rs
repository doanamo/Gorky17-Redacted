//! One x86 function -> one C function.
//!
//! Instructions are emitted in address order. Jumps inside the function become `goto` to a label
//! (`L_00401234`), placed only where something jumps to. Calls push the return address on the
//! guest stack and call the C function (`f_00401234`), or `dispatch()` for indirect calls.
//! A jump to another function's entry is a tail call: call it, then return.
//! Anything not translatable yet becomes `rt_fatal(...)` in the code and an error in the result,
//! so a whole program can be generated and the gaps counted.
//!
//! Flags: each C function keeps them in a local `Flags f`. Compiled code never passes flags
//! between functions, but a few hand-written C runtime helpers do (`__fload_withFB` returns a
//! result in the zero flag). `FlagLinks` finds those functions; only around them do flags go
//! through `c->flags`.

use crate::instruction::{self, condition, operand};
use analyzer::{switch_targets, Image};
use iced_x86::{Decoder, DecoderOptions, FlowControl, Formatter, Instruction, IntelFormatter, Mnemonic, OpKind, Register, RflagsBits};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write;

/// One function from Ghidra's export: entry and body ranges (start, end exclusive).
/// Extra functions the recompiler adds itself (call targets in the middle of other functions)
/// have no ranges: their body is found by following the code from the entry.
pub struct Function {
    pub entry: u64,
    pub ranges: Vec<(u64, u64)>,
    pub no_return: bool,
}

/// A function's decoded instructions, in address order, with an index by address.
pub struct Decoded {
    pub instrs: Vec<Instruction>,
    pub index: HashMap<u64, usize>,
    pub error: Option<String>,
    /// Instructions copied in from code that belongs to other functions (shared code).
    pub duplicated: usize,
    /// Switch jumps whose table length is known from the bound check before them: jump address
    /// -> targets (resolved with the analyzer's `switch_targets`).
    pub switches: HashMap<u64, Vec<u64>>,
}

fn decode_one(img: &Image, ip: u64) -> Option<Instruction> {
    if !img.in_code(ip) {
        return None;
    }
    let bytes = img.bytes_at(ip)?;
    let ins = Decoder::with_ip(32, &bytes[..bytes.len().min(16)], ip, DecoderOptions::NONE).decode();
    (!ins.is_invalid()).then_some(ins)
}

/// Decodes Ghidra's ranges, then follows the code wherever a jump leaves them for the middle of
/// another function ("shared code"): those instructions are copied into this function, so the
/// jump becomes a plain `goto`. Copying is safe because it is the same machine code.
fn decode(img: &Image, f: &Function, entries: &HashSet<u64>, no_return: &HashSet<u64>, extra: &[u64]) -> Decoded {
    let mut instrs = Vec::new();
    let mut error = None;
    for &(start, end) in &f.ranges {
        match img.bytes_at(start) {
            Some(bytes) => {
                let bytes = &bytes[..((end - start) as usize).min(bytes.len())];
                instrs.extend(Decoder::with_ip(32, bytes, start, DecoderOptions::NONE).into_iter());
            }
            None => error = Some("range outside the file".to_string()),
        }
    }
    let mut have: HashSet<u64> = instrs.iter().map(|i| i.ip()).collect();
    let ghidra_count = instrs.len();

    // Worklist: the entry (for functions without ranges) and every direct jump target outside.
    let mut todo: Vec<u64> = Vec::new();
    if !have.contains(&f.entry) {
        todo.push(f.entry);
    }
    // Continuations after a catch: only the C runtime jumps there, so Ghidra may not have them.
    todo.extend(extra.iter().filter(|a| !have.contains(a)));
    let outside_targets = |ins: &Instruction, out: &mut Vec<u64>| {
        if matches!(ins.flow_control(), FlowControl::UnconditionalBranch | FlowControl::ConditionalBranch) {
            out.push(ins.near_branch_target());
        }
    };
    for ins in &instrs {
        outside_targets(ins, &mut todo);
    }
    let mut switches: HashMap<u64, Vec<u64>> = HashMap::new();
    loop {
        while let Some(mut at) = todo.pop() {
            // Follow straight-line code from `at` until known code, another function or an exit.
            loop {
                if have.contains(&at) || (at != f.entry && entries.contains(&at)) {
                    break;
                }
                let Some(ins) = decode_one(img, at) else { break };
                have.insert(at);
                instrs.push(ins);
                outside_targets(&ins, &mut todo);
                at = match ins.flow_control() {
                    FlowControl::Next | FlowControl::ConditionalBranch | FlowControl::IndirectCall => ins.next_ip(),
                    FlowControl::Call if !no_return.contains(&ins.near_branch_target()) => ins.next_ip(),
                    _ => break,
                };
            }
        }
        // Switch tables: the instructions right before each switch jump (up to 64, contiguous)
        // give the bound; its targets may lie outside Ghidra's ranges, so decode them too.
        instrs.sort_by_key(|i| i.ip());
        for (k, ins) in instrs.iter().enumerate() {
            if ins.flow_control() != FlowControl::IndirectBranch || ins.memory_index() == Register::None || switches.contains_key(&ins.ip()) {
                continue;
            }
            let mut first = k;
            while first > 0 && k - first < 64 && instrs[first - 1].next_ip() == instrs[first].ip() {
                first -= 1;
            }
            if let Some(targets) = switch_targets(img, ins, &instrs[first..k]) {
                todo.extend(targets.iter().filter(|t| !have.contains(t)));
                switches.insert(ins.ip(), targets);
            }
        }
        if todo.is_empty() {
            break;
        }
    }
    let duplicated = instrs.len() - ghidra_count;
    instrs.sort_by_key(|i| i.ip());
    let index = instrs.iter().enumerate().map(|(i, ins)| (ins.ip(), i)).collect();
    Decoded { instrs, index, error, duplicated, switches }
}

/// Functions that pass flags: `takes` reads flags at entry, `returns` leaves flags its caller reads.
#[derive(Default)]
pub struct FlagLinks {
    pub takes: HashSet<u64>,
    pub returns: HashSet<u64>,
    /// Indirect calls followed by a flag read: can't be linked statically (expected: none).
    pub unlinked_indirect: Vec<u64>,
}

/// The whole program: every function decoded once, plus what translation needs to know globally.
pub struct Program {
    /// Ghidra's functions, followed by the ones the recompiler adds (`added` of them).
    pub functions: Vec<Function>,
    pub added: usize,
    pub decoded: Vec<Decoded>,
    pub entries: HashSet<u64>,
    pub flags: FlagLinks,
    /// Functions with try blocks (Exceptions.json) whose catch blocks continue in them -> the
    /// continuation addresses. Only these functions get a resume point (Design section 9).
    pub resume: HashMap<u64, BTreeSet<u64>>,
    /// The C runtime's jump to a continuation (`jmp eax` in _JumpToContinuation).
    pub continuation_jumps: HashSet<u64>,
    /// Functions that tell the runtime when they start (`rt_entered`), from an entry hooks file.
    pub entry_hooks: HashSet<u64>,
}

/// From Exceptions.json: functions with try blocks and their catch handlers ("funclets"),
/// and the C runtime's continuation jump.
pub struct Exceptions {
    pub try_functions: Vec<(u64, Vec<u64>)>,
    pub continuation_jumps: Vec<u64>,
}

/// The six arithmetic flags as iced-x86 bits.
const ARITH_FLAGS: u32 = RflagsBits::OF | RflagsBits::SF | RflagsBits::ZF | RflagsBits::AF | RflagsBits::CF | RflagsBits::PF;

impl Program {
    pub fn new(img: &Image, mut functions: Vec<Function>, exceptions: &Exceptions) -> Program {
        let ghidra = functions.len();
        let no_return: HashSet<u64> = functions.iter().filter(|f| f.no_return).map(|f| f.entry).collect();
        let mut entries: HashSet<u64> = functions.iter().map(|f| f.entry).collect();
        let mut decoded: Vec<Decoded> = Vec::new();
        // Calls into the middle of a function become calls to an extra function at that address;
        // decoding those can reveal more such calls, so repeat until nothing new appears.
        loop {
            while decoded.len() < functions.len() {
                decoded.push(decode(img, &functions[decoded.len()], &entries, &no_return, &[]));
            }
            let mut new: Vec<u64> = decoded
                .iter()
                .flat_map(|d| d.instrs.iter())
                .filter(|i| i.flow_control() == FlowControl::Call && !entries.contains(&i.near_branch_target()))
                .map(|i| i.near_branch_target())
                .filter(|&t| img.in_code(t))
                .collect();
            new.sort();
            new.dedup();
            if new.is_empty() {
                break;
            }
            for t in new {
                entries.insert(t);
                functions.push(Function { entry: t, ranges: Vec::new(), no_return: false });
            }
            // Earlier functions may have copied code that now starts a function: decode again.
            decoded.clear();
        }
        let added = functions.len() - ghidra;

        // Continuations: a catch funclet ends with `mov eax, <continuation>; ret`. Decode each
        // function with try blocks again, with its continuations as extra starting points.
        let mut resume: HashMap<u64, BTreeSet<u64>> = HashMap::new();
        for (entry, handlers) in &exceptions.try_functions {
            let mut targets = BTreeSet::new();
            for h in handlers {
                let Some(hi) = functions.iter().position(|f| f.entry == *h) else { continue };
                let ins = &decoded[hi].instrs;
                for w in ins.windows(2) {
                    if w[0].mnemonic() == Mnemonic::Mov && w[0].op0_register() == Register::EAX && w[0].op_kind(1) == OpKind::Immediate32 && w[1].flow_control() == FlowControl::Return {
                        targets.insert(w[0].immediate32() as u64);
                    }
                }
            }
            // Catches that only rethrow never continue here: no resume point needed.
            if targets.is_empty() {
                continue;
            }
            if let Some(fi) = functions.iter().position(|f| f.entry == *entry) {
                let extra: Vec<u64> = targets.iter().copied().collect();
                decoded[fi] = decode(img, &functions[fi], &entries, &no_return, &extra);
            }
            resume.insert(*entry, targets);
        }
        let continuation_jumps = exceptions.continuation_jumps.iter().copied().collect();
        let mut p = Program { functions, added, decoded, entries, flags: FlagLinks::default(), resume, continuation_jumps, entry_hooks: HashSet::new() };
        p.flags = p.find_flag_links();
        p
    }

    /// Starting at instruction `start` of function `fi`, is a flag read before something sets it?
    /// Follows straight-line code and direct jumps inside the function. A call or jump to a
    /// function that takes flags counts as a read; any other call sets them (or stops the search).
    fn reads_flags(&self, fi: usize, start: u64, takes: &HashSet<u64>) -> bool {
        let d = &self.decoded[fi];
        let mut unknown = ARITH_FLAGS;
        let mut at = start;
        for _ in 0..500 {
            let Some(&i) = d.index.get(&at) else {
                return takes.contains(&at); // falls or jumps into another function
            };
            let ins = &d.instrs[i];
            if ins.rflags_read() & unknown != 0 {
                return true;
            }
            unknown &= !(ins.rflags_written() | ins.rflags_cleared() | ins.rflags_set() | ins.rflags_undefined());
            if unknown == 0 {
                return false;
            }
            at = match ins.flow_control() {
                FlowControl::Next | FlowControl::ConditionalBranch => ins.next_ip(),
                FlowControl::UnconditionalBranch => ins.near_branch_target(),
                FlowControl::Call => return takes.contains(&ins.near_branch_target()),
                _ => return false,
            };
        }
        false
    }

    /// Fixed point: "takes" can grow through calls to functions that take flags.
    fn find_flag_links(&self) -> FlagLinks {
        let mut takes = HashSet::new();
        loop {
            let mut next = HashSet::new();
            for (fi, f) in self.functions.iter().enumerate() {
                if self.reads_flags(fi, f.entry, &takes) {
                    next.insert(f.entry);
                }
            }
            if next == takes {
                break;
            }
            takes = next;
        }
        let mut links = FlagLinks { takes, ..Default::default() };
        for (fi, d) in self.decoded.iter().enumerate() {
            for ins in &d.instrs {
                let fc = ins.flow_control();
                if !matches!(fc, FlowControl::Call | FlowControl::IndirectCall) || !self.reads_flags(fi, ins.next_ip(), &links.takes) {
                    continue;
                }
                if fc == FlowControl::Call {
                    links.returns.insert(ins.near_branch_target());
                } else {
                    links.unlinked_indirect.push(ins.ip());
                }
            }
        }
        links
    }
}

pub struct Translated {
    pub code: String,
    /// Functions this one calls or tail-calls directly (they need a prototype).
    pub calls: BTreeSet<u64>,
    /// One entry per instruction that couldn't be translated: (address, reason).
    pub errors: Vec<(u64, String)>,
    /// Number of instructions.
    pub instructions: usize,
}

struct Context<'a> {
    p: &'a Program,
    img: &'a Image,
    switches: &'a HashMap<u64, Vec<u64>>,
    entry: u64,
    index: &'a HashMap<u64, usize>,
    labels: BTreeSet<u64>,
    calls: BTreeSet<u64>,
    /// This function has a resume point, which every exit must drop.
    resume: bool,
}

impl Context<'_> {
    /// Leaving the function: drop the resume point first (if there is one).
    fn exit(&self) -> &'static str {
        if self.resume {
            "rt_resume_pop(c, &r); return;"
        } else {
            "return;"
        }
    }

    /// Before leaving through `ret` or a tail call: hand the flags to the caller if it reads them.
    fn flags_out(&self) -> &'static str {
        if self.p.flags.returns.contains(&self.entry) {
            "c->flags = f; "
        } else {
            ""
        }
    }

    /// Calling a function directly: pass flags in / take flags back when linked.
    fn call(&mut self, target: u64) -> String {
        self.calls.insert(target);
        let before = if self.p.flags.takes.contains(&target) { "c->flags = f; " } else { "" };
        let after = if self.p.flags.returns.contains(&target) { " f = c->flags;" } else { "" };
        format!("{before}f_{target:08x}(c);{after}")
    }

    /// `goto` for a target inside this function; a tail call for another function's entry.
    fn jump_to(&mut self, target: u64) -> instruction::Rule {
        if self.index.contains_key(&target) {
            self.labels.insert(target);
            Ok(format!("goto L_{target:08x};"))
        } else if self.p.entries.contains(&target) {
            let call = self.call(target);
            // A tail call replaces this function: its resume point goes first.
            let pop = if self.resume { "rt_resume_pop(c, &r); " } else { "" };
            Ok(format!("{{ {pop}{call} {}return; }}", self.flags_out()))
        } else {
            Err("jump into the middle of another function".into())
        }
    }

    /// Instructions that change the flow of control; everything else goes to instruction.rs.
    fn translate(&mut self, ins: &Instruction) -> instruction::Rule {
        match ins.flow_control() {
            FlowControl::Next => instruction::translate(ins),
            FlowControl::Return => {
                let pop = 4 + if ins.op_count() == 1 { ins.immediate16() as u32 } else { 0 };
                Ok(format!("{}c->esp += {pop}; {}", self.flags_out(), self.exit()))
            }
            FlowControl::UnconditionalBranch => self.jump_to(ins.near_branch_target()),
            FlowControl::ConditionalBranch => {
                let cond = match ins.mnemonic() {
                    Mnemonic::Jecxz => "c->ecx == 0",
                    Mnemonic::Loop | Mnemonic::Loope | Mnemonic::Loopne | Mnemonic::Jcxz => {
                        return Err(format!("instruction {}", format!("{:?}", ins.mnemonic()).to_lowercase()))
                    }
                    _ => condition(ins.condition_code())?,
                };
                Ok(format!("if ({cond}) {}", self.jump_to(ins.near_branch_target())?))
            }
            FlowControl::Call => {
                let target = ins.near_branch_target();
                if !self.p.entries.contains(&target) {
                    return Err("call into the middle of a function".into());
                }
                Ok(format!("push32(c, 0x{:x}u); {}", ins.next_ip(), self.call(target)))
            }
            // The target is read before the return address is pushed (`call [esp+8]`).
            FlowControl::IndirectCall => Ok(format!(
                "{{ uint32_t t = {}; push32(c, 0x{:x}u); dispatch(c, t); }}",
                operand(ins, 0, 32)?,
                ins.next_ip()
            )),
            FlowControl::IndirectBranch => {
                if ins.op_kind(0) == OpKind::Memory && ins.memory_index() != Register::None {
                    let known = self.switches.get(&ins.ip());
                    return self.switch_table(ins, known);
                }
                // The C runtime's jump to the continuation after a catch: back to the function
                // that catches, leaving every newer C function at once (Design section 9).
                if self.p.continuation_jumps.contains(&ins.ip()) {
                    return Ok(format!("rt_continue(c, {});", operand(ins, 0, 32)?));
                }
                // jmp [import] or jmp eax: a tail call to whatever is there.
                let pop = if self.resume { "rt_resume_pop(c, &r); " } else { "" };
                Ok(format!("{pop}dispatch(c, {}); return;", operand(ins, 0, 32)?))
            }
            FlowControl::Interrupt if ins.mnemonic() == Mnemonic::Int3 => Ok(format!("rt_fatal(c, 0x{:x}u, \"int3\");", ins.ip())),
            other => Err(format!("flow control {other:?} ({})", format!("{:?}", ins.mnemonic()).to_lowercase())),
        }
    }
}

impl Context<'_> {
    /// `jmp [index*4 + table]`: load the target exactly like x86, then a C `switch` on the target
    /// address jumps to its label. Cases: the table's entries when the bound check before the
    /// jump gives its length; otherwise (hand-written memcpy/memmove tables, whose index doesn't
    /// start at 0) every entry around the table that points to an instruction of this function.
    /// Extra cases are harmless; a target that isn't a case stops the program with a message
    /// instead of jumping somewhere wrong.
    fn switch_table(&mut self, ins: &Instruction, known: Option<&Vec<u64>>) -> instruction::Rule {
        if ins.memory_index_scale() != 4 || ins.memory_base() != Register::None {
            return Err("switch table of an unusual shape".into());
        }
        let mut targets: BTreeSet<u64> = BTreeSet::new();
        match known {
            Some(list) => targets.extend(list.iter().filter(|t| self.index.contains_key(t))),
            None => {
                let table = ins.memory_displacement32() as u64;
                for k in -16i64..64 {
                    if let Some(t) = self.img.u32_at((table as i64 + 4 * k) as u64) {
                        if self.index.contains_key(&t) {
                            targets.insert(t);
                        }
                    }
                }
            }
        }
        if targets.is_empty() {
            return Err("switch table without targets in this function".into());
        }
        let mut code = format!("switch ({}) {{", operand(ins, 0, 32)?);
        for t in &targets {
            self.labels.insert(*t);
            write!(code, "\n        case 0x{t:x}u: goto L_{t:08x};").unwrap();
        }
        write!(code, "\n        default: rt_fatal(c, 0x{:x}u, \"switch target not in the table\");\n    }}", ins.ip()).unwrap();
        Ok(code)
    }
}

/// Can execution continue with the next instruction after `ins`?
fn falls_through(ins: &Instruction) -> bool {
    matches!(ins.flow_control(), FlowControl::Next | FlowControl::ConditionalBranch | FlowControl::Call | FlowControl::IndirectCall)
}

pub fn translate_function(p: &Program, img: &Image, fi: usize) -> Translated {
    let f = &p.functions[fi];
    let d = &p.decoded[fi];
    let mut errors = Vec::new();
    if let Some(e) = &d.error {
        errors.push((f.entry, e.clone()));
    }
    let continuations = p.resume.get(&f.entry);
    let mut cx = Context {
        p,
        img,
        switches: &d.switches,
        entry: f.entry,
        index: &d.index,
        labels: BTreeSet::new(),
        calls: BTreeSet::new(),
        resume: continuations.is_some(),
    };
    // The runtime finds a function's resume point by its frame: ebp = esp at entry - 4. That
    // holds for the standard prologue `push ebp; mov ebp, esp`, which every function with a
    // try block has (MSVC needs the frame); check it.
    if continuations.is_some() {
        let prologue: Vec<String> = d.instrs.iter().take(2).map(|i| format!("{:?} {:?}", i.mnemonic(), i.op0_register())).collect();
        if d.instrs.first().map(|i| i.ip()) != Some(f.entry) || prologue != ["Push EBP", "Mov EBP"] {
            errors.push((f.entry, "function with a try block without the standard prologue".to_string()));
        }
    }

    // Pass 1: translate every instruction (this also collects the labels that are needed).
    let mut bodies = Vec::with_capacity(d.instrs.len());
    for (i, ins) in d.instrs.iter().enumerate() {
        let mut code = match cx.translate(ins) {
            Ok(code) => code,
            Err(e) => {
                errors.push((ins.ip(), e.clone()));
                format!("rt_fatal(c, 0x{:x}u, \"unsupported: {}\");", ins.ip(), e.replace('"', "'"))
            }
        };
        // Falling into code that isn't emitted right after this instruction.
        let next = ins.next_ip();
        if falls_through(ins) && d.instrs.get(i + 1).map(|n| n.ip()) != Some(next) {
            let tail = if d.index.contains_key(&next) || p.entries.contains(&next) {
                cx.jump_to(next).unwrap()
            } else if matches!(ins.flow_control(), FlowControl::Call | FlowControl::IndirectCall) {
                format!("rt_fatal(c, 0x{next:x}u, \"returned from a call that should not return\");")
            } else {
                format!("rt_fatal(c, 0x{next:x}u, \"fell out of the function\");")
            };
            code = format!("{code}\n    {tail}");
        }
        bodies.push(code);
    }

    // Code before the entry (Ghidra sometimes includes a piece at a lower address): start
    // with a jump to the real entry.
    let starts_elsewhere = d.instrs.first().is_some_and(|i| i.ip() != f.entry);
    if starts_elsewhere {
        cx.labels.insert(f.entry);
    }

    // Pass 2: write the function.
    let mut formatter = IntelFormatter::new();
    let mut code = format!("void f_{:08x}(Cpu *c) {{\n    Flags f = {{0}};\n    (void)f;\n", f.entry);
    if p.flags.takes.contains(&f.entry) {
        code.push_str("    f = c->flags; /* this function reads flags its caller set */\n");
    }
    if p.entry_hooks.contains(&f.entry) {
        writeln!(code, "    rt_entered(c, 0x{:x}u); /* entry hook (entry_hooks.txt) */", f.entry).unwrap();
    }
    if let Some(targets) = continuations {
        // Resume point (Design section 9): 0 when the function starts; after a catch in this
        // function, the runtime's longjmp comes back here with the continuation address.
        writeln!(code, "    Resume r;
    switch (RESUME_POINT(c, &r, 0x{:x}u)) {{
    case 0: break;", f.entry).unwrap();
        for t in targets {
            let jump = cx.jump_to(*t);
            match jump {
                Ok(jump) => writeln!(code, "    case 0x{t:x}: {jump}").unwrap(),
                Err(e) => errors.push((*t, format!("continuation: {e}"))),
            }
        }
        writeln!(code, "    default: rt_fatal(c, 0x{:x}u, \"unknown continuation\");
    }}", f.entry).unwrap();
    }
    if starts_elsewhere {
        writeln!(code, "    goto L_{:08x}; /* the entry; lower addresses come first below */", f.entry).unwrap();
    }
    for (ins, body) in d.instrs.iter().zip(&bodies) {
        if cx.labels.contains(&ins.ip()) {
            writeln!(code, "L_{:08x}:", ins.ip()).unwrap();
        }
        let mut text = String::new();
        formatter.format(ins, &mut text);
        writeln!(code, "    /* {:08x}: {} */\n    {body}", ins.ip(), text.replace("*/", "* /")).unwrap();
    }
    code.push_str("}\n");
    Translated { code, calls: cx.calls, errors, instructions: d.instrs.len() }
}
