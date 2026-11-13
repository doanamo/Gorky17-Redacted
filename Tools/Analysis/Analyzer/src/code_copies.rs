//! `analyzer code-copies`: routines the game copies out of `.text` into `.data` and runs there.
//!
//! The pattern (found 2026-11-14 while adding pointer-only code to the recompiler):
//!   mov esi, <routine in .text> ; mov ecx, <dwords> ; mov edi, <buffer> ; rep movsd [; movsw/movsb]
//! The buffer is a fixed, 32-byte-aligned place in `.data` (`mov eax, X; and al, 0E0h`), or an
//! argument; its address is kept in a global and later called through (`call [global]`, or passed
//! as an argument and called with `call [esp+N]`). Before that, bytes inside the copy are
//! overwritten ("patched"): the copying function writes `[buffer+off]`, and so do functions that
//! receive the pointer as their first argument (`mov eax, [esp+4]; mov [eax+off], ...`).
//!
//! For every copy this prints: the routine, its size, the buffer and the pointer's global; every
//! patch (offset, size, which function writes it, and which part of which instruction it lands
//! in: immediate, displacement or opcode); whether the routine has relative jumps or calls that
//! leave it (those would point elsewhere once copied); and how the copy is called.
//!
//! Usage: analyzer code-copies <gorky17.exe> <Functions.json>

use analyzer::Image;
use iced_x86::{Code, Decoder, DecoderOptions, FlowControl, Formatter, Instruction, IntelFormatter, Mnemonic, OpKind, Register};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

/// Where a register's value came from, looking backwards from an instruction.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Const(u64),
    Arg(u32), // [esp+N] at that point
    Global(u64),
    Unknown,
}

fn writes(i: &Instruction, r: Register) -> bool {
    i.op_count() > 0
        && i.op0_kind() == OpKind::Register
        && i.op0_register().full_register32() == r
        && !matches!(i.mnemonic(), Mnemonic::Cmp | Mnemonic::Test | Mnemonic::Push)
}

/// The value of `r` just before `ins[k]`: follows `mov r, imm` (with a later `and r, mask`),
/// `mov r, [esp+N]`, `mov r, [global]` and `mov r, other` within the 16 instructions before.
fn value_before(ins: &[Instruction], k: usize, r: Register) -> Value {
    let mut r = r;
    let mut mask = u64::MAX;
    for i in ins[k.saturating_sub(16)..k].iter().rev() {
        if !writes(i, r) {
            continue;
        }
        match (i.mnemonic(), i.op1_kind()) {
            (Mnemonic::And, OpKind::Immediate8 | OpKind::Immediate8to32 | OpKind::Immediate32) => {
                let m = i.immediate(1) & 0xffff_ffff;
                mask &= if i.op0_register().size() == 1 { 0xffff_ff00 | m } else { m };
            }
            (Mnemonic::Mov, OpKind::Immediate32) => return Value::Const(i.immediate(1) & mask),
            (Mnemonic::Mov, OpKind::Register) => r = i.op1_register().full_register32(),
            (Mnemonic::Mov, OpKind::Memory) if i.memory_base() == Register::ESP => return Value::Arg(i.memory_displacement32()),
            (Mnemonic::Mov, OpKind::Memory) if i.memory_base() == Register::None => return Value::Global(i.memory_displacement64()),
            _ => return Value::Unknown,
        }
    }
    Value::Unknown
}

/// A function's instructions in address order (linear decode of its Ghidra ranges).
fn instructions(img: &Image, ranges: &[(u64, u64)]) -> Vec<Instruction> {
    let mut out = Vec::new();
    for &(s, e) in ranges {
        let Some(bytes) = img.bytes_at(s) else { continue };
        let len = ((e - s) as usize).min(bytes.len());
        let mut dec = Decoder::with_ip(32, &bytes[..len], s, DecoderOptions::NONE);
        while dec.can_decode() {
            out.push(dec.decode());
        }
    }
    out
}

struct Copy {
    site: u64,
    function: u64,
    routine: u64,
    size: u64,
    buffer: Value,
    pointer: Option<u64>,
}

/// Writes `[base + off]` (0 <= off < limit) while `base` holds the buffer: (site, off, size, source).
fn patches_through(ins: &[Instruction], from: usize, base: Register, limit: u64, fmt: &mut IntelFormatter) -> Vec<(u64, u64, usize, String)> {
    let mut out = Vec::new();
    for i in &ins[from..] {
        if i.op_count() == 2 && i.op0_kind() == OpKind::Memory && i.memory_base() == base && i.memory_index() == Register::None && i.mnemonic() == Mnemonic::Mov {
            let off = i.memory_displacement32() as u64;
            if off < limit {
                let mut t = String::new();
                fmt.format(i, &mut t);
                out.push((i.ip(), off, i.memory_size().size(), t));
            }
        }
    }
    out
}

/// Which part of the routine's instruction a patch at `routine + off` lands in.
fn field(img: &Image, routine: u64, size: u64, off: u64, fmt: &mut IntelFormatter) -> String {
    let bytes = &img.bytes_at(routine).unwrap()[..size as usize];
    let mut dec = Decoder::with_ip(32, bytes, routine, DecoderOptions::NONE);
    while dec.can_decode() {
        let i = dec.decode();
        let at = routine + off;
        if at >= i.ip() && at < i.next_ip() {
            let rel = (at - i.ip()) as usize;
            let c = dec.get_constant_offsets(&i);
            let part = if c.has_immediate() && rel >= c.immediate_offset() && rel < c.immediate_offset() + c.immediate_size() {
                "immediate"
            } else if c.has_displacement() && rel >= c.displacement_offset() && rel < c.displacement_offset() + c.displacement_size() {
                "displacement"
            } else if !c.has_displacement() && c.has_immediate() && rel + 1 == c.immediate_offset() && i.op0_kind() == OpKind::Register {
                // `0F 71 D0 07` (psrlw mm0, 7): the byte before the immediate is the ModRM, whose
                // reg field picks the operation (/2 psrlw, /6 psllw).
                "ModRM"
            } else {
                "OPCODE"
            };
            let mut t = String::new();
            fmt.format(&i, &mut t);
            return format!("{part} of `{t}` at {:#x}", i.ip());
        }
    }
    "past the last instruction".into()
}

pub fn run(exe: &str, functions: &str) {
    let img = Image::load(exe);
    let funcs: Vec<serde_json::Value> = serde_json::from_str(&fs::read_to_string(functions).expect("cannot read Functions.json")).unwrap();
    let hex = |s: &str| u64::from_str_radix(s.trim_start_matches("0x"), 16).unwrap();
    let mut fmt = IntelFormatter::new();
    let code: Vec<(u64, Vec<Instruction>)> = funcs
        .iter()
        .map(|f| {
            let ranges: Vec<(u64, u64)> = f["ranges"].as_array().unwrap().iter().map(|r| (hex(r[0].as_str().unwrap()), hex(r[1].as_str().unwrap()) + 1)).collect();
            (hex(f["entry"].as_str().unwrap()), instructions(&img, &ranges))
        })
        .collect();

    // 1. The copies.
    let mut copies: Vec<Copy> = Vec::new();
    let mut patches: BTreeMap<u64, BTreeSet<(u64, usize, u64, String)>> = BTreeMap::new(); // routine -> (off, size, site, text)
    for (entry, ins) in &code {
        let mut dests: Vec<(usize, Register, Vec<u64>)> = Vec::new();
        for (k, i) in ins.iter().enumerate() {
            if i.code() != Code::Movsd_m32_m32 || !i.has_rep_prefix() {
                continue;
            }
            let Value::Const(routine) = value_before(ins, k, Register::ESI) else { continue };
            if !img.in_code(routine) {
                continue;
            }
            let Value::Const(dwords) = value_before(ins, k, Register::ECX) else { continue };
            let tail = match ins.get(k + 1).map(|n| n.code()) {
                Some(Code::Movsw_m16_m16) => 2,
                Some(Code::Movsb_m8_m8) => 1,
                _ => 0,
            };
            // The buffer: what edi was set from (`mov edi, eax`), and that register's value.
            let base = ins[k.saturating_sub(16)..k].iter().rev().find(|p| writes(p, Register::EDI)).and_then(|p| (p.op1_kind() == OpKind::Register).then(|| p.op1_register())).unwrap_or(Register::EDI);
            let buffer = value_before(ins, k, base);
            // The global the pointer is stored in: the next `mov [global], base` after the copy.
            let pointer = ins[k + 1..].iter().take(8).find(|n| n.mnemonic() == Mnemonic::Mov && n.op0_kind() == OpKind::Memory && n.memory_base() == Register::None && n.op1_kind() == OpKind::Register && n.op1_register() == base).map(|n| n.memory_displacement64());
            let size = 4 * dwords + tail;
            copies.push(Copy { site: i.ip(), function: *entry, routine, size, buffer, pointer });
            match dests.iter_mut().find(|d| d.1 == base) {
                Some(d) => d.2.push(routine),
                None => dests.push((k, base, vec![routine])),
            }
        }
        // Patches by the copying function itself (every copy in it, through its buffer register).
        for (k, base, routines) in &dests {
            for &routine in routines {
                let size = copies.iter().find(|c| c.routine == routine).unwrap().size;
                for (site, off, n, t) in patches_through(ins, *k + 1, *base, size, &mut fmt) {
                    patches.entry(routine).or_default().insert((off, n, site, t));
                }
            }
        }
    }

    // 2. Arguments: where a copy's buffer is an argument, the caller passes it; find the buffer
    //    and the pointer's global at the call site (`mov ecx, X; and ecx, -32; mov [global], ecx;
    //    ... push ecx; call`).
    for c in copies.iter_mut() {
        let Value::Arg(_) = c.buffer else { continue };
        for (_, ins) in &code {
            for (k, i) in ins.iter().enumerate() {
                if i.flow_control() == FlowControl::Call && i.near_branch_target() == c.function {
                    if let Some(push) = ins[..k].iter().rev().find(|p| p.mnemonic() == Mnemonic::Push) {
                        if push.op0_kind() == OpKind::Register {
                            let r = push.op0_register();
                            c.buffer = value_before(ins, k, r);
                            c.pointer = ins[k.saturating_sub(16)..k].iter().find(|n| n.mnemonic() == Mnemonic::Mov && n.op0_kind() == OpKind::Memory && n.memory_base() == Register::None && n.op1_kind() == OpKind::Register && n.op1_register() == r).map(|n| n.memory_displacement64());
                        }
                    }
                }
            }
        }
    }

    // 3. Uses of the pointers: `call [global]`, or the pointer passed as an argument (a push of a
    //    register loaded from the global, between the previous call and this one; argument 1 is
    //    the last push). The callee patches (argument 1: `[esp+4]` -> base -> `mov [base+off]`)
    //    or calls through an argument (`call [esp+N]`). Several routines can share one global
    //    (f_0040cba0 picks one of three by color depth).
    let mut by_pointer: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for c in &copies {
        if let Some(p) = c.pointer {
            by_pointer.entry(p).or_default().push(c.routine);
        }
    }
    let size_of = |r: u64| copies.iter().find(|c| c.routine == r).unwrap().size;
    let mut direct_calls: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    let mut passed: BTreeMap<u64, BTreeSet<(u64, usize)>> = BTreeMap::new(); // routine -> (callee, argument)
    for (_, ins) in &code {
        for (k, i) in ins.iter().enumerate() {
            if i.flow_control() == FlowControl::IndirectCall && i.op0_kind() == OpKind::Memory && i.memory_base() == Register::None {
                for &routine in by_pointer.get(&i.memory_displacement64()).into_iter().flatten() {
                    direct_calls.entry(routine).or_default().push(i.ip());
                }
            }
            if i.flow_control() == FlowControl::Call {
                let mut argument = 0;
                for at in (0..k).rev() {
                    let p = &ins[at];
                    if matches!(p.flow_control(), FlowControl::Call | FlowControl::IndirectCall | FlowControl::Return | FlowControl::UnconditionalBranch) {
                        break;
                    }
                    if p.mnemonic() != Mnemonic::Push {
                        continue;
                    }
                    argument += 1;
                    if p.op0_kind() != OpKind::Register {
                        continue;
                    }
                    if let Value::Global(g) = value_before(ins, at, p.op0_register().full_register32()) {
                        for &routine in by_pointer.get(&g).into_iter().flatten() {
                            passed.entry(routine).or_default().insert((i.near_branch_target(), argument));
                        }
                    }
                }
            }
        }
    }
    let mut through_argument: BTreeMap<u64, Vec<u64>> = BTreeMap::new(); // callee -> its `call [esp+N]` sites
    for (routine, uses) in &passed {
        let size = size_of(*routine);
        for &(callee, argument) in uses {
            let callee = &callee;
            let Some((_, ins)) = code.iter().find(|(e, _)| e == callee) else { continue };
            let base = ins.iter().take(4).find(|i| i.mnemonic() == Mnemonic::Mov && i.op1_kind() == OpKind::Memory && i.memory_base() == Register::ESP && i.memory_displacement32() == 4).map(|i| (i, i.op0_register()));
            if let (Some((first, base)), 1) = (base, argument) {
                let from = ins.iter().position(|x| x.ip() == first.ip()).unwrap() + 1;
                for (site, off, n, t) in patches_through(ins, from, base, size, &mut fmt) {
                    patches.entry(*routine).or_default().insert((off, n, site, t));
                }
            }
            let calls: Vec<u64> = ins.iter().filter(|i| i.flow_control() == FlowControl::IndirectCall && i.op0_kind() == OpKind::Memory && i.memory_base() == Register::ESP).map(|i| i.ip()).collect();
            if !calls.is_empty() {
                through_argument.insert(*callee, calls);
            }
        }
    }

    // 4. Report.
    let mut breaks_total = 0;
    let (mut opcode_total, mut modrm_total, mut instructions_total) = (0, 0, 0);
    for c in &copies {
        let buffer = match &c.buffer {
            Value::Const(a) => format!("{a:#x}"),
            other => format!("{other:?}"),
        };
        let pointer = c.pointer.map(|p| format!("{p:#x}")).unwrap_or("?".into());
        println!("copy {:#x}: {} bytes by f_{:08x} at {:#x} to {buffer}, pointer in {pointer}", c.routine, c.size, c.function, c.site);
        // Relative jumps and calls that leave the routine would point elsewhere once copied.
        let bytes = &img.bytes_at(c.routine).unwrap()[..c.size as usize];
        let mut dec = Decoder::with_ip(32, bytes, c.routine, DecoderOptions::NONE);
        let (mut count, mut rets) = (0, 0);
        while dec.can_decode() {
            let i = dec.decode();
            count += 1;
            rets += (i.flow_control() == FlowControl::Return) as usize;
            let relative = matches!(i.op0_kind(), OpKind::NearBranch32 | OpKind::NearBranch16);
            if relative && (i.near_branch_target() < c.routine || i.near_branch_target() >= c.routine + c.size) {
                let mut t = String::new();
                fmt.format(&i, &mut t);
                println!("  LEAVES THE ROUTINE: `{t}` at {:#x}", i.ip());
                breaks_total += 1;
            }
        }
        let n = patches.get(&c.routine).map_or(0, |p| p.len());
        instructions_total += count;
        println!("  {count} instructions, {rets} ret, {n} patches");
        for (off, size, site, t) in patches.get(&c.routine).into_iter().flatten() {
            let f = field(&img, c.routine, c.size, *off, &mut fmt);
            opcode_total += f.starts_with("OPCODE") as usize;
            modrm_total += f.starts_with("ModRM") as usize;
            println!("  patch +{off:#x} ({size} bytes) by `{t}` at {site:#x}: {f}");
        }
        for site in direct_calls.get(&c.routine).into_iter().flatten() {
            println!("  called at {site:#x} (call [pointer])");
        }
        for (callee, argument) in passed.get(&c.routine).into_iter().flatten() {
            let how = if through_argument.contains_key(callee) { "calls through an argument" } else if *argument == 1 { "patches" } else { "?" };
            println!("  passed to f_{callee:08x} as argument {argument} ({how})");
        }
    }
    let routines: BTreeSet<u64> = copies.iter().map(|c| c.routine).collect();
    let patched = routines.iter().filter(|r| patches.contains_key(r)).count();
    let called = routines.iter().filter(|r| direct_calls.contains_key(r) || passed.get(r).is_some_and(|cs| cs.iter().any(|(c, _)| through_argument.contains_key(c)))).count();
    let functions: BTreeSet<u64> = copies.iter().map(|c| c.function).collect();
    println!("RESULT copies={} routines={} copying-functions={} patched={patched} called={called} instructions={instructions_total}", copies.len(), routines.len(), functions.len());
    println!("RESULT patches={} modrm-patches={modrm_total} opcode-patches={opcode_total} leaving-jumps={breaks_total}", patches.values().map(|p| p.len()).sum::<usize>());
}
