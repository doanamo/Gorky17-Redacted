//! The bridge's calling-convention code, on a host buffer standing in for guest memory and a
//! `dispatch` standing in for the generated code: what a typed hook reads, what it pops and sets
//! on `Done`, what it puts back on `RunOriginal`, and what the call
//! wrappers pass and restore.

use bridge_macros::game_function;
use crate::function::{self, Hook};
use crate::machine::{self, CALLBACK_RETURN, Cpu, Waiting, rd32, wr32};
use crate::{Flow, Var};

/// Where the fake game functions live, and the hooked one.
const SUM3: u32 = 0x1000;
const DIFF: u32 = 0x1004;
const THIS_PLUS: u32 = 0x1008;
const FAST3: u32 = 0x100c;
const HOOKED: u32 = 0x1010;
const CONTINUE_ABOVE: u32 = 0x1014;
/// The stack top of the fake thread, and a return address of a fake caller.
const STACK: u32 = 0x8000;
const CALLER: u32 = 0xdead;

/// cdecl: the three arguments' sum.
#[game_function(0x1000, cdecl, sure, hook = replace)]
pub fn sum3(a: u32, b: u32, c: u32) -> u32;

/// stdcall: a - b.
#[game_function(0x1004, stdcall, sure, hook = replace)]
pub fn diff(a: u32, b: u32) -> u32;

/// thiscall: this + a.
#[game_function(0x1008, thiscall, sure, hook = replace)]
pub fn this_plus(this: u32, a: u32) -> u32;

/// fastcall: a * b + c, and it clobbers ecx and edx.
#[game_function(0x100c, fastcall, sure, hook = replace)]
pub fn fast3(a: u32, b: u32, c: u32) -> u32;

/// thiscall, hooked: this + a + 1000 when its own code runs.
#[game_function(0x1010, thiscall, sure, hook = replace)]
pub fn hooked(this: u32, a: u32) -> u32;

/// cdecl: as if a game exception continued in its caller's frame; returns how many of the
/// runtime's waits that jumps over.
#[game_function(0x1014, cdecl, sure)]
pub fn continue_above() -> u32;

unsafe extern "C-unwind" {
    fn rt_replaced(c: *mut Cpu, function: u32) -> i32;
}

/// The fake generated code: checks the return address, does the function's work and returns as
/// its convention does.
#[unsafe(no_mangle)]
extern "C-unwind" fn dispatch(c: *mut Cpu, address: u32) {
    let c = unsafe { &mut *c };
    assert_eq!(rd32(c.esp), CALLBACK_RETURN);
    let sp = c.esp;
    let stack = |n: u32| rd32(sp + 4 + 4 * n);
    let (result, popped) = match address {
        SUM3 => (stack(0) + stack(1) + stack(2), 0),
        DIFF => (stack(0) - stack(1), 2),
        THIS_PLUS => (c.ecx + stack(0), 1),
        FAST3 => {
            let r = c.ecx * c.edx + stack(0);
            c.ecx = 0x5555;
            c.edx = 0x6666;
            (r, 1)
        }
        HOOKED => {
            if unsafe { rt_replaced(c, HOOKED) } != 0 {
                return; // the hook returned for it
            }
            (c.ecx + stack(0) + 1000, 1)
        }
        CONTINUE_ABOVE => {
            let left = machine::continuing(sp + 4);
            assert_eq!(left, [(sp, Waiting::Call { address: CONTINUE_ABOVE, name: Some("continue_above") })]);
            (left.len() as u32, 0)
        }
        _ => panic!("no fake function at {address:#x}"),
    };
    c.eax = result;
    c.esp += 4 + 4 * popped;
}

#[unsafe(no_mangle)]
extern "C-unwind" fn rt_cpu_layout(_: *mut u32) {}

/// A thread with fresh registers on a fresh guest memory.
fn setup() -> Box<Cpu> {
    let memory: &'static mut [u8] = Box::leak(vec![0u8; 0x1_0000].into_boxed_slice());
    unsafe { machine::mem = memory.as_mut_ptr() };
    let mut c: Box<Cpu> = Box::new(unsafe { std::mem::zeroed() });
    c.esp = STACK;
    machine::enter(&mut *c);
    c
}

/// Puts a call's frame on the stack as a caller would: stack arguments, then the return address.
fn enter_frame(c: &mut Cpu, stack_args: &[u32]) -> u32 {
    for &a in stack_args.iter().rev() {
        c.esp -= 4;
        wr32(c.esp, a);
    }
    c.esp -= 4;
    wr32(c.esp, CALLER);
    c.esp
}

#[test]
fn calling_conventions() {
    let mut c = setup();
    let c: *mut Cpu = &mut *c;
    let esp = |c: *mut Cpu| unsafe { (*c).esp };

    // Calls: arguments where each convention wants them, the result, the stack put back.
    assert_eq!(sum3(1, 2, 3), 6);
    assert_eq!(diff(10, 3), 7);
    assert_eq!(this_plus(100, 5), 105);
    assert_eq!(fast3(6, 7, 8), 50);
    assert_eq!(esp(c), STACK);
    // `original` of a function with no hook installed is a plain call.
    assert_eq!((sum3::original(1, 2, 3), diff::original(10, 3), this_plus::original(100, 5), fast3::original(6, 7, 8)), (6, 7, 105, 50));

    // A typed hook's Done: the arguments as read, eax, and what is popped.
    let cases: [(Hook, &[u32], (u32, u32), u32, u32); 4] = [
        (sum3::replace(|a, b, c| Flow::Done(a * 100 + b * 10 + c)), &[1, 2, 3], (0, 0), 123, 0),
        (diff::replace(|a, b| Flow::Done(a * 10 + b)), &[4, 5], (0, 0), 45, 2),
        (this_plus::replace(|this, a| Flow::Done(this * 10 + a)), &[9], (7, 0), 79, 1),
        (fast3::replace(|a, b, c| Flow::Done(a * 100 + b * 10 + c)), &[3], (1, 2), 123, 1),
    ];
    for (hook, stack_args, (ecx, edx), result, popped) in cases {
        unsafe {
            (*c).esp = STACK;
            (*c).ecx = ecx;
            (*c).edx = edx;
        }
        let entry = enter_frame(unsafe { &mut *c }, stack_args);
        assert!(hook.run(c));
        assert_eq!(unsafe { (*c).eax }, result);
        assert_eq!(esp(c), entry + 4 + 4 * popped, "popped for {result}");
    }

    // RunOriginal after game calls that clobber ecx/edx: both put back, nothing popped.
    let hook = fast3::replace(|a, b, c| {
        assert_eq!(fast3(2, 3, 4), 10);
        assert_eq!((a, b, c), (1, 2, 3));
        Flow::RunOriginal
    });
    unsafe {
        (*c).esp = STACK;
        (*c).ecx = 1;
        (*c).edx = 2;
    }
    let entry = enter_frame(unsafe { &mut *c }, &[3]);
    assert!(!hook.run(c));
    assert_eq!(unsafe { ((*c).ecx, (*c).edx, (*c).esp) }, (1, 2, entry));


    // Through rt_replaced: the hook does the work; `original` runs the function's own code
    // once, and the hook again on the next call.
    unsafe { (*c).esp = STACK };
    function::install_unchecked(vec![hooked::replace(|this, a| Flow::Done(this * a))]);
    assert_eq!(hooked(3, 4), 12);
    assert_eq!(hooked::original(3, 4), 1007);
    assert_eq!(hooked(3, 4), 12);
    assert_eq!(esp(c), STACK);

    // A continuation above a call drops its wait; the call's own end then finds nothing to drop.
    machine::log_continuations(true);
    assert_eq!(continue_above(), 1);
    assert!(machine::continuing(u32::MAX).is_empty());

    // Var: typed reads and writes in place.
    let v: Var<i32> = Var::at(0x2000);
    v.set(-5);
    assert_eq!(v.get(), -5);
    assert_eq!(v.update(|x| x * 2), -10);
    let flag: Var<bool> = Var::at(0x2004);
    wr32(0x2004, 0x100);
    assert!(!flag.get(), "a bool is one byte");
}

/// A continuation drops the waits entered below the catching frame, outermost first, and keeps
/// the ones above it, which end as usual.
#[test]
fn continuations_drop_the_waits_they_jump_over() {
    machine::log_continuations(true);
    let hook = Waiting::Hook { function: HOOKED, outer_caller: CALLER };
    let call = Waiting::Call { address: SUM3, name: Some("sum3") };
    let left = machine::waiting(0x8000, hook, || machine::waiting(0x7f00, call, || machine::waiting(0x7e00, call, || machine::continuing(0x7f80))));
    assert_eq!(left, [(0x7f00, call), (0x7e00, call)]);
    let kept = machine::waiting(0x8000, hook, || machine::continuing(0x7000));
    assert!(kept.is_empty());
    assert!(machine::continuing(u32::MAX).is_empty());
}
