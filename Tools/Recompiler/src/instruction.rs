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

/// The "form" of an x87 or MMX instruction: its mnemonic and the shape of its operands, e.g.
/// `fadd m32`, `fadd st0,sti`, `faddp sti,st0`, `fnstsw ax`, `movq mm,m64`. None for other
/// instructions. Every form the game uses gets its own test case (Source/Native/tests/fpu_cases.h).
pub fn x87_form(ins: &Instruction) -> Option<String> {
    let name = format!("{:?}", ins.mnemonic()).to_lowercase();
    if !(name.starts_with('f') || name == "wait" || is_mmx(ins)) {
        return None;
    }
    let ops: Vec<String> = (0..ins.op_count())
        .map(|n| match ins.op_kind(n) {
            OpKind::Register => match ins.op_register(n) {
                Register::ST0 => "st0".to_string(),
                r if (Register::MM0..=Register::MM7).contains(&r) => "mm".to_string(),
                r if (Register::ST1..=Register::ST7).contains(&r) => "sti".to_string(),
                r => format!("{r:?}").to_lowercase(),
            },
            OpKind::Memory => format!("m{}", ins.memory_size().size() * 8),
            k => format!("{k:?}").to_lowercase(),
        })
        .collect();
    Some(if ops.is_empty() { name } else { format!("{name} {}", ops.join(",")) })
}

/// An MMX instruction (it has an MMX register operand, or is `emms`).
pub fn is_mmx(ins: &Instruction) -> bool {
    let mmx = |n: u32| ins.op_kind(n) == OpKind::Register && (Register::MM0..=Register::MM7).contains(&ins.op_register(n));
    ins.mnemonic() == Mnemonic::Emms || (0..ins.op_count()).any(mmx)
}

/// An x87 instruction's C for a function that keeps the x87 stack in locals (guest.h,
/// `X87_LOCALS`): the stack registers, pushes and pops work on the locals; a helper that reads
/// or changes the stack in `c->fpu` gets the state written back before and read again after.
/// Only the helpers below leave the stack alone (they use the status and control words).
pub fn x87_local(code: &str) -> String {
    let code = code
        .replace("ST(", "LST(")
        .replace("fpu_push(c, ", "LPUSH(")
        .replace("fpu_pop(c)", "LPOP()")
        .replace("fpu_status(c)", "fpu_status_top(c, LTOP)");
    let keeps_stack = ["fpu_compare(", "fpu_fist32(", "fpu_fist64(", "fpu_status_top(", "fpu_load80(", "fpu_store80("];
    let mut rest = code.as_str();
    while let Some(at) = rest.find("fpu_") {
        rest = &rest[at..];
        if !keeps_stack.iter().any(|k| rest.starts_with(k)) {
            return format!("X87_OUT(); {code} X87_IN();");
        }
        rest = &rest[4..];
    }
    code
}

/// An instruction's C for a function that keeps the general registers in locals (guest.h,
/// `GPR_LOCALS`): `c->eax`, `c->al`... become `r.eax`, `r.al`..., and the stack and multiply
/// helpers their `_r` forms. A statement that calls another helper on the Cpu (string
/// instructions, division, `cpuid`, `rt_fatal`...) stays as it is, between `GPR_OUT()` and
/// `GPR_IN()`. Calls of game functions and `dispatch` already have them (function.rs).
pub fn gpr_local(code: &str) -> String {
    const LOCAL_FORMS: [&str; 6] = ["push32", "pop32", "mul32", "mul8", "imul32_wide", "imul8_wide"];
    const HANDLED: [&str; 3] = ["dispatch", "rt_continue", "rt_resume_pop"];
    // Helpers called with the Cpu: `name(c,` or `name(c)`.
    let mut on_cpu = Vec::new();
    for (at, _) in code.match_indices("(c") {
        if !matches!(code[at + 2..].chars().next(), Some(',' | ')')) {
            continue;
        }
        let start = code[..at].rfind(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_')).map_or(0, |i| i + 1);
        on_cpu.push(&code[start..at]);
    }
    let is_game_function = |name: &str| name.len() == 10 && name.starts_with("f_");
    if on_cpu.iter().any(|name| {
        !(LOCAL_FORMS.contains(name) || HANDLED.contains(name) || is_game_function(name) || name.starts_with("fpu_") || name.starts_with("mmx_"))
    }) {
        return format!("GPR_OUT(); {code} GPR_IN();");
    }
    let mut out = String::with_capacity(code.len());
    let mut rest = code;
    while let Some(at) = rest.find("c->") {
        let name_len = rest[at + 3..].find(|ch: char| !ch.is_ascii_alphanumeric()).unwrap_or(rest.len() - at - 3);
        let name = &rest[at + 3..at + 3 + name_len];
        let preceded = rest[..at].chars().last().is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_');
        out.push_str(&rest[..at]);
        out.push_str(if !preceded && register_name(name) { "r." } else { "c->" });
        rest = &rest[at + 3..];
    }
    out.push_str(rest);
    // `push32(c, v)` -> `push32_r(&r, v)`: the helper name ends right before "(c".
    let mut renamed = String::with_capacity(out.len());
    let mut done = 0;
    for (at, _) in out.match_indices("(c") {
        let start = out[..at].rfind(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_')).map_or(0, |i| i + 1);
        if LOCAL_FORMS.contains(&&out[start..at]) && matches!(out[at + 2..].chars().next(), Some(',' | ')')) {
            renamed.push_str(&out[done..at]);
            renamed.push_str("_r(&r");
            done = at + 2;
        }
    }
    renamed.push_str(&out[done..]);
    renamed
}

/// A general register's name in the Cpu (eax, ax, al, ah...).
fn register_name(name: &str) -> bool {
    matches!(
        name,
        "eax" | "ecx" | "edx" | "ebx" | "esp" | "ebp" | "esi" | "edi" | "ax" | "cx" | "dx" | "bx" | "sp" | "bp" | "si" | "di" | "al" | "cl" | "dl" | "bl" | "ah" | "ch" | "dh" | "bh"
    )
}

/// C expression for x87 operand `n` as a double: a stack register `ST(i)`, or a memory value
/// converted from its format (float, double, 80-bit, or a signed integer for fild/fiadd...).
fn x87_value(ins: &Instruction, n: u32) -> Rule {
    match ins.op_kind(n) {
        OpKind::Register => match ins.op_register(n) {
            r if (Register::ST0..=Register::ST7).contains(&r) => Ok(format!("ST({})", r as u32 - Register::ST0 as u32)),
            r => Err(format!("x87 operand {r:?}")),
        },
        OpKind::Memory => {
            let a = address(ins)?;
            let integer = matches!(ins.mnemonic(), Mnemonic::Fild | Mnemonic::Fiadd | Mnemonic::Fisub | Mnemonic::Fisubr | Mnemonic::Fimul | Mnemonic::Fidiv | Mnemonic::Fidivr | Mnemonic::Ficom | Mnemonic::Ficomp);
            match (integer, ins.memory_size().size()) {
                (false, 4) => Ok(format!("(double)MF32({a})")),
                (false, 8) => Ok(format!("MF64({a})")),
                (false, 10) => Ok(format!("fpu_load80({a})")),
                (true, 2) => Ok(format!("(double)(int16_t)M16({a})")),
                (true, 4) => Ok(format!("(double)(int32_t)M32({a})")),
                (true, 8) => Ok(format!("(double)(int64_t)M64({a})")),
                (_, s) => Err(format!("x87 memory operand of {s} bytes")),
            }
        }
        k => Err(format!("x87 operand kind {k:?}")),
    }
}

/// x87 instructions (Design section 6): the FPU stack lives in `c->fpu`, `ST(i)` in guest.h.
fn x87(ins: &Instruction) -> Rule {
    use Mnemonic::*;
    let m = ins.mnemonic();
    let form = x87_form(ins).unwrap_or_default();
    let unsupported = || Err(format!("x87 form {form}"));
    let val = |n: u32| x87_value(ins, n);
    let addr = || address(ins);
    // Arithmetic: `dst = dst OP src`, or `dst = src OP dst` for the reversed forms (fsubr,
    // fdivr). With one operand (memory) dst is ST(0); with two, the first operand is dst.
    // The `p` forms pop the stack afterwards.
    let arith = |op: &str, reversed: bool, pop: bool| -> Rule {
        let (dst, src) = if ins.op_count() == 1 { ("ST(0)".to_string(), val(0)?) } else { (val(0)?, val(1)?) };
        let expr = if reversed { format!("{src} {op} {dst}") } else { format!("{dst} {op} {src}") };
        Ok(format!("{dst} = {expr};{}", if pop { " fpu_pop(c);" } else { "" }))
    };
    match m {
        Fadd | Fiadd => arith("+", false, false),
        Faddp => arith("+", false, true),
        Fsub | Fisub => arith("-", false, false),
        Fsubp => arith("-", false, true),
        Fsubr | Fisubr => arith("-", true, false),
        Fsubrp => arith("-", true, true),
        Fmul | Fimul => arith("*", false, false),
        Fmulp => arith("*", false, true),
        Fdiv | Fidiv => arith("/", false, false),
        Fdivp => arith("/", false, true),
        Fdivr | Fidivr => arith("/", true, false),
        Fdivrp => arith("/", true, true),

        Fld | Fild => Ok(format!("fpu_push(c, {});", val(0)?)),
        Fldz => Ok("fpu_push(c, 0.0);".into()),
        Fld1 => Ok("fpu_push(c, 1.0);".into()),
        Fldpi => Ok("fpu_push(c, 3.14159265358979323846);".into()),
        Fldl2e => Ok("fpu_push(c, 1.44269504088896340736);".into()),
        Fst | Fstp => {
            let store = match ins.op_kind(0) {
                OpKind::Register => format!("{} = ST(0);", val(0)?),
                _ => match ins.memory_size().size() {
                    4 => format!("MF32({}) = (float)ST(0);", addr()?),
                    8 => format!("MF64({}) = ST(0);", addr()?),
                    10 => format!("fpu_store80({}, ST(0));", addr()?),
                    _ => return unsupported(),
                },
            };
            Ok(if m == Fstp { format!("{store} fpu_pop(c);") } else { store })
        }
        Fistp => match ins.memory_size().size() {
            4 => Ok(format!("M32({}) = fpu_fist32(c, ST(0)); fpu_pop(c);", addr()?)),
            8 => Ok(format!("M64({}) = fpu_fist64(c, ST(0)); fpu_pop(c);", addr()?)),
            _ => unsupported(),
        },
        Fxch => Ok(format!("{{ double t = ST(0); ST(0) = {d}; {d} = t; }}", d = val(1)?)),

        Fcom | Fcomp => {
            let src = if ins.op_count() == 1 { val(0)? } else { val(1)? };
            Ok(format!("fpu_compare(c, ST(0), {src});{}", if m == Fcomp { " fpu_pop(c);" } else { "" }))
        }
        Fcompp => Ok("fpu_compare(c, ST(0), ST(1)); fpu_pop(c); fpu_pop(c);".into()),
        Ftst => Ok("fpu_compare(c, ST(0), 0.0);".into()),
        Fxam => Ok("fpu_fxam(c);".into()),

        Fchs => Ok("ST(0) = -ST(0);".into()),
        Fabs => Ok("ST(0) = fabs(ST(0));".into()),
        Fsqrt => Ok("ST(0) = sqrt(ST(0));".into()),
        Fsin | Fcos | Fptan | Fpatan | Fyl2x | F2xm1 | Fscale | Frndint | Fprem => {
            Ok(format!("fpu_{}(c);", format!("{m:?}").to_lowercase()))
        }

        Fnstsw if ins.op_kind(0) == OpKind::Register => Ok("c->ax = fpu_status(c);".into()),
        Fnstsw => Ok(format!("M16({}) = fpu_status(c);", addr()?)),
        Fnstcw => Ok(format!("M16({}) = c->fpu.control;", addr()?)),
        Fldcw => Ok(format!("c->fpu.control = M16({});", addr()?)),
        Fnclex => Ok("c->fpu.status &= 0x7f00;".into()),
        Wait => Ok(";".into()), // exceptions are masked: nothing to wait for
        // MMX: 8-byte copies, and the cross-fade routine 0x480f90 (copied code).
        Movq => {
            let mm = |n: u32| format!("c->fpu.mm[{}]", ins.op_register(n) as u32 - Register::MM0 as u32);
            match (ins.op_kind(0), ins.op_kind(1)) {
                (OpKind::Register, OpKind::Memory) => Ok(format!("mmx_enter(c); {} = M64({});", mm(0), addr()?)),
                (OpKind::Memory, OpKind::Register) => Ok(format!("mmx_enter(c); M64({}) = {};", addr()?, mm(1))),
                (OpKind::Register, OpKind::Register) => Ok(format!("mmx_enter(c); {} = {};", mm(0), mm(1))),
                _ => unsupported(),
            }
        }
        Emms => Ok("mmx_emms(c);".into()),
        Movd => {
            let mm = |n: u32| format!("c->fpu.mm[{}]", ins.op_register(n) as u32 - Register::MM0 as u32);
            let is_mm = |n: u32| ins.op_kind(n) == OpKind::Register && (Register::MM0..=Register::MM7).contains(&ins.op_register(n));
            match (is_mm(0), ins.op_kind(0), ins.op_kind(1)) {
                // To an MMX register: zero-extended to 64 bits.
                (true, _, OpKind::Register) => Ok(format!("mmx_enter(c); {} = (uint64_t){};", mm(0), register(ins.op_register(1))?.0)),
                (true, _, OpKind::Memory) => Ok(format!("mmx_enter(c); {} = (uint64_t)M32({});", mm(0), addr()?)),
                // From an MMX register: the low 32 bits.
                (false, OpKind::Register, _) => Ok(format!("mmx_enter(c); {} = (uint32_t){};", register(ins.op_register(0))?.0, mm(1))),
                (false, OpKind::Memory, _) => Ok(format!("mmx_enter(c); M32({}) = (uint32_t){};", addr()?, mm(1))),
                _ => unsupported(),
            }
        }
        Pand | Por | Paddw | Pmullw => {
            let mm = |n: u32| format!("c->fpu.mm[{}]", ins.op_register(n) as u32 - Register::MM0 as u32);
            let source = match ins.op_kind(1) {
                OpKind::Register => mm(1),
                OpKind::Memory => format!("M64({})", addr()?),
                _ => return unsupported(),
            };
            let d = mm(0);
            Ok(match m {
                Pand => format!("mmx_enter(c); {d} &= {source};"),
                Por => format!("mmx_enter(c); {d} |= {source};"),
                Paddw => format!("mmx_enter(c); {d} = mmx_paddw({d}, {source});"),
                _ => format!("mmx_enter(c); {d} = mmx_pmullw({d}, {source});"),
            })
        }
        // Shifts by an immediate count (the forms the game uses).
        Psrlw | Psllw | Psllq if ins.op_kind(1) == OpKind::Immediate8 => {
            let d = format!("c->fpu.mm[{}]", ins.op_register(0) as u32 - Register::MM0 as u32);
            let f = format!("mmx_{m:?}").to_lowercase();
            Ok(format!("mmx_enter(c); {d} = {f}({d}, {}u);", ins.immediate8()))
        }
        Fnstenv => Ok(format!("fpu_fnstenv(c, {});", addr()?)),
        Fldenv => Ok(format!("fpu_fldenv(c, {});", addr()?)),
        Fnsave => Ok(format!("fpu_fnsave(c, {});", addr()?)),
        Frstor => Ok(format!("fpu_frstor(c, {});", addr()?)),
        _ => unsupported(),
    }
}

/// String instructions: a call to the matching helper in guest.h, e.g. `rep_movs32(c);` or
/// `repne_scas8(c, &f);`. Only the forms with 32-bit addresses (esi/edi) and the default source
/// segment are accepted; anything else is refused rather than translated wrongly.
fn string(ins: &Instruction) -> Rule {
    use Mnemonic::*;
    let m = ins.mnemonic();
    // movsd/cmpsd are also SSE2 instructions with the same names; the string forms address
    // memory through es:edi.
    if !(0..ins.op_count()).any(|n| ins.op_kind(n) == OpKind::MemoryESEDI) {
        return Err(format!("{} without es:edi (16-bit addresses or SSE form)", format!("{m:?}").to_lowercase()));
    }
    if !matches!(ins.segment_prefix(), Register::None | Register::DS) {
        return Err(format!("{} with segment {:?}", format!("{m:?}").to_lowercase(), ins.segment_prefix()));
    }
    let (name, bits, compares) = match m {
        Movsb => ("movs", 8, false),
        Movsw => ("movs", 16, false),
        Movsd => ("movs", 32, false),
        Stosb => ("stos", 8, false),
        Stosw => ("stos", 16, false),
        Stosd => ("stos", 32, false),
        Scasb => ("scas", 8, true),
        Scasw => ("scas", 16, true),
        Scasd => ("scas", 32, true),
        Cmpsb => ("cmps", 8, true),
        Cmpsw => ("cmps", 16, true),
        _ => ("cmps", 32, true),
    };
    // F3 is "rep" for movs/stos and "repe" for scas/cmps; F2 is "repne" (only for scas/cmps).
    let prefix = match (ins.has_repe_prefix(), ins.has_repne_prefix(), compares) {
        (false, false, _) => "",
        (true, false, false) => "rep_",
        (true, false, true) => "repe_",
        (false, true, true) => "repne_",
        _ => return Err(format!("{} with an unexpected rep prefix", format!("{m:?}").to_lowercase())),
    };
    let flags = if compares { ", &f" } else { "" };
    Ok(format!("{prefix}{name}{bits}(c{flags});"))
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
        Cpuid => Ok("cpuid(c);".into()),
        // SSE: the game's only SSE instruction, in its "does the OS support Katmai?" test, which
        // runs only if cpuid reports SSE (it doesn't, see guest.h). Zeroing a register that no
        // other instruction in the game reads has no effect.
        Xorps if ins.op_count() == 2 && ins.op_kind(0) == OpKind::Register && ins.op_kind(1) == OpKind::Register && ins.op_register(0) == ins.op_register(1) => {
            Ok(";".into())
        }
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
        Movsb | Movsw | Movsd | Stosb | Stosw | Stosd | Scasb | Scasw | Scasd | Cmpsb | Cmpsw | Cmpsd => string(ins),
        Seta | Setae | Setb | Setbe | Sete | Setg | Setge | Setl | Setle | Setne | Setno | Setnp | Setns | Seto | Setp | Sets => {
            Ok(format!("{} = {};", op(0)?, condition(ins.condition_code())?))
        }
        _ if x87_form(ins).is_some() => x87(ins),
        _ => Err(format!("instruction {}", format!("{m:?}").to_lowercase())),
    }
}
