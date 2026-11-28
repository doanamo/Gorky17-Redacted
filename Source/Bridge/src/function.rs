//! Game functions: calling them, and hooking them (Source/Native/hooks.txt).
//!
//! A hook is a Rust function the recompiled C calls when a game function starts. `replace` hooks
//! return a `Flow`: `RunOriginal` lets the game's own code run, `Done(result)` returns from the
//! game function with that result (the bridge sets eax and pops the stack as the function's
//! calling convention requires). `entry` hooks only see the function start.
//!
//! **Hooks may be jumped over** (Tools/Recompiler/Design.md, section 15): when a hook calls game
//! code and the game throws an exception through it, the C `longjmp`s over the hook. A hook that
//! calls game functions must hold no `Drop` values (`Vec`, `String`, `Box`) and no lock guards
//! across those calls. The bridge's own frames hold nothing.

use crate::machine::{self, Cpu, rd32};
use crate::value::Register;
use std::cell::Cell;
use std::fmt;
use std::sync::OnceLock;

/// What a replace hook did.
#[must_use]
pub enum Flow<T = ()> {
    /// The game's own code runs, as if there were no hook.
    RunOriginal,
    /// The game function returns this, without running its own code.
    Done(T),
    /// A raw handler (`raw::legacy`) takes over, on the registers as they were at the entry.
    /// Goes away with `raw`.
    #[doc(hidden)]
    Raw(fn(&mut Cpu) -> bool),
}

/// How a game function takes its arguments (MSVC x86).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Convention {
    /// All on the stack; the caller removes them.
    Cdecl,
    /// All on the stack; the function removes them.
    Stdcall,
    /// `this` in ecx, the rest on the stack; the function removes them.
    Thiscall,
    /// The first two in ecx and edx, the rest on the stack; the function removes them.
    Fastcall,
}

impl Convention {
    fn in_registers(self, args: usize) -> usize {
        match self {
            Convention::Cdecl | Convention::Stdcall => 0,
            Convention::Thiscall => args.min(1),
            Convention::Fastcall => args.min(2),
        }
    }
}

/// The most arguments a typed hook reads (bridge_macros refuses declarations with more).
const MAX_ARGS: usize = 16;

/// A game function: its entry address and its name in the bridge.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Function {
    address: u32,
    name: &'static str,
    sure: bool,
}

impl Function {
    pub(crate) const fn new(address: u32, name: &'static str, sure: bool) -> Self {
        Function { address, name, sure }
    }
    pub fn name(self) -> &'static str {
        self.name
    }
    /// False when the name is a guess (the analysis hasn't confirmed what it does).
    pub fn is_sure(self) -> bool {
        self.sure
    }
    pub(crate) fn address(self) -> u32 {
        self.address
    }
}

/// `name (f_00xxxxxx)`, as the documents write a game function.
impl fmt::Display for Function {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} (f_{:08x})", self.name, self.address)
    }
}
/// `{:#x}`: its entry address, for logs.
impl fmt::LowerHex for Function {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::LowerHex::fmt(&self.address, f)
    }
}
impl fmt::Debug for Function {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Calls a game function on the current game thread: `args` as 32-bit values in order.
pub(crate) fn call(function: Function, convention: Convention, args: &[u32]) -> u32 {
    let registers = convention.in_registers(args.len());
    let ecx = (registers >= 1).then(|| args[0]);
    let edx = (registers >= 2).then(|| args[1]);
    machine::call(function.address, ecx, edx, &args[registers..])
}

thread_local! {
    /// A function whose next call runs the original even though it is hooked (`original`).
    static BYPASS: Cell<u32> = const { Cell::new(0) };
    /// The return address of the typed hook running on this thread (0: none).
    static CALLER: Cell<u32> = const { Cell::new(0) };
}

/// Where a game function was called from: its return address, for logs and traces.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Caller(pub(crate) u32);

impl fmt::LowerHex for Caller {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::LowerHex::fmt(&self.0, f)
    }
}
impl fmt::Debug for Caller {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:#x}", self.0)
    }
}

/// Inside a typed hook: where the hooked function was called from.
pub fn caller() -> Caller {
    Caller(CALLER.with(Cell::get))
}

/// Calls a hooked game function's own code, skipping its replace hook for this one call.
pub(crate) fn call_original(function: Function, convention: Convention, args: &[u32]) -> u32 {
    BYPASS.with(|b| b.set(function.address));
    call(function, convention, args)
}

/// `call` for a function whose result is a float: it comes in st0, which this pops.
pub(crate) fn call_float(function: Function, convention: Convention, args: &[u32]) -> f64 {
    call(function, convention, args);
    machine::pop_st0()
}

/// `call_original` for a function whose result is a float.
pub(crate) fn call_float_original(function: Function, convention: Convention, args: &[u32]) -> f64 {
    call_original(function, convention, args);
    machine::pop_st0()
}

/// A hook, made by a function's `replace` (or `raw::replace`) or by `Hook::entry`, and put in
/// place with `install`.
pub struct Hook {
    function: Function,
    kind: Kind,
}

type Replace = Box<dyn Fn(*mut Cpu) -> bool + Send + Sync>;

enum Kind {
    Replace(Replace),
    Entry(fn()),
}

impl Hook {
    /// A hook told when `function` starts (an `entry` line in hooks.txt). The bridge logs the
    /// start; `handler` runs after.
    pub fn entry(function: Function, handler: fn()) -> Hook {
        Hook { function, kind: Kind::Entry(handler) }
    }

    pub(crate) fn replace_raw(function: Function, handler: Replace) -> Hook {
        Hook { function, kind: Kind::Replace(handler) }
    }

    /// Runs a replace hook as `rt_replaced` would (`raw::run`, the bridge's tests).
    pub(crate) fn run(&self, c: *mut Cpu) -> bool {
        match &self.kind {
            Kind::Replace(handler) => handler(c),
            Kind::Entry(_) => false,
        }
    }

    /// A replace hook with typed arguments: `run` gets the arguments read per `convention`
    /// (`args` of them) and answers with a `Flow` of the function's result.
    pub(crate) fn typed<R: Register>(
        function: Function,
        convention: Convention,
        args: usize,
        run: impl Fn(&[u32]) -> Flow<R> + Send + Sync + 'static,
    ) -> Hook {
        let handler = move |c: *mut Cpu| -> bool {
            let registers = convention.in_registers(args);
            // At the function's entry: the return address at esp, the stack arguments above it.
            let (ecx, edx, esp) = unsafe { ((*c).ecx, (*c).edx, (*c).esp) };
            let mut values = [0u32; MAX_ARGS];
            for (i, value) in values.iter_mut().enumerate().take(args) {
                *value = match i {
                    0 if registers >= 1 => ecx,
                    1 if registers >= 2 => edx,
                    _ => rd32(esp + 4 + 4 * (i - registers) as u32),
                };
            }
            let outer = CALLER.with(|caller| caller.replace(rd32(esp)));
            let flow = run(&values[..args]);
            CALLER.with(|caller| caller.set(outer));
            match flow {
                Flow::Raw(raw) => unsafe {
                    (*c).ecx = ecx;
                    (*c).edx = edx;
                    raw(&mut *c)
                },
                Flow::RunOriginal => {
                    // Game calls inside the hook may have changed the argument registers.
                    unsafe {
                        (*c).ecx = ecx;
                        (*c).edx = edx;
                    }
                    false
                }
                Flow::Done(result) => {
                    result.set_result(c, crate::value::TOKEN);
                    unsafe {
                        let popped = if convention == Convention::Cdecl { 0 } else { args - registers };
                        (*c).esp = esp + 4 + 4 * popped as u32;
                    }
                    true
                }
            }
        };
        Hook::replace_raw(function, Box::new(handler))
    }
}

/// The hooks in place, sorted by address.
static HOOKS: OnceLock<Vec<Hook>> = OnceLock::new();

/// One function line of hooks.txt: address, kind, the name logged.
struct Line {
    address: u32,
    replace: bool,
    name: &'static str,
}

fn hook_lines() -> Vec<Line> {
    include_str!("../../Native/hooks.txt")
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .filter_map(|l| {
            let mut parts = l.split_whitespace();
            let address = u32::from_str_radix(parts.next()?.trim_start_matches("0x"), 16).ok()?;
            let kind = parts.next()?;
            let name = parts.next().unwrap_or("?");
            match kind {
                "entry" | "replace" => Some(Line { address, replace: kind == "replace", name }),
                _ => None, // width patches: instructions, not functions
            }
        })
        .collect()
}

/// Puts the hooks in place, once at startup. Stops the program when they don't match
/// Source/Native/hooks.txt (what the recompiler built the calls for): each function line there
/// needs exactly one hook of its kind, and each hook a line.
pub fn install(mut hooks: Vec<Hook>) {
    let lines = hook_lines();
    hooks.sort_by_key(|h| h.function.address);
    let mut problems = Vec::new();
    for pair in hooks.windows(2) {
        if pair[0].function.address == pair[1].function.address {
            problems.push(format!("{} is hooked twice", pair[0].function));
        }
    }
    for hook in &hooks {
        let replace = matches!(hook.kind, Kind::Replace(_));
        match lines.iter().find(|l| l.address == hook.function.address) {
            None => problems.push(format!("{} has a hook but no line in hooks.txt", hook.function)),
            Some(l) if l.replace != replace => problems.push(format!("{} is hooked as the wrong kind", hook.function)),
            Some(_) => {}
        }
    }
    for line in &lines {
        if !hooks.iter().any(|h| h.function.address == line.address) {
            problems.push(format!("hooks.txt's {} ({:#010x}) has no hook", line.name, line.address));
        }
    }
    if !problems.is_empty() {
        for p in &problems {
            eprintln!("gorky17: fatal: hooks: {p}");
        }
        std::process::exit(3);
    }
    if HOOKS.set(hooks).is_err() {
        eprintln!("gorky17: fatal: hooks installed twice");
        std::process::exit(3);
    }
}

/// Puts hooks in place without the hooks.txt check (the bridge's tests).
#[cfg(test)]
pub(crate) fn install_unchecked(mut hooks: Vec<Hook>) {
    hooks.sort_by_key(|h| h.function.address);
    let _ = HOOKS.set(hooks);
}

fn find(function: u32) -> Option<&'static Hook> {
    let hooks = HOOKS.get()?;
    hooks.binary_search_by_key(&function, |h| h.function.address).ok().map(|i| &hooks[i])
}

/// A function in Source/Native/hooks.txt (`entry`) has started.
#[unsafe(no_mangle)]
pub extern "C-unwind" fn rt_entered(c: *mut Cpu, function: u32) {
    machine::enter(c);
    let name = hook_lines().into_iter().find(|l| l.address == function).map_or("?", |l| l.name);
    eprintln!("gorky17: entered {name} ({function:#010x})");
    if let Some(Hook { kind: Kind::Entry(handler), .. }) = find(function) {
        handler();
    }
}

/// A function in Source/Native/hooks.txt (`replace`) has been called: 1 if our code did its
/// work instead, 0 to run the original.
#[unsafe(no_mangle)]
pub extern "C-unwind" fn rt_replaced(c: *mut Cpu, function: u32) -> i32 {
    machine::enter(c);
    if BYPASS.with(|b| b.replace(0)) == function {
        return 0;
    }
    match find(function) {
        Some(Hook { kind: Kind::Replace(handler), .. }) => handler(c) as i32,
        _ => 0,
    }
}
