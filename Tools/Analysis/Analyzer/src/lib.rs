//! Code shared by the analyzer and the recompiler (`Tools/Recompiler/`): reading gorky17.exe and
//! resolving MSVC switch tables.

use iced_x86::{Instruction, Mnemonic, OpKind, Register};
use std::collections::BTreeMap;
use std::fs;

/// Minimal PE reader: image base and sections, enough to map addresses to file offsets.
pub struct Image {
    pub data: Vec<u8>,
    pub base: u64,
    pub sections: Vec<(String, u64, u64, usize, usize)>, // name, start addr, end addr (excl.), raw offset, raw size
    pub text: (u64, u64),                                // .text start, end of real code (virtual size)
}

impl Image {
    pub fn load(path: &str) -> Image {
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
    pub fn bytes_at(&self, addr: u64) -> Option<&[u8]> {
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

    pub fn u32_at(&self, addr: u64) -> Option<u64> {
        let b = self.bytes_at(addr)?;
        (b.len() >= 4).then(|| u32::from_le_bytes(b[..4].try_into().unwrap()) as u64)
    }

    pub fn in_code(&self, addr: u64) -> bool {
        addr >= self.text.0 && addr < self.text.1
    }
}

/// Resolves an MSVC switch jump `jmp [idx*4 + table]` from the instructions before it
/// (`window`, in program order). Two shapes:
///   one level:  cmp idx, N        ; ja default ; jmp [idx*4 + table]          -> N+1 entries
///   two levels: cmp x, N ; ja ... ; mov idx8, byte [x + bytes] ; jmp [idx*4 + table]
///               -> entries = max(bytes[0..=N]) + 1
/// The optimizer may move unrelated instructions (e.g. FPU code) between the cmp and the ja.
/// The bound can also come from a register loaded with a constant (`mov ebp, 4; cmp eax, ebp`),
/// from a mask (`and edx, 3`), or from a compare on the variable the index was loaded from.
pub fn switch_targets(img: &Image, jmp: &Instruction, window: &[Instruction]) -> Option<Vec<u64>> {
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
