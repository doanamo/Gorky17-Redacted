//! Translation rules: one x86 instruction -> C statements.
//!
//! Every rule produces plain C that uses only `guest.h`: registers are fields of `c` (with their
//! 8- and 16-bit parts, e.g. `c->al`), memory goes through `M8`/`M16`/`M32`, and flags live in
//! the function's local `Flags f`, set by helpers such as `add32(&f, a, b)`.
//!
//! Control flow (jumps, calls, ret) needs to know about the whole function and is translated
//! in `function.rs`; this file handles everything that runs straight through.

use iced_x86::{ConditionCode, Instruction, Mnemonic, OpKind, Register};

pub type Rule = Result<String, String>;

/// C name of a register, with its size in bits.
pub fn register(r: Register) -> Result<(String, u32), String> {
    let (name, bits) = match r {
        Register::EAX => ("eax", 32),
        Register::ECX => ("ecx", 32),
        Register::EDX => ("edx", 32),
        Register::EBX => ("ebx", 32),
        Register::ESP => ("esp", 32),
        Register::EBP => ("ebp", 32),
        Register::ESI => ("esi", 32),
        Register::EDI => ("edi", 32),
        Register::AX => ("ax", 16),
        Register::CX => ("cx", 16),
        Register::DX => ("dx", 16),
        Register::BX => ("bx", 16),
        Register::SP => ("sp", 16),
        Register::BP => ("bp", 16),
        Register::SI => ("si", 16),
        Register::DI => ("di", 16),
        Register::AL => ("al", 8),
        Register::CL => ("cl", 8),
        Register::DL => ("dl", 8),
        Register::BL => ("bl", 8),
        Register::AH => ("ah", 8),
        Register::CH => ("ch", 8),
        Register::DH => ("dh", 8),
        Register::BH => ("bh", 8),
        _ => return Err(format!("register {r:?}")),
    };
    Ok((format!("c->{name}"), bits))
}

/// C expression for the guest address of the memory operand: base + index*scale + displacement.
pub fn address(ins: &Instruction) -> Result<String, String> {
    let mut parts = Vec::new();
    match ins.memory_segment() {
        Register::DS | Register::SS | Register::ES => {} // flat memory: segment base 0
        Register::FS => parts.push("c->fs_base".to_string()), // the thread's data block (fs:[0])
        s => return Err(format!("segment {s:?}")),
    }
    if ins.memory_base() != Register::None {
        parts.push(register(ins.memory_base())?.0);
    }
    if ins.memory_index() != Register::None {
        let index = register(ins.memory_index())?.0;
        parts.push(match ins.memory_index_scale() {
            1 => index,
            s => format!("{index} * {s}"),
        });
    }
    let disp = ins.memory_displacement32();
    if disp != 0 || parts.is_empty() {
        parts.push(format!("0x{disp:x}u"));
    }
    Ok(parts.join(" + "))
}

/// Size in bits of operand `n` (registers and memory; immediates take the size of operand 0).
pub fn size(ins: &Instruction, n: u32) -> Result<u32, String> {
    match ins.op_kind(n) {
        OpKind::Register => Ok(register(ins.op_register(n))?.1),
        OpKind::Memory => match ins.memory_size().size() {
            s @ (1 | 2 | 4) => Ok(s as u32 * 8),
            s => Err(format!("memory operand of {s} bytes")),
        },
        _ if n > 0 => size(ins, 0),
        kind => Err(format!("operand kind {kind:?}")),
    }
}

/// C expression for operand `n`. Registers and memory are lvalues (usable on both sides of `=`).
/// Immediates are truncated to `bits` (they are stored sign-extended by the decoder).
pub fn operand(ins: &Instruction, n: u32, bits: u32) -> Result<String, String> {
    match ins.op_kind(n) {
        OpKind::Register => Ok(register(ins.op_register(n))?.0),
        OpKind::Memory => {
            let accessor = match size(ins, n)? {
                8 => "M8",
                16 => "M16",
                _ => "M32",
            };
            Ok(format!("{accessor}({})", address(ins)?))
        }
        OpKind::Immediate8 | OpKind::Immediate16 | OpKind::Immediate32 | OpKind::Immediate8to16 | OpKind::Immediate8to32 => {
            let mask = if bits == 32 { u32::MAX as u64 } else { (1u64 << bits) - 1 };
            Ok(format!("0x{:x}u", ins.immediate(n) & mask))
        }
        kind => Err(format!("operand kind {kind:?}")),
    }
}

/// The condition of a jcc/setcc as a macro from guest.h, e.g. `CC_L(f)`.
pub fn condition(cc: ConditionCode) -> Result<&'static str, String> {
    Ok(match cc {
        ConditionCode::o => "CC_O(f)",
        ConditionCode::no => "CC_NO(f)",
        ConditionCode::b => "CC_B(f)",
        ConditionCode::ae => "CC_AE(f)",
        ConditionCode::e => "CC_E(f)",
        ConditionCode::ne => "CC_NE(f)",
        ConditionCode::be => "CC_BE(f)",
        ConditionCode::a => "CC_A(f)",
        ConditionCode::s => "CC_S(f)",
        ConditionCode::ns => "CC_NS(f)",
        ConditionCode::p => "CC_P(f)",
        ConditionCode::np => "CC_NP(f)",
        ConditionCode::l => "CC_L(f)",
        ConditionCode::ge => "CC_GE(f)",
        ConditionCode::le => "CC_LE(f)",
        ConditionCode::g => "CC_G(f)",
        ConditionCode::None => return Err("no condition code".into()),
    })
}

fn int_type(bits: u32) -> &'static str {
    match bits {
        8 => "uint8_t",
        16 => "uint16_t",
        _ => "uint32_t",
    }
}

/// C statements for an instruction that doesn't change the flow of control.
pub fn translate(ins: &Instruction) -> Rule {
    use Mnemonic::*;
    let bits = || size(ins, 0);
    let op = |n: u32| -> Result<String, String> { operand(ins, n, size(ins, 0)?) };
    let m = ins.mnemonic();
    match m {
        Nop => Ok(";".into()),
        Mov => Ok(format!("{} = {};", op(0)?, op(1)?)),
        // movzx: unsigned source types widen with zeros; movsx: go through the signed type.
        Movzx => Ok(format!("{} = {};", op(0)?, op(1)?)),
        Movsx => Ok(format!(
            "{} = ({})(int{}_t){};",
            op(0)?,
            int_type(bits()?),
            size(ins, 1)?,
            op(1)?
        )),
        Lea => Ok(format!("{} = {};", op(0)?, address(ins)?)),
        Xchg => Ok(format!(
            "{{ {} t = {}; {} = {}; {} = t; }}",
            int_type(bits()?),
            op(0)?,
            op(0)?,
            op(1)?,
            op(1)?
        )),
        Add | Adc | Sub | Sbb => {
            let name = format!("{m:?}").to_lowercase();
            Ok(format!("{d} = {name}{}(&f, {d}, {});", bits()?, op(1)?, d = op(0)?))
        }
        Cmp => Ok(format!("sub{}(&f, {}, {});", bits()?, op(0)?, op(1)?)),
        And | Or | Xor => {
            let c_op = match m {
                And => "&",
                Or => "|",
                _ => "^",
            };
            Ok(format!("{d} = logic{}(&f, {d} {c_op} {});", bits()?, op(1)?, d = op(0)?))
        }
        Test => Ok(format!("logic{}(&f, {} & {});", bits()?, op(0)?, op(1)?)),
        Inc | Dec | Neg => {
            let name = format!("{m:?}").to_lowercase();
            Ok(format!("{d} = {name}{}(&f, {d});", bits()?, d = op(0)?))
        }
        Not => Ok(format!("{d} = ({})~{d};", int_type(bits()?), d = op(0)?)),
        Shl | Sal | Shr | Sar | Rol | Ror | Rcr => {
            let name = if m == Sal { "shl".into() } else { format!("{m:?}").to_lowercase() };
            let count = match ins.op_kind(1) {
                OpKind::Register => register(ins.op_register(1))?.0,
                _ => format!("{}", ins.immediate(1) as u8),
            };
            Ok(format!("{d} = {name}{}(&f, {d}, {count});", bits()?, d = op(0)?))
        }
        Shld if bits()? == 32 => {
            let count = match ins.op_kind(2) {
                OpKind::Register => register(ins.op_register(2))?.0,
                _ => format!("{}", ins.immediate(2) as u8),
            };
            Ok(format!("{d} = shld32(&f, {d}, {}, {count});", op(1)?, d = op(0)?))
        }
        Imul => match (ins.op_count(), bits()?) {
            (1, 32) => Ok(format!("imul32_wide(c, &f, {});", op(0)?)),
            (1, 8) => Ok(format!("imul8_wide(c, &f, {});", op(0)?)),
            (2, b @ (16 | 32)) => Ok(format!("{d} = imul{b}(&f, {d}, {});", op(1)?, d = op(0)?)),
            (3, b @ (16 | 32)) => Ok(format!("{} = imul{b}(&f, {}, {});", op(0)?, op(1)?, op(2)?)),
            (n, b) => Err(format!("imul with {n} operands of {b} bits")),
        },
        Mul => match bits()? {
            32 => Ok(format!("mul32(c, &f, {});", op(0)?)),
            8 => Ok(format!("mul8(c, &f, {});", op(0)?)),
            b => Err(format!("mul of {b} bits")),
        },
        Div | Idiv if bits()? == 32 => {
            let name = format!("{m:?}").to_lowercase();
            Ok(format!("{name}32(c, 0x{:x}u, {});", ins.ip(), op(0)?))
        }
        Pushfd => Ok("push32(c, eflags(c, &f));".into()),
        Popfd => Ok("set_eflags(c, &f, pop32(c));".into()),
        Cdq => Ok("c->edx = (uint32_t)((int32_t)c->eax >> 31);".into()),
        Sahf => Ok("sahf(c, &f);".into()),
        Cld => Ok("c->df = 0;".into()),
        Std => Ok("c->df = 1;".into()),
        Leave => Ok("c->esp = c->ebp; c->ebp = pop32(c);".into()),
        Xlatb => Ok("c->al = M8(c->ebx + c->al);".into()),
        // push imm8 pushes the sign-extended value as 32 bits.
        Push if ins.op_kind(0) != OpKind::Register && ins.op_kind(0) != OpKind::Memory => {
            Ok(format!("push32(c, {});", operand(ins, 0, 32)?))
        }
        Push if bits()? == 32 => Ok(format!("push32(c, {});", op(0)?)),
        // The address of `pop [esp+n]` uses esp after the pop, so the value goes through a temporary.
        Pop if bits()? == 32 => Ok(format!("{{ uint32_t v = pop32(c); {} = v; }}", op(0)?)),
        Seta | Setae | Setb | Setbe | Sete | Setg | Setge | Setl | Setle | Setne | Setno | Setnp | Setns | Seto | Setp | Sets => {
            Ok(format!("{} = {};", op(0)?, condition(ins.condition_code())?))
        }
        _ => Err(format!("instruction {}", format!("{m:?}").to_lowercase())),
    }
}
