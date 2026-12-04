//! Static recompiler for gorky17.exe: translates x86 functions into C (Tools/Recompiler/Design.md).
//!
//! Usage:
//!   recompiler translate <gorky17.exe> <Functions.json> <Exceptions.json> <Out.c> <address>...
//!       Translates the given functions into one C file. Exit code 1 if any instruction
//!       couldn't be translated (the C file still compiles; those places call rt_fatal).
//!   recompiler generate <gorky17.exe> <Functions.json> <Exceptions.json> <OutDir> [hooks.txt [BridgeSrc]]
//!       Translates every function: OutDir/functions.h (all prototypes), OutDir/code_NNN.c, and
//!       OutDir/dispatch.c (guest address -> C function, for indirect calls). The functions the
//!       bridge's declarations in BridgeSrc (Source/Bridge/src) mark hooked start with a call to
//!       the runtime: `hook = entry` rt_entered(c, address), so the runtime knows when they run;
//!       `hook = replace` if (rt_replaced(c, address)) return;, so our code can do their work
//!       instead (Source/Bridge/declared_hooks.rs reads them, as the bridge itself does).
//!       The hooks file has the width patches (# for comments): a line
//!       ("0x0045165a width 0x280 name") names an instruction whose immediate or
//!       displacement is a fixed screen width or edge: it is emitted as `(0x280u + rt_frame_extra())`,
//!       the frame's width beyond 640 added (widescreen); with a multiplier ("0x004812f5 width 0x500
//!       x2 name": a row's bytes) `(0x500u + 2u * rt_frame_extra())`, or a fraction ("x1/2": a
//!       centre) `(0x134u + rt_frame_extra() / 2u)`. An error if the instruction has no such value.
//!   recompiler report <gorky17.exe> <Functions.json> <Exceptions.json>
//!       Translates every function in memory and reports what's missing: which instructions
//!       are not supported yet, in how many functions, and which functions pass flags to
//!       their callers or take flags from them. Prints "RESULT ..." lines for the test script.
//!   recompiler snippets <Cases.h> <Out.c>
//!       For tests: translates short machine-code snippets listed in a test file as
//!       `CASE(name, "form", ..., 0xd8, 0x00)` into C functions `snippet_<name>(Cpu *c)`, and
//!       `snippet_local_<name>(Cpu *c)` with the general registers and the x87 stack in locals,
//!       as in a generated function (MMX cases: the general registers only).
//!       The bytes are decoded as 32-bit code; one of the instructions must have the named form.
//!       Prints "form <form>" for each case. Exit code 1 on any mismatch or untranslatable code.

#[path = "../../../Source/Bridge/declared_hooks.rs"]
mod declared_hooks;
mod function;
mod instruction;

use analyzer::Image;
use function::{translate_function, Exceptions, Function, Program};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;

fn hex(s: &str) -> u64 {
    u64::from_str_radix(s.trim_start_matches("0x"), 16).expect("bad hex number")
}

fn load_functions(path: &str) -> Vec<Function> {
    let json: serde_json::Value = serde_json::from_str(&fs::read_to_string(path).expect("cannot read Functions.json")).unwrap();
    json.as_array()
        .unwrap()
        .iter()
        .map(|f| Function {
            entry: hex(f["entry"].as_str().unwrap()),
            no_return: f["noReturn"].as_bool().unwrap_or(false),
            ranges: f["ranges"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| (hex(r[0].as_str().unwrap()), hex(r[1].as_str().unwrap()) + 1)) // [start, end] inclusive
                .collect(),
        })
        .collect()
}

/// Exceptions.json (Tools/Analysis/Scripts/ExportExceptions.py): functions with try blocks, their
/// catch handlers, and the C runtime's continuation jump.
fn load_exceptions(path: &str) -> Exceptions {
    let json: serde_json::Value = serde_json::from_str(&fs::read_to_string(path).expect("cannot read Exceptions.json")).unwrap();
    let addresses = |v: &serde_json::Value| v.as_array().unwrap().iter().map(|a| hex(a.as_str().unwrap())).collect::<Vec<u64>>();
    Exceptions {
        try_functions: json["tryFunctions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| (hex(f["entry"].as_str().unwrap()), addresses(&f["handlers"])))
            .collect(),
        continuation_jumps: addresses(&json["continuationJumps"]),
    }
}

/// Reads the inputs every command needs and decodes the whole program.
fn load(args: &[String]) -> (Image, Program) {
    let img = Image::load(&args[2]);
    let program = Program::new(&img, load_functions(&args[3]), &load_exceptions(&args[4]));
    (img, program)
}

fn translate(p: &Program, img: &Image, out_path: &str, addresses: &[String]) -> bool {
    let mut ok = true;
    let mut bodies = String::new();
    let mut prototypes = BTreeSet::new();
    for a in addresses {
        let entry = hex(a);
        let Some(fi) = p.functions.iter().position(|f| f.entry == entry) else {
            eprintln!("{entry:#x}: not a function entry");
            ok = false;
            continue;
        };
        let t = translate_function(p, img, fi);
        for (addr, e) in &t.errors {
            eprintln!("f_{entry:08x}: {addr:#x}: unsupported {e}");
            ok = false;
        }
        prototypes.insert(entry);
        prototypes.extend(t.calls);
        bodies.push('\n');
        bodies.push_str(&t.code);
    }
    let mut out = String::from("/* Generated by Recompiler from gorky17.exe. Do not edit. */\n#include \"guest.h\"\n\n");
    for p in prototypes {
        out.push_str(&format!("void f_{p:08x}(Cpu *c);\n"));
    }
    out.push_str(&bodies);
    fs::write(out_path, out).expect("cannot write output");
    ok
}

/// The whole program: `functions.h` with every prototype, and the functions in address order,
/// split into files of `PER_FILE` functions (`code_000.c`, ...) so clang can compile in parallel.
fn generate(p: &Program, img: &Image, out_dir: &str) {
    const PER_FILE: usize = 300;
    fs::create_dir_all(out_dir).expect("cannot create output folder");
    let header = "/* Generated by Recompiler from gorky17.exe. Do not edit. */\n";
    let mut order: Vec<usize> = (0..p.functions.len()).collect();
    order.sort_by_key(|&i| p.functions[i].entry);
    let mut h = format!("{header}#ifndef FUNCTIONS_H\n#define FUNCTIONS_H\n#define GUEST_GENERATED_CODE /* guest.h: `mem` is constant here */\n#include \"guest.h\"\n\n");
    for &fi in &order {
        h.push_str(&format!("void f_{:08x}(Cpu *c);\n", p.functions[fi].entry));
    }
    h.push_str("\n#endif\n");
    fs::write(format!("{out_dir}/functions.h"), h).expect("cannot write functions.h");
    let (mut files, mut untranslated) = (0, 0);
    for (n, chunk) in order.chunks(PER_FILE).enumerate() {
        let mut out = format!("{header}#include \"functions.h\"\n");
        for &fi in chunk {
            let t = translate_function(p, img, fi);
            untranslated += t.errors.len();
            for (addr, e) in t.errors.iter().filter(|(_, e)| e.starts_with("width patch")) {
                eprintln!("hooks file: {e} at 0x{addr:x}");
                std::process::exit(2);
            }
            out.push('\n');
            out.push_str(&t.code);
        }
        fs::write(format!("{out_dir}/code_{n:03}.c"), out).expect("cannot write code file");
        files += 1;
    }

    // dispatch.c: guest address -> C function, for indirect calls, vtables and callbacks.
    let entries: Vec<u64> = order.iter().map(|&fi| p.functions[fi].entry).collect();
    let (slots, longest) = dispatch_slots(&entries);
    let mut d = format!("{header}#include \"functions.h\"\n\n");
    d.push_str("typedef struct GuestFunction { uint32_t addr; void (*fn)(Cpu *); } GuestFunction;\n\n");
    d.push_str(&format!(
        "/* Every function, by its address's hash (DISPATCH_HASH); an empty slot ends a search.\n * The longest search for a function is {longest} slots. */\n"
    ));
    d.push_str(&format!("#define DISPATCH_BITS {DISPATCH_BITS}\nstatic const GuestFunction guest_functions[1u << DISPATCH_BITS] = {{\n"));
    for (i, slot) in slots.iter().enumerate() {
        if let Some(e) = slot {
            d.push_str(&format!("    [{i}] = {{0x{e:x}u, f_{e:08x}}},\n"));
        }
    }
    d.push_str("};\n\n");
    d.push_str(DISPATCH_FUNCTION);
    fs::write(format!("{out_dir}/dispatch.c"), d).expect("cannot write dispatch.c");
    println!("RESULT files={files} functions={} untranslated={untranslated}", p.functions.len());
    println!("RESULT dispatch-longest-search={longest}");
}

/// dispatch.c's table: 2^DISPATCH_BITS slots, at least twice the functions, so a search
/// mostly ends at its first or second slot.
const DISPATCH_BITS: u32 = 15;

/// A guest address's first slot in dispatch.c's table (the same as DISPATCH_HASH there).
fn dispatch_hash(address: u64) -> usize {
    ((address as u32).wrapping_mul(0x9e37_79b1) >> (32 - DISPATCH_BITS)) as usize
}

/// The functions' entries placed in dispatch.c's table, each at its hash or the next free slot
/// after it (wrapping); and the longest search for one of them, in slots.
fn dispatch_slots(entries: &[u64]) -> (Vec<Option<u64>>, usize) {
    let size = 1usize << DISPATCH_BITS;
    assert!(entries.len() * 2 <= size, "dispatch table too full: raise DISPATCH_BITS");
    let mut slots = vec![None; size];
    let mut longest = 0;
    for &e in entries {
        let mut i = dispatch_hash(e);
        let mut length = 1;
        while slots[i].is_some() {
            i = (i + 1) & (size - 1);
            length += 1;
        }
        slots[i] = Some(e);
        longest = longest.max(length);
    }
    (slots, longest)
}

const DISPATCH_FUNCTION: &str = r#"#define DISPATCH_HASH(addr) ((uint32_t)((addr) * 0x9e3779b1u) >> (32 - DISPATCH_BITS))

/* Call the function at guest address `addr`: its slot is DISPATCH_HASH(addr) or one of the next
 * (open addressing, recompiler main.rs `dispatch_slots`). Addresses that are not recompiled
 * functions (Windows functions, COM methods) belong to the runtime. */
void dispatch(Cpu *c, uint32_t addr) {
    for (uint32_t i = DISPATCH_HASH(addr);; i = (i + 1) & ((1u << DISPATCH_BITS) - 1)) {
        const GuestFunction *g = &guest_functions[i];
        if (!g->addr) break;
        if (g->addr == addr) {
            g->fn(c);
            return;
        }
    }
    rt_dispatch_external(c, addr);
}
"#;

fn report(p: &Program, img: &Image) {
    let (mut complete, mut instructions, mut failed_instructions) = (0, 0, 0);
    // reason -> (instructions, functions it appears in, functions where it's the only gap)
    let mut reasons: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    for fi in 0..p.functions.len() {
        let t = translate_function(p, img, fi);
        instructions += t.instructions;
        failed_instructions += t.errors.len();
        if t.errors.is_empty() {
            complete += 1;
        }
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for (_, e) in &t.errors {
            *seen.entry(e.as_str()).or_default() += 1;
        }
        let only = seen.len() == 1;
        for (reason, n) in seen {
            let r = reasons.entry(reason.to_string()).or_default();
            r.0 += n;
            r.1 += 1;
            r.2 += only as usize;
        }
    }
    let mut sorted: Vec<_> = reasons.iter().collect();
    sorted.sort_by_key(|(_, v)| std::cmp::Reverse(v.0));
    println!("{:>8} {:>9} {:>9}  reason", "instrs", "functions", "only gap");
    for (reason, (n, nf, only)) in &sorted {
        println!("{n:>8} {nf:>9} {only:>9}  {reason}");
    }
    let hexes = |s: &HashSet<u64>| {
        let mut v: Vec<_> = s.iter().collect();
        v.sort();
        v.iter().map(|a| format!("{a:#x}")).collect::<Vec<_>>().join(",")
    };
    let duplicated: usize = p.decoded.iter().map(|d| d.duplicated).sum();
    let with_copies = p.decoded.iter().filter(|d| d.duplicated > 0).count();
    println!("RESULT functions={} complete={complete} added={}", p.functions.len(), p.added);
    println!("RESULT shared-code functions-with-copies={with_copies} copied-instructions={duplicated}");
    let switch_jumps = p
        .decoded
        .iter()
        .flat_map(|d| d.instrs.iter())
        .filter(|i| i.flow_control() == iced_x86::FlowControl::IndirectBranch && i.memory_index() != iced_x86::Register::None)
        .count();
    let bounded: usize = p.decoded.iter().map(|d| d.switches.len()).sum();
    for (f, d) in p.functions.iter().zip(&p.decoded) {
        for i in &d.instrs {
            if i.flow_control() == iced_x86::FlowControl::IndirectBranch && i.memory_index() != iced_x86::Register::None && !d.switches.contains_key(&i.ip()) {
                println!("switch without a bound check (table scanned): {:#x} in f_{:08x}", i.ip(), f.entry);
            }
        }
    }
    println!("RESULT switch-jumps={switch_jumps} with-bound={bounded} scanned={}", switch_jumps - bounded);
    // Functions found only through pointers (function::missing_code_pointers).
    for a in &p.from_pointers {
        println!("function from a pointer: {a:#x}");
    }
    let left = function::missing_code_pointers(img, &p.decoded, &p.entries).len();
    println!("RESULT from-pointers={} pointers-left={left}", p.from_pointers.len());
    // x87 and MMX forms (mnemonic + operand shape), each with the number of uses.
    let mut forms: BTreeMap<String, usize> = BTreeMap::new();
    for d in &p.decoded {
        for i in &d.instrs {
            if let Some(form) = instruction::x87_form(i) {
                *forms.entry(form).or_default() += 1;
            }
        }
    }
    for (form, n) in &forms {
        println!("fpu form {n:>6}  {form}");
    }
    println!("RESULT fpu-forms={}", forms.len());
    println!("RESULT instructions={instructions} untranslated={failed_instructions}");
    println!("RESULT flags-taken-by={}", hexes(&p.flags.takes));
    println!("RESULT flags-returned-by={}", hexes(&p.flags.returns));
    println!("RESULT flags-after-indirect-call={}", p.flags.unlinked_indirect.len());
    // Resume points: functions with try blocks and the addresses their catches continue at.
    let mut resume: Vec<_> = p.resume.iter().collect();
    resume.sort();
    for (f, targets) in &resume {
        let list: Vec<String> = targets.iter().map(|t| format!("{t:#x}")).collect();
        println!("resume point in f_{f:08x}: continues at {}", list.join(", "));
    }
    let continuations: usize = p.resume.values().map(|t| t.len()).sum();
    println!("RESULT resume-functions={} continuations={continuations}", p.resume.len());
}

/// Test snippets (see the usage at the top): one C function per `CASE(...)` line.
fn snippets(cases_path: &str, out_path: &str) -> bool {
    use iced_x86::{Decoder, DecoderOptions};
    let text = fs::read_to_string(cases_path).expect("cannot read the cases file");
    let mut ok = true;
    let mut out = String::from("/* Generated by Recompiler from test snippets. Do not edit. */\n#include \"guest.h\"\n");
    for line in text.lines().filter(|l| l.starts_with("CASE(")) {
        let inner = line.trim_start_matches("CASE(").trim_end().trim_end_matches(')');
        // name, "form" (may contain commas), then the other fields and the bytes.
        let mut quoted = inner.split('"');
        let (name, form, rest) = (quoted.next().unwrap().trim().trim_end_matches(','), quoted.next().unwrap(), quoted.next().unwrap());
        let fields: Vec<&str> = rest.split(',').map(str::trim).collect();
        let bytes: Vec<u8> = fields.iter().filter(|f| f.starts_with("0x")).map(|f| u8::from_str_radix(&f[2..], 16).unwrap()).collect();
        let mut decoder = Decoder::with_ip(32, &bytes, 0x1000, DecoderOptions::NONE);
        let mut found = Vec::new();
        let (mut codes, mut mmx) = (Vec::new(), false);
        while decoder.can_decode() {
            let ins = decoder.decode();
            found.push(instruction::x87_form(&ins).unwrap_or_else(|| format!("{:?}", ins.mnemonic()).to_lowercase()));
            mmx |= instruction::is_mmx(&ins);
            match instruction::translate(&ins) {
                Ok(code) => codes.push((code, instruction::x87_form(&ins).is_some())),
                Err(e) => {
                    eprintln!("{name}: unsupported {e}");
                    ok = false;
                }
            }
        }
        // Flags come from and go back to c->flags, so the tests see them.
        let (head, tail) = ("    Flags f = c->flags;\n", "    c->flags = f;\n");
        let body: String = codes.iter().map(|(code, _)| format!("    {code}\n")).collect();
        out.push_str(&format!("\nvoid snippet_{name}(Cpu *c) {{\n{head}{body}{tail}}}\n"));
        // The same as in a generated function without a resume point: the general registers in
        // locals, and the x87 stack too unless the snippet uses MMX.
        let x87 = !mmx;
        let local: String = codes
            .iter()
            .map(|(code, is_x87)| {
                let code = if x87 && *is_x87 { instruction::x87_local(code) } else { code.clone() };
                format!("    {}\n", instruction::gpr_local(&code))
            })
            .collect();
        let (x87_in, x87_out) = if x87 { ("    X87_LOCALS;\n", "    X87_OUT();\n") } else { ("", "") };
        out.push_str(&format!(
            "void snippet_local_{name}(Cpu *c) {{\n{head}    GPR_LOCALS;\n{x87_in}{local}    GPR_OUT();\n{x87_out}{tail}}}\n"
        ));
        if !found.iter().any(|f| f == form) {
            eprintln!("{name}: the bytes decode to {found:?}, without \"{form}\"");
            ok = false;
        }
        println!("form {form}");
    }
    fs::write(out_path, out).expect("cannot write output");
    ok
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let usage = || -> ! {
        eprintln!("usage: recompiler translate <gorky17.exe> <Functions.json> <Exceptions.json> <Out.c> <address>...");
        eprintln!("       recompiler generate <gorky17.exe> <Functions.json> <Exceptions.json> <OutDir> [hooks.txt [BridgeSrc]]");
        eprintln!("       recompiler report <gorky17.exe> <Functions.json> <Exceptions.json>");
        eprintln!("       recompiler snippets <Cases.h> <Out.c>");
        std::process::exit(2);
    };
    match args.get(1).map(String::as_str) {
        Some("translate") if args.len() >= 7 => {
            let (img, p) = load(&args);
            if !translate(&p, &img, &args[5], &args[6..]) {
                std::process::exit(1);
            }
        }
        Some("generate") if (6..=8).contains(&args.len()) => {
            let (img, mut p) = load(&args);
            if let Some(path) = args.get(6) {
                let text = fs::read_to_string(path).expect("cannot read the hooks file");
                for line in text.lines().map(|l| l.split('#').next().unwrap().trim()).filter(|l| !l.is_empty()) {
                    let mut parts = line.split_whitespace();
                    let addr = hex(parts.next().unwrap());
                    let kind = parts.next();
                    if kind == Some("width") {
                        // An instruction's address, then its immediate (hex).
                        let Some(value) = parts.next().filter(|v| v.starts_with("0x")).map(hex) else {
                            eprintln!("hooks file: bad width line (instruction address, width, immediate): {line}");
                            std::process::exit(2);
                        };
                        // An optional multiplier: x2 (a row's bytes), x960 (a picture's), x1/2 (a
                        // centre), else 1.
                        let (times, divisor) = match parts.next() {
                            Some(t) if t.starts_with('x') => {
                                let (n, d) = t[1..].split_once('/').unwrap_or((&t[1..], "1"));
                                match (n.parse::<u64>(), d.parse::<u64>()) {
                                    (Ok(n), Ok(d)) if n > 0 && d > 0 => (n, d),
                                    _ => {
                                        eprintln!("hooks file: bad width multiplier: {line}");
                                        std::process::exit(2);
                                    }
                                }
                            }
                            _ => (1, 1),
                        };
                        p.width_patches.insert(addr, (value, times, divisor));
                        continue;
                    }
                    eprintln!("hooks file: bad line (an instruction's address, then width; hooked functions are declared in the bridge): {line}");
                    std::process::exit(2);
                }
            }
            if let Some(src) = args.get(7) {
                let hooks = declared_hooks::declared_hooks(std::path::Path::new(src)).unwrap_or_else(|e| {
                    eprintln!("hooked functions: {e}");
                    std::process::exit(2);
                });
                for h in hooks {
                    if !p.functions.iter().any(|f| f.entry == h.address as u64) {
                        eprintln!("hooked functions: {} ({:#010x}) is not a function's start", h.name, h.address);
                        std::process::exit(2);
                    }
                    if h.replace { p.replace_hooks.insert(h.address as u64) } else { p.entry_hooks.insert(h.address as u64) };
                }
                println!("hooked functions: {} replace, {} entry", p.replace_hooks.len(), p.entry_hooks.len());
            }
            // Every width patch must name an instruction of some function.
            for addr in p.width_patches.keys() {
                if !p.decoded.iter().any(|d| d.index.contains_key(addr)) {
                    eprintln!("hooks file: width patch 0x{addr:x} is not an instruction of any function");
                    std::process::exit(2);
                }
            }
            if !p.width_patches.is_empty() {
                println!("width patches: {}", p.width_patches.len());
            }
            generate(&p, &img, &args[5]);
        }
        Some("report") if args.len() == 5 => {
            let (img, p) = load(&args);
            report(&p, &img);
        }
        Some("snippets") if args.len() == 4 => {
            if !snippets(&args[2], &args[3]) {
                std::process::exit(1);
            }
        }
        _ => usage(),
    }
}
