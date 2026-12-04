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
/// Extra functions the recompiler adds itself (call targets in the middle of other functions,
/// and code reached only through pointers that no function covers) have no ranges: their body is found by following the code from the entry.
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
    /// The added functions found through pointers (missing_code_pointers), not calls.
    pub from_pointers: BTreeSet<u64>,
    pub decoded: Vec<Decoded>,
    pub entries: HashSet<u64>,
    pub flags: FlagLinks,
    /// Functions with try blocks (Exceptions.json) whose catch blocks continue in them -> the
    /// continuation addresses. Only these functions get a resume point (Design section 9).
    pub resume: HashMap<u64, BTreeSet<u64>>,
    /// The C runtime's jump to a continuation (`jmp eax` in _JumpToContinuation).
    pub continuation_jumps: HashSet<u64>,
    /// Functions that tell the runtime when they start (`rt_entered`): `hook = entry` in the
    /// bridge's declarations.
    pub entry_hooks: HashSet<u64>,
    /// Functions our code may do instead (`rt_replaced`): `hook = replace` in the bridge's
    /// declarations.
    pub replace_hooks: HashSet<u64>,
    /// Instructions whose immediate or displacement (the value) is a fixed screen width, edge or
    /// size: emitted as that value plus a multiple (times / divisor: 1 for a width, 2 for a
    /// row's bytes, 960 for a 16-bit picture's, 1/2 for a centre) of `rt_frame_extra()`, the
    /// frame's width beyond 640 (widescreen), from the hooks file's `width` lines.
    pub width_patches: HashMap<u64, (u64, u64, u64)>,
    /// How many values each function leaves on the x87 stack (1 for a function that returns a
    /// float, -1 for `_ftol`, which pops its argument); functions not listed leave none.
    pub x87_effects: HashMap<u64, i32>,
}

/// From Exceptions.json: functions with try blocks and their catch handlers ("funclets"),
/// and the C runtime's continuation jump.
pub struct Exceptions {
    pub try_functions: Vec<(u64, Vec<u64>)>,
    pub continuation_jumps: Vec<u64>,
}

/// A catch funclet ends with `mov eax, <continuation>; ret`: where the function that owns the try
/// block continues after the catch.
fn continuations(functions: &[Function], decoded: &[Decoded], handlers: &[u64]) -> BTreeSet<u64> {
    let mut targets = BTreeSet::new();
    for h in handlers {
        let Some(hi) = functions.iter().position(|f| f.entry == *h) else { continue };
        for w in decoded[hi].instrs.windows(2) {
            if w[0].mnemonic() == Mnemonic::Mov && w[0].op0_register() == Register::EAX && w[0].op_kind(1) == OpKind::Immediate32 && w[1].flow_control() == FlowControl::Return {
                targets.insert(w[0].immediate32() as u64);
            }
        }
    }
    targets
}

/// Code reached only through a pointer: an address in the code section that an instruction uses
/// as a number (`push 0x406250`, `mov esi, 0x43b6c0`) or that the data sections hold (tables,
/// exception tables), but that no decoded function covers. Ghidra never made functions of these
/// (only data refers to them); the C runtime or the game calls them through a register, which
/// would reach no recompiled function. Not counted: addresses that start or sit inside a decoded
/// instruction (labels and numbers that only look like addresses), padding (nop, int3), addresses
/// that aren't an instruction boundary when the uncovered gap is decoded from its start (numbers
/// pointing into the middle of an instruction: 0x480047, a 16-bit table entry), and data
/// words inside text: runs of 4 or more words (16 bytes) of only printable characters and zero
/// bytes, which are strings ("_IN\0" in "FADE_IN") or tables of small 16-bit numbers ("G\0H\0").
/// Real pointers sit in at most 3 such words (0x4f6761 in an exception table). The caller leaves
/// out catch continuations.
pub fn missing_code_pointers(img: &Image, decoded: &[Decoded], entries: &HashSet<u64>) -> Vec<u64> {
    let mut spans: Vec<(u64, u64)> = decoded.iter().flat_map(|d| d.instrs.iter()).map(|i| (i.ip(), i.next_ip())).collect();
    spans.sort();
    let covered = |a: u64| {
        let k = spans.partition_point(|s| s.0 <= a);
        k > 0 && a < spans[k - 1].1
    };
    let mut candidates: Vec<u64> = decoded
        .iter()
        .flat_map(|d| d.instrs.iter())
        .flat_map(|i| (0..i.op_count()).filter(|&n| i.op_kind(n) == OpKind::Immediate32).map(|_| i.immediate32() as u64))
        .collect();
    for (name, _, _, raw, size) in &img.sections {
        if name != ".text" {
            let words: Vec<&[u8]> = img.data[*raw..*raw + *size].chunks_exact(4).collect();
            let text = |w: &[u8]| w.iter().all(|&b| b == 0 || (0x20..0x7f).contains(&b));
            let mut k = 0;
            while k < words.len() {
                let run = words[k..].iter().take_while(|w| text(w)).count().max(1);
                if run < 4 {
                    candidates.extend(words[k..k + run].iter().map(|w| u32::from_le_bytes((*w).try_into().unwrap()) as u64));
                }
                k += run;
            }
        }
    }
    candidates.sort();
    candidates.dedup();
    candidates
        .into_iter()
        .filter(|&a| img.in_code(a) && !entries.contains(&a) && !covered(a))
        .filter(|&a| img.bytes_at(a).is_some_and(|b| b[0] != 0x90 && b[0] != 0xcc))
        .filter(|&a| {
            // Decode the uncovered gap from its start (the end of the last decoded instruction
            // before it, after padding); a real pointer lands on an instruction boundary.
            let k = spans.partition_point(|s| s.0 <= a);
            let mut ip = if k > 0 { spans[k - 1].1 } else { img.text.0 };
            while ip < a && img.bytes_at(ip).is_some_and(|b| b[0] == 0x90 || b[0] == 0xcc) {
                ip += 1;
            }
            while ip < a {
                match decode_one(img, ip) {
                    Some(i) => ip = i.next_ip(),
                    None => return false,
                }
            }
            ip == a
        })
        .collect()
}

/// The six arithmetic flags as iced-x86 bits.
const ARITH_FLAGS: u32 = RflagsBits::OF | RflagsBits::SF | RflagsBits::ZF | RflagsBits::AF | RflagsBits::CF | RflagsBits::PF;

impl Program {
    pub fn new(img: &Image, mut functions: Vec<Function>, exceptions: &Exceptions) -> Program {
        let ghidra = functions.len();
        let no_return: HashSet<u64> = functions.iter().filter(|f| f.no_return).map(|f| f.entry).collect();
        let mut entries: HashSet<u64> = functions.iter().map(|f| f.entry).collect();
        let mut decoded: Vec<Decoded> = Vec::new();
        let mut from_pointers = BTreeSet::new();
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
            let resume_targets: HashSet<u64> = exceptions.try_functions.iter().flat_map(|(_, h)| continuations(&functions, &decoded, h)).collect();
            let pointers: Vec<u64> = missing_code_pointers(img, &decoded, &entries).into_iter().filter(|a| !resume_targets.contains(a)).collect();
            from_pointers.extend(pointers.iter().copied());
            new.extend(pointers);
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

        // Continuations: decode each function with try blocks again, with its continuations as
        // extra starting points.
        let mut resume: HashMap<u64, BTreeSet<u64>> = HashMap::new();
        for (entry, handlers) in &exceptions.try_functions {
            let targets = continuations(&functions, &decoded, handlers);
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
        let mut p = Program { functions, added, from_pointers, decoded, entries, flags: FlagLinks::default(), resume, continuation_jumps, entry_hooks: HashSet::new(), replace_hooks: HashSet::new(), width_patches: HashMap::new(), x87_effects: HashMap::new() };
        p.flags = p.find_flag_links();
        p.x87_effects = p.find_x87_effects();
        p
    }

    /// Each function's x87 stack effect (`x87_effects`), repeated until no function changes
    /// (callees first). Only a hint for keeping the x87 stack in locals: after a call, the locals
    /// count the callee's values, so the depth stays a constant where paths meet. Correctness
    /// doesn't depend on it (`X87_IN` reads the real top), so anything unclear counts as 0.
    fn find_x87_effects(&self) -> HashMap<u64, i32> {
        let mut effects = HashMap::new();
        for _ in 0..20 {
            let mut changed = false;
            for fi in 0..self.functions.len() {
                let entry = self.functions[fi].entry;
                let effect = self.x87_effect(fi, &effects).unwrap_or(0);
                if effect != effects.get(&entry).copied().unwrap_or(0) {
                    if effect == 0 {
                        effects.remove(&entry);
                    } else {
                        effects.insert(entry, effect);
                    }
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        effects
    }

    /// The x87 depth at every return of function `fi` (pushes minus pops since the entry), if all
    /// paths agree and every instruction's effect is known; calls count the callees' `effects`.
    fn x87_effect(&self, fi: usize, effects: &HashMap<u64, i32>) -> Option<i32> {
        let d = &self.decoded[fi];
        let callee = |t: u64| effects.get(&t).copied().unwrap_or(0);
        let mut depth: HashMap<u64, i32> = HashMap::new();
        let mut result: Option<i32> = None;
        let mut work = vec![(self.functions[fi].entry, 0)];
        while let Some((ip, at)) = work.pop() {
            let Some(&i) = d.index.get(&ip) else { continue };
            match depth.get(&ip) {
                Some(&seen) if seen == at => continue,
                Some(_) => return None,
                None => depth.insert(ip, at),
            };
            let ins = &d.instrs[i];
            let mut after = at;
            if instruction::x87_form(ins).is_some() {
                if instruction::is_mmx(ins) {
                    return None;
                }
                let info = ins.fpu_stack_increment_info();
                if info.conditional() || (info.writes_top() && info.increment() == 0) {
                    return None;
                }
                after -= info.increment();
            }
            // Where the code goes on: (Some(address), depth) inside the function, (None, depth)
            // when it leaves (`ret`, or a jump to another function's entry).
            let mut next: Vec<(Option<u64>, i32)> = Vec::new();
            let mut to = |target: u64, depth: i32| {
                if d.index.contains_key(&target) {
                    next.push((Some(target), depth));
                } else if self.entries.contains(&target) {
                    next.push((None, depth + callee(target)));
                }
            };
            match ins.flow_control() {
                FlowControl::Return => next.push((None, after)),
                FlowControl::Call => to(ins.next_ip(), after + callee(ins.near_branch_target())),
                FlowControl::UnconditionalBranch => to(ins.near_branch_target(), after),
                FlowControl::ConditionalBranch => {
                    to(ins.near_branch_target(), after);
                    to(ins.next_ip(), after);
                }
                FlowControl::IndirectBranch => match d.switches.get(&ip) {
                    Some(targets) => targets.iter().for_each(|&t| to(t, after)),
                    None => next.push((None, after)),
                },
                _ => to(ins.next_ip(), after),
            }
            for (target, depth) in next {
                match target {
                    Some(t) => work.push((t, depth)),
                    None if result.is_some_and(|r| r != depth) => return None,
                    None => result = Some(depth),
                }
            }
        }
        result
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
    /// This function keeps the x87 stack in locals (guest.h `X87_LOCALS`): the state goes back to
    /// `c->fpu` before every call and exit, and is read again after a call.
    x87_local: bool,
    /// This function keeps the general registers in locals (guest.h `GPR_LOCALS`), written back
    /// to the Cpu before every call and exit and read again after a call.
    gpr_local: bool,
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

    /// Before a call or an exit: what is in locals back into the Cpu.
    fn out(&self) -> String {
        format!("{}{}", if self.gpr_local { "GPR_OUT(); " } else { "" }, if self.x87_local { "X87_OUT(); " } else { "" })
    }

    /// After calling `target` (None: through dispatch): what is in locals read again from the Cpu.
    fn back_in(&self, target: Option<u64>) -> String {
        let gpr = if self.gpr_local { " GPR_IN();" } else { "" };
        let x87 = match target.and_then(|t| self.p.x87_effects.get(&t)) {
            _ if !self.x87_local => String::new(),
            Some(n) => format!(" X87_IN_AFTER({n});"),
            None => " X87_IN();".to_string(),
        };
        format!("{gpr}{x87}")
    }

    /// Calling a function directly: pass flags in / take flags back when linked.
    fn call(&mut self, target: u64) -> String {
        self.calls.insert(target);
        let before = if self.p.flags.takes.contains(&target) { "c->flags = f; " } else { "" };
        let after = if self.p.flags.returns.contains(&target) { " f = c->flags;" } else { "" };
        format!("{}{before}f_{target:08x}(c);{after}{}", self.out(), self.back_in(Some(target)))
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
            FlowControl::Next if self.x87_local && instruction::x87_form(ins).is_some() => {
                instruction::translate(ins).map(|code| instruction::x87_local(&code))
            }
            FlowControl::Next => instruction::translate(ins),
            FlowControl::Return => {
                let pop = 4 + if ins.op_count() == 1 { ins.immediate16() as u32 } else { 0 };
                Ok(format!("{}c->esp += {pop}; {}{}", self.flags_out(), self.out(), self.exit()))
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
                "{{ uint32_t t = {}; push32(c, 0x{:x}u); {}dispatch(c, t);{} }}",
                operand(ins, 0, 32)?,
                ins.next_ip(),
                self.out(),
                self.back_in(None)
            )),
            FlowControl::IndirectBranch => {
                if ins.op_kind(0) == OpKind::Memory && ins.memory_index() != Register::None {
                    let known = self.switches.get(&ins.ip());
                    return self.switch_table(ins, known);
                }
                // The C runtime's jump to the continuation after a catch: back to the function
                // that catches, leaving every newer C function at once (Design section 9).
                if self.p.continuation_jumps.contains(&ins.ip()) {
                    return Ok(format!("{}rt_continue(c, {});", self.out(), operand(ins, 0, 32)?));
                }
                // jmp [import] or jmp eax: a tail call to whatever is there.
                let pop = if self.resume { "rt_resume_pop(c, &r); " } else { "" };
                Ok(format!("{pop}{}dispatch(c, {}); return;", self.out(), operand(ins, 0, 32)?))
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
        // The x87 stack in locals: for functions that use the x87, but not MMX (MMX instructions
        // reset the stack in c->fpu) and not with a resume point (a longjmp back into the
        // function would find the locals as they were at setjmp).
        x87_local: continuations.is_none()
            && d.instrs.iter().any(|i| instruction::x87_form(i).is_some())
            && !d.instrs.iter().any(instruction::is_mmx),
        // The general registers in locals: every function without a resume point.
        gpr_local: continuations.is_none(),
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
        // A fixed width (hooks file, `width`): the immediate as `operand` writes it, plus the
        // frame's extra width.
        if let Some(&(value, times, divisor)) = p.width_patches.get(&ins.ip()) {
            let literal = format!("0x{value:x}u");
            if code.contains(&literal) {
                let mut extra = if times == 1 { "rt_frame_extra()".to_string() } else { format!("{times}u * rt_frame_extra()") };
                if divisor != 1 {
                    extra = format!("{extra} / {divisor}u");
                }
                code = code.replace(&literal, &format!("({literal} + {extra})"));
            } else {
                errors.push((ins.ip(), format!("width patch: no immediate {literal} here")));
            }
        }
        if cx.gpr_local {
            code = instruction::gpr_local(&code);
        }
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
            let tail = if cx.gpr_local { instruction::gpr_local(&tail) } else { tail };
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
    // `restrict`: nothing but `c` and the functions called with it changes the Cpu while the
    // function runs (RECOMPILER.md), so clang may keep its fields in registers across guest stores.
    let mut code = format!("void f_{:08x}(Cpu *restrict c) {{\n    Flags f = {{0}};\n    (void)f;\n", f.entry);
    if p.flags.takes.contains(&f.entry) {
        code.push_str("    f = c->flags; /* this function reads flags its caller set */\n");
    }
    if p.entry_hooks.contains(&f.entry) {
        writeln!(code, "    rt_entered(c, 0x{:x}u); /* entry hook (declared in the bridge) */", f.entry).unwrap();
    }
    if p.replace_hooks.contains(&f.entry) {
        writeln!(code, "    if (rt_replaced(c, 0x{:x}u)) return; /* replacement hook (declared in the bridge) */", f.entry).unwrap();
    }
    if cx.gpr_local {
        code.push_str("    GPR_LOCALS;\n");
    }
    if cx.x87_local {
        code.push_str("    X87_LOCALS;\n");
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
