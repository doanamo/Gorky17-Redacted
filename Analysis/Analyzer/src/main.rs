//! Independent cross-check of Ghidra's function boundaries.
//!
//! For every function in Ghidra's export (Functions.json), decode the function ourselves
//! with iced-x86, starting at its entry, the same way a disassembler follows code:
//!   - continue to the next instruction (also after calls, except calls to no-return functions)
//!   - follow both sides of conditional jumps, and the target of unconditional jumps
//!   - stop at ret / int3 / invalid bytes
//!   - resolve MSVC switch tables `jmp [reg*4 + table]` using the bound from the preceding `cmp reg, N`
//!   - a jump to another function's entry is a tail call: not part of this function
//! Then compare the bytes we reached with Ghidra's body ranges for that function.
//!
//! A second mode, `inventory`, walks the functions the same way and counts every reachable
//! instruction (once, even if shared): by mnemonic, by CPU feature, prefixes and segment
//! overrides, plus examples of rare instructions. That's the to-do list for the translator.
//!
//! Usage: analyzer <gorky17.exe> <Functions.json> <CrossCheck.json>
//!        analyzer inventory <gorky17.exe> <Functions.json> <Instructions.json>

use iced_x86::{Decoder, DecoderOptions, FlowControl, Formatter, Instruction, IntelFormatter, Mnemonic, OpKind, Register};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;

/// Minimal PE reader: image base and sections, enough to map addresses to file offsets.
struct Image {
    data: Vec<u8>,
    base: u64,
    sections: Vec<(String, u64, u64, usize, usize)>, // name, start addr, end addr (excl.), raw offset, raw size
    text: (u64, u64),                                // .text start, end of real code (virtual size)
}

impl Image {
    fn load(path: &str) -> Image {
        let data = fs::read(path).expect("cannot read exe");
        let u16_at = |o: usize| u16::from_le_bytes([data[o], data[o + 1]]) as usize;
        let u32_at = |o: usize| u32::from_le_bytes(data[o..o + 4].try_into().unwrap()) as usize;
        let pe = u32_at(0x3c);
        let count = u16_at(pe + 6);
        let opt = pe + 24;
        let base = u32_at(opt + 28) as u64;
        let first = opt + u16_at(pe + 20);
        let mut sections = Vec::new();
        let mut text = (0, 0);
        for i in 0..count {
            let s = first + i * 40;
            let name = String::from_utf8_lossy(&data[s..s + 8]).trim_end_matches('\0').to_string();
            let (vsize, va, rsize, roff) = (u32_at(s + 8), u32_at(s + 12), u32_at(s + 16), u32_at(s + 20));
            let start = base + va as u64;
            if name == ".text" {
                text = (start, start + vsize as u64);
            }
            sections.push((name, start, start + vsize.max(rsize) as u64, roff, rsize));
        }
        Image { data, base, sections, text }
    }

    /// File bytes from `addr` to the end of its section's raw data.
    fn bytes_at(&self, addr: u64) -> Option<&[u8]> {
        for (_, start, end, roff, rsize) in &self.sections {
            if addr >= *start && addr < *end {
                let off = (addr - start) as usize;
                if off >= *rsize {
                    return None;
                }
                return Some(&self.data[roff + off..roff + rsize]);
            }
        }
        None
    }

    fn u32_at(&self, addr: u64) -> Option<u64> {
        let b = self.bytes_at(addr)?;
        (b.len() >= 4).then(|| u32::from_le_bytes(b[..4].try_into().unwrap()) as u64)
    }

    fn in_code(&self, addr: u64) -> bool {
        addr >= self.text.0 && addr < self.text.1
    }
}

#[derive(Default)]
struct Notes {
    switches: usize,
    unresolved_indirect_jumps: usize,
    tail_calls: usize,
    invalid: usize,
    fell_into_next_function: usize,
    unresolved_at: Vec<u64>, // addresses of indirect jumps we couldn't resolve
}

/// Decodes one function; returns the byte intervals reached (merged) and notes.
fn walk(img: &Image, entry: u64, starts: &HashSet<u64>, no_return: &HashSet<u64>) -> (Vec<(u64, u64)>, Notes) {
    let mut notes = Notes::default();
    let mut seen: BTreeMap<u64, u64> = BTreeMap::new(); // instruction start -> end (excl.)
    let mut work = vec![entry];
    let mut pending: Vec<Instruction> = Vec::new(); // indirect jumps, resolved after the walk
    loop {
    while let Some(block) = work.pop() {
        if seen.contains_key(&block) || !img.in_code(block) {
            continue;
        }
        if block != entry && starts.contains(&block) {
            notes.tail_calls += 1;
            continue;
        }
        let Some(bytes) = img.bytes_at(block) else { continue };
        let mut decoder = Decoder::with_ip(32, bytes, block, DecoderOptions::NONE);
        let mut ins = Instruction::default();
        while decoder.can_decode() {
            let ip = decoder.ip();
            if seen.contains_key(&ip) {
                break;
            }
            if ip != entry && starts.contains(&ip) {
                notes.fell_into_next_function += 1;
                break;
            }
            decoder.decode_out(&mut ins);
            if ins.is_invalid() {
                notes.invalid += 1;
                break;
            }
            seen.insert(ip, ins.next_ip());
            match ins.flow_control() {
                FlowControl::Next | FlowControl::IndirectCall => {}
                FlowControl::Call => {
                    if no_return.contains(&ins.near_branch_target()) {
                        break;
                    }
                }
                FlowControl::ConditionalBranch => work.push(ins.near_branch_target()),
                FlowControl::UnconditionalBranch => {
                    work.push(ins.near_branch_target());
                    break;
                }
                FlowControl::IndirectBranch => {
                    pending.push(ins);
                    break;
                }
                FlowControl::Return | FlowControl::Interrupt | FlowControl::Exception
                | FlowControl::XbeginXabortXend => break,
            }
        }
    }
    // Resolve indirect jumps now that the instructions before them are known (decoded forward,
    // so correctly aligned). New targets may lead to more code and more jumps: repeat.
    let before = pending.len();
    pending.retain(|jmp| {
        let window = window_before(img, &seen, jmp.ip());
        match switch_targets(img, jmp, &window) {
            Some(targets) => {
                notes.switches += 1;
                work.extend(targets);
                false
            }
            None => true,
        }
    });
    if pending.len() == before {
        break;
    }
    }
    notes.unresolved_indirect_jumps = pending.len();
    notes.unresolved_at = pending.iter().map(|j| j.ip()).collect();
    // Merge instruction spans into intervals [start, end)
    let mut merged: Vec<(u64, u64)> = Vec::new();
    for (&s, &e) in &seen {
        match merged.last_mut() {
            Some(last) if last.1 >= s => last.1 = last.1.max(e),
            _ => merged.push((s, e)),
        }
    }
    (merged, notes)
}

/// The instructions leading up to `ip`, taken from what the walk already decoded forward
/// (so correctly aligned): repeatedly step to the instruction that ends where the current one
/// starts. Returns them in program order, at most 64.
fn window_before(img: &Image, seen: &BTreeMap<u64, u64>, ip: u64) -> Vec<Instruction> {
    let ends: HashMap<u64, u64> = seen.iter().map(|(&s, &e)| (e, s)).collect();
    let mut starts = Vec::new();
    let mut at = ip;
    while let Some(&s) = ends.get(&at) {
        starts.push(s);
        at = s;
        if starts.len() == 64 { break; }
    }
    starts.reverse();
    starts.iter().filter_map(|&s| {
        let bytes = img.bytes_at(s)?;
        let mut dec = Decoder::with_ip(32, bytes, s, DecoderOptions::NONE);
        Some(dec.decode())
    }).collect()
}

/// Resolves an MSVC switch jump `jmp [idx*4 + table]` from the instructions before it
/// (`window`, in program order). Two shapes:
///   one level:  cmp idx, N        ; ja default ; jmp [idx*4 + table]          -> N+1 entries
///   two levels: cmp x, N ; ja ... ; mov idx8, byte [x + bytes] ; jmp [idx*4 + table]
///               -> entries = max(bytes[0..=N]) + 1
/// The optimizer may move unrelated instructions (e.g. FPU code) between the cmp and the ja.
/// The bound can also come from a register loaded with a constant (`mov ebp, 4; cmp eax, ebp`),
/// from a mask (`and edx, 3`), or from a compare on the variable the index was loaded from.
fn switch_targets(img: &Image, jmp: &Instruction, window: &[Instruction]) -> Option<Vec<u64>> {
    if jmp.op0_kind() != OpKind::Memory || jmp.memory_base() != Register::None || jmp.memory_index_scale() != 4 {
        return None;
    }
    let index = jmp.memory_index().full_register32();
    let table = jmp.memory_displacement32() as u64;
    // Walk the window backwards: optional byte-table load into `index`, then the bound check
    let mut cmp_reg = index;
    let mut byte_table: Option<u64> = None;
    let mut bound: Option<u64> = None;
    let mut consts: BTreeMap<Register, u64> = BTreeMap::new();
    for i in window {
        if i.mnemonic() == Mnemonic::Mov && i.op0_kind() == OpKind::Register && i.op1_kind() == OpKind::Immediate32 {
            consts.insert(i.op0_register().full_register32(), i.immediate(1) & 0xffff_ffff);
        }
    }
    // If the index register was loaded from a variable (`mov edx, [ebp-0x10]`), the bound check
    // may compare that variable in memory instead (`cmp dword ptr [ebp-0x10], N`).
    let mut index_source: Option<(Register, u64)> = None;
    for i in window.iter().rev() {
        let writes_index = i.op0_kind() == OpKind::Register && i.op0_register().full_register32() == cmp_reg;
        // `and idx, MASK` limits the index to 0..=MASK
        if writes_index && i.mnemonic() == Mnemonic::And
            && matches!(i.op1_kind(), OpKind::Immediate8to32 | OpKind::Immediate32 | OpKind::Immediate8)
        {
            bound = Some(i.immediate(1) & 0xffff_ffff);
            break;
        }
        if writes_index && index_source.is_none() && i.mnemonic() == Mnemonic::Mov
            && i.op1_kind() == OpKind::Memory && i.memory_size().size() == 4 && i.memory_index() == Register::None
        {
            index_source = Some((i.memory_base(), i.memory_displacement32() as u64));
            continue;
        }
        if let Some((base, disp)) = index_source {
            if i.mnemonic() == Mnemonic::Cmp && i.op0_kind() == OpKind::Memory && i.memory_base() == base
                && i.memory_displacement32() as u64 == disp
                && matches!(i.op1_kind(), OpKind::Immediate8to32 | OpKind::Immediate32 | OpKind::Immediate8)
            {
                bound = Some(i.immediate(1) & 0xffff_ffff);
                break;
            }
        }
        if byte_table.is_none() && writes_index && matches!(i.mnemonic(), Mnemonic::Mov | Mnemonic::Movzx)
            && i.op1_kind() == OpKind::Memory && i.memory_size().size() == 1 && i.memory_index() == Register::None
            && i.memory_base() != Register::None
        {
            byte_table = Some(i.memory_displacement32() as u64);
            cmp_reg = i.memory_base().full_register32();
            continue;
        }
        if i.mnemonic() == Mnemonic::Cmp && i.op0_kind() == OpKind::Register && i.op0_register().full_register32() == cmp_reg {
            bound = match i.op1_kind() {
                OpKind::Immediate8to32 | OpKind::Immediate32 | OpKind::Immediate8 => Some(i.immediate(1) & 0xffff_ffff),
                OpKind::Register => consts.get(&i.op1_register().full_register32()).copied(),
                _ => None,
            };
            break;
        }
    }
    let bound = bound.filter(|&b| b < 1024)?;
    let entries = match byte_table {
        None => bound + 1,
        Some(bt) => {
            let bytes = img.bytes_at(bt)?;
            if bytes.len() <= bound as usize { return None; }
            *bytes[..=bound as usize].iter().max()? as u64 + 1
        }
    };
    let targets: Vec<u64> = (0..entries)
        .filter_map(|k| img.u32_at(table + 4 * k))
        .filter(|&t| img.in_code(t))
        .collect();
    (!targets.is_empty()).then_some(targets)
}

fn total(iv: &[(u64, u64)]) -> u64 {
    iv.iter().map(|(s, e)| e - s).sum()
}

fn overlap(a: &[(u64, u64)], b: &[(u64, u64)]) -> u64 {
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        let lo = a[i].0.max(b[j].0);
        let hi = a[i].1.min(b[j].1);
        if lo < hi {
            n += hi - lo;
        }
        if a[i].1 < b[j].1 { i += 1 } else { j += 1 }
    }
    n
}

fn hex(s: &str) -> u64 {
    u64::from_str_radix(s.trim_start_matches("0x"), 16).unwrap()
}

/// `analyzer inventory`: counts every reachable instruction (see the module comment).
fn inventory(exe: &str, functions: &str, out: &str) {
    let img = Image::load(exe);
    let funcs: Vec<serde_json::Value> =
        serde_json::from_str(&fs::read_to_string(functions).expect("cannot read Functions.json")).unwrap();
    let starts: HashSet<u64> = funcs.iter().map(|f| hex(f["entry"].as_str().unwrap())).collect();
    let no_return: HashSet<u64> = funcs.iter()
        .filter(|f| f["noReturn"].as_bool().unwrap_or(false))
        .map(|f| hex(f["entry"].as_str().unwrap())).collect();

    let mut done: HashSet<u64> = HashSet::new(); // instruction addresses already counted
    let mut by_mnemonic: BTreeMap<String, (u64, u64)> = BTreeMap::new(); // name -> (count, example address)
    let mut by_feature: BTreeMap<String, u64> = BTreeMap::new();
    let mut prefixes: BTreeMap<&str, u64> = BTreeMap::new();
    let mut fs_examples: BTreeMap<String, (u64, u64)> = BTreeMap::new(); // instruction text -> (count, address)
    let mut total = 0u64;
    let mut fmt = IntelFormatter::new();
    let mut text = String::new();

    for f in &funcs {
        let entry = hex(f["entry"].as_str().unwrap());
        let (intervals, _) = walk(&img, entry, &starts, &no_return);
        for (s, e) in intervals {
            // Merged intervals consist of back-to-back instructions, so decoding linearly
            // from the interval start reproduces exactly the instructions the walk found.
            let Some(bytes) = img.bytes_at(s) else { continue };
            let len = ((e - s) as usize).min(bytes.len());
            let mut dec = Decoder::with_ip(32, &bytes[..len], s, DecoderOptions::NONE);
            while dec.can_decode() {
                let ins = dec.decode();
                if ins.is_invalid() || !done.insert(ins.ip()) {
                    continue;
                }
                total += 1;
                let name = format!("{:?}", ins.mnemonic()).to_lowercase();
                let entry = by_mnemonic.entry(name).or_insert((0, ins.ip()));
                entry.0 += 1;
                for feat in ins.cpuid_features() {
                    *by_feature.entry(format!("{:?}", feat)).or_insert(0) += 1;
                }
                if ins.has_rep_prefix() { *prefixes.entry("rep").or_insert(0) += 1; }
                if ins.has_repne_prefix() { *prefixes.entry("repne").or_insert(0) += 1; }
                if ins.has_lock_prefix() { *prefixes.entry("lock").or_insert(0) += 1; }
                let seg = ins.segment_prefix();
                if seg != Register::None {
                    *prefixes.entry(match seg {
                        Register::FS => "fs:", Register::GS => "gs:", Register::ES => "es:",
                        Register::CS => "cs:", Register::SS => "ss:", _ => "ds:",
                    }).or_insert(0) += 1;
                    if seg == Register::FS {
                        text.clear();
                        fmt.format(&ins, &mut text);
                        let e = fs_examples.entry(text.clone()).or_insert((0, ins.ip()));
                        e.0 += 1;
                    }
                }
            }
        }
    }

    let mut sorted: Vec<(&String, &(u64, u64))> = by_mnemonic.iter().collect();
    sorted.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    println!("instructions reachable from all functions: {} ({} different mnemonics)", total, sorted.len());
    println!("most common:");
    for (n, (c, _)) in sorted.iter().take(12) {
        println!("  {:10} {:7} ({:.1}%)", n, c, 100.0 * *c as f64 / total as f64);
    }
    println!("by CPU feature:");
    let mut feats: Vec<(&String, &u64)> = by_feature.iter().collect();
    feats.sort_by(|a, b| b.1.cmp(a.1));
    for (n, c) in &feats {
        println!("  {:12} {:7}", n, c);
    }
    println!("prefixes and segment overrides: {:?}", prefixes);
    println!("instructions using fs: {:?}", fs_examples);
    println!("rare (<= 3 uses):");
    for (n, (c, a)) in sorted.iter().filter(|(_, (c, _))| *c <= 3) {
        println!("  {:10} {:2}  e.g. 0x{:x}", n, c, a);
    }
    let json = serde_json::json!({
        "total": total,
        "mnemonics": sorted.iter().map(|(n, (c, a))| serde_json::json!({"mnemonic": n, "count": c, "example": format!("0x{:x}", a)})).collect::<Vec<_>>(),
        "features": by_feature,
        "prefixes": prefixes,
    });
    fs::write(out, serde_json::to_string_pretty(&json).unwrap()).expect("cannot write output");
    println!("wrote {}", out);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 5 && args[1] == "inventory" {
        inventory(&args[2], &args[3], &args[4]);
        return;
    }
    if args.len() != 4 {
        eprintln!("usage: analyzer <gorky17.exe> <Functions.json> <CrossCheck.json>");
        std::process::exit(2);
    }
    let img = Image::load(&args[1]);
    let funcs: Vec<serde_json::Value> =
        serde_json::from_str(&fs::read_to_string(&args[2]).expect("cannot read Functions.json")).unwrap();

    let starts: HashSet<u64> = funcs.iter().map(|f| hex(f["entry"].as_str().unwrap())).collect();
    let no_return: HashSet<u64> = funcs
        .iter()
        .filter(|f| f["noReturn"].as_bool().unwrap_or(false))
        .map(|f| hex(f["entry"].as_str().unwrap()))
        .collect();

    let (mut exact, mut ours_less, mut ours_more, mut both) = (0, 0, 0, 0);
    let (mut sw, mut unres, mut inv, mut fell) = (0, 0, 0, 0);
    let mut ours_all: BTreeSet<(u64, u64)> = BTreeSet::new();
    let mut ghidra_total = 0u64;
    let mut mismatches = Vec::new();
    // Union of all Ghidra bodies, to tell shared code (inside another function) from code nobody owns
    let mut ghidra_union: Vec<(u64, u64)> = funcs
        .iter()
        .flat_map(|f| f["ranges"].as_array().unwrap().iter()
            .map(|r| (hex(r[0].as_str().unwrap()), hex(r[1].as_str().unwrap()) + 1)))
        .collect();
    ghidra_union.sort();
    let mut merged_union: Vec<(u64, u64)> = Vec::new();
    for (s, e) in ghidra_union {
        match merged_union.last_mut() {
            Some(last) if last.1 >= s => last.1 = last.1.max(e),
            _ => merged_union.push((s, e)),
        }
    }
    let mut shared_bytes = 0u64;
    let mut unresolved_all: BTreeSet<u64> = BTreeSet::new();

    for f in &funcs {
        let entry = hex(f["entry"].as_str().unwrap());
        let mut ghidra: Vec<(u64, u64)> = f["ranges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (hex(r[0].as_str().unwrap()), hex(r[1].as_str().unwrap()) + 1))
            .collect();
        ghidra.sort();
        let (ours, notes) = walk(&img, entry, &starts, &no_return);
        let common = overlap(&ours, &ghidra);
        let only_ours = total(&ours) - common;
        let only_ghidra = total(&ghidra) - common;
        // our extra bytes that Ghidra assigns to some other function = shared code
        let shared = overlap(&ours, &merged_union) - common;
        shared_bytes += shared;
        ghidra_total += total(&ghidra);
        ours_all.extend(ours.iter().copied());
        unresolved_all.extend(notes.unresolved_at.iter().copied());
        sw += notes.switches;
        unres += notes.unresolved_indirect_jumps;
        inv += notes.invalid;
        fell += notes.fell_into_next_function;
        match (only_ours > 0, only_ghidra > 0) {
            (false, false) => exact += 1,
            (false, true) => ours_less += 1,
            (true, false) => ours_more += 1,
            (true, true) => both += 1,
        }
        if only_ours > 0 || only_ghidra > 0 {
            mismatches.push(serde_json::json!({
                "entry": format!("0x{:x}", entry),
                "name": f["name"],
                "ghidraBytes": total(&ghidra), "ourBytes": total(&ours),
                "onlyOurs": only_ours, "onlyOursInOtherFunctions": shared, "onlyGhidra": only_ghidra,
                "switches": notes.switches, "unresolvedIndirectJumps": notes.unresolved_indirect_jumps,
                "tailCalls": notes.tail_calls, "invalid": notes.invalid,
                "fellIntoNextFunction": notes.fell_into_next_function,
            }));
        }
    }

    // Union of everything we reached, as bytes
    let mut union: Vec<(u64, u64)> = Vec::new();
    for (s, e) in ours_all {
        match union.last_mut() {
            Some(last) if last.1 >= s => last.1 = last.1.max(e),
            _ => union.push((s, e)),
        }
    }

    println!("image base 0x{:x}, code 0x{:x}-0x{:x}", img.base, img.text.0, img.text.1);
    println!("functions checked     : {}", funcs.len());
    println!("  exact match         : {} ({:.1}%)", exact, 100.0 * exact as f64 / funcs.len() as f64);
    println!("  we reach less       : {}", ours_less);
    println!("  we reach more       : {}", ours_more);
    println!("  both differ         : {}", both);
    println!("bytes: Ghidra bodies {} (sum over functions), ours (union) {}", ghidra_total, total(&union));
    println!("our extra bytes that Ghidra assigns to another function (shared code): {}", shared_bytes);
    println!("switch tables resolved {}, indirect jumps unresolved {}, invalid {}, fell into next function {}",
        sw, unres, inv, fell);
    // List every unresolved indirect jump with its instruction (each address once)
    let mut fmt = IntelFormatter::new();
    let mut text = String::new();
    println!("unresolved indirect jumps (distinct): {}", unresolved_all.len());
    for &a in &unresolved_all {
        if let Some(bytes) = img.bytes_at(a) {
            let ins = Decoder::with_ip(32, bytes, a, DecoderOptions::NONE).decode();
            text.clear();
            fmt.format(&ins, &mut text);
            println!("  0x{:x}  {}", a, text);
        }
    }
    fs::write(&args[3], serde_json::to_string_pretty(&mismatches).unwrap()).expect("cannot write output");
    println!("wrote {} mismatches to {}", mismatches.len(), args[3]);
}
