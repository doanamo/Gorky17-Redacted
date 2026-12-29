//! Values in guest memory and in registers, typed.
//!
//! `Var<T>` is a place in guest memory that holds a `T`: a global, a field of a game object, an
//! element of an array, or what a game pointer points at. The runtime reads and writes it with
//! `get` and `set` but never sees its address: places come only from the bridge's declarations,
//! and handles (game objects, `Var`s) have no address arithmetic. That is what keeps raw addresses
//! and struct offsets out of the runtime.

use crate::machine::{rd8, rd16, rd32, wr8, wr16, wr32};
use std::fmt;
use std::marker::PhantomData;
use std::num::NonZeroU32;

/// Proof that the caller is the bridge. The traits' methods that read or write guest memory, or
/// turn a handle into an address and back, take one; only the bridge can make it, so the runtime
/// can name these traits in bounds but never call those methods.
#[derive(Clone, Copy)]
pub struct Token(());

/// The bridge's token.
pub(crate) const TOKEN: Token = Token(());

/// A type that lives in guest memory: how many bytes it takes and how it is read and written.
pub trait GuestValue: Copy {
    /// Its size in guest memory, in bytes (array elements are this far apart).
    const SIZE: u32;
    #[doc(hidden)]
    fn load(address: u32, _: Token) -> Self;
    #[doc(hidden)]
    fn store(address: u32, value: Self, _: Token);
}

/// A type that fits a 32-bit register or stack slot: a game function's argument or result.
pub trait Register: Copy {
    /// True for `()`: a function returning nothing leaves eax as it is.
    #[doc(hidden)]
    const VOID: bool = false;
    #[doc(hidden)]
    fn from_reg(value: u32, _: Token) -> Self;
    #[doc(hidden)]
    fn to_reg(self, _: Token) -> u32;
    /// Returns `self` from a hooked function: eax (nothing for `()`).
    #[doc(hidden)]
    #[inline]
    fn set_result(self, c: *mut crate::machine::Cpu, token: Token) {
        if !Self::VOID {
            // SAFETY: the registers of the game thread running the hook.
            unsafe { (*c).eax = self.to_reg(token) };
        }
    }
}

macro_rules! integer {
    ($($t:ty: $size:literal, $read:ident, $write:ident;)*) => {$(
        impl GuestValue for $t {
            const SIZE: u32 = $size;
            #[inline]
            fn load(address: u32, _: Token) -> Self {
                $read(address) as $t
            }
            #[inline]
            fn store(address: u32, value: Self, _: Token) {
                $write(address, value as _)
            }
        }
        impl Register for $t {
            #[inline]
            fn from_reg(value: u32, _: Token) -> Self {
                value as $t
            }
            #[inline]
            fn to_reg(self, _: Token) -> u32 {
                self as u32
            }
        }
    )*};
}
integer! {
    u8: 1, rd8, wr8;
    i8: 1, rd8, wr8;
    u16: 2, rd16, wr16;
    i16: 2, rd16, wr16;
    u32: 4, rd32, wr32;
    i32: 4, rd32, wr32;
}

impl GuestValue for u64 {
    const SIZE: u32 = 8;
    #[inline]
    fn load(address: u32, _: Token) -> Self {
        rd32(address) as u64 | (rd32(address.wrapping_add(4)) as u64) << 32
    }
    #[inline]
    fn store(address: u32, value: Self, _: Token) {
        wr32(address, value as u32);
        wr32(address.wrapping_add(4), (value >> 32) as u32);
    }
}

/// A float argument (pushed as its 32 bits). Not a result: those come in st0, which the
/// declarations refuse.
impl Register for f32 {
    #[inline]
    fn from_reg(value: u32, _: Token) -> Self {
        f32::from_bits(value)
    }
    #[inline]
    fn to_reg(self, _: Token) -> u32 {
        self.to_bits()
    }
}

impl GuestValue for f32 {
    const SIZE: u32 = 4;
    #[inline]
    fn load(address: u32, _: Token) -> Self {
        f32::from_bits(rd32(address))
    }
    #[inline]
    fn store(address: u32, value: Self, _: Token) {
        wr32(address, value.to_bits())
    }
}

/// A double in memory (8 bytes).
impl GuestValue for f64 {
    const SIZE: u32 = 8;
    #[inline]
    fn load(address: u32, _: Token) -> Self {
        f64::from_bits(rd32(address) as u64 | (rd32(address + 4) as u64) << 32)
    }
    #[inline]
    fn store(address: u32, value: Self, _: Token) {
        let bits = value.to_bits();
        wr32(address, bits as u32);
        wr32(address + 4, (bits >> 32) as u32);
    }
}

/// A one-byte flag in memory; as a result, the low byte of eax (what the game's `test al, al`
/// looks at).
impl GuestValue for bool {
    const SIZE: u32 = 1;
    #[inline]
    fn load(address: u32, _: Token) -> Self {
        rd8(address) != 0
    }
    #[inline]
    fn store(address: u32, value: Self, _: Token) {
        wr8(address, value as u8)
    }
}
impl Register for bool {
    #[inline]
    fn from_reg(value: u32, _: Token) -> Self {
        value & 0xff != 0
    }
    #[inline]
    fn to_reg(self, _: Token) -> u32 {
        self as u32
    }
}

/// A float result: it comes in st0, the x87's top, as the emulator holds it (a double), so a value
/// passed on (a hook's `original`, then `Done`) stays exact. Only a result, never an argument.
impl Register for f64 {
    #[inline]
    fn from_reg(_: u32, _: Token) -> Self {
        unreachable!("an f64 is only a result (st0)")
    }
    #[inline]
    fn to_reg(self, _: Token) -> u32 {
        unreachable!("an f64 is only a result (st0)")
    }
    #[inline]
    fn set_result(self, _: *mut crate::machine::Cpu, _: Token) {
        crate::machine::push_st0(self);
    }
}

impl Register for () {
    const VOID: bool = true;
    fn from_reg(_: u32, _: Token) -> Self {}
    #[inline]
    fn to_reg(self, _: Token) -> u32 {
        0
    }
}

pub(crate) mod sealed {
    use super::Token;
    use std::num::NonZeroU32;
    /// A handle: a non-null guest pointer with a type. Only the bridge makes and opens them.
    pub trait Address: Copy {
        const NAME: &'static str;
        fn from_address(address: NonZeroU32, _: Token) -> Self;
        fn address(self, _: Token) -> NonZeroU32;
    }
}

/// A game object or place the runtime can hold, pass and compare, but not take apart.
pub trait Handle: sealed::Address {}

/// Stops the program: a pointer the game never leaves null was null (the original would crash).
#[cold]
pub(crate) fn null(what: &str) -> ! {
    eprintln!("gorky17: fatal: a null {what} where the game never has one");
    std::process::exit(2);
}

/// A fixed object's address, for a handle constant (the bridge's declarations only).
#[inline]
pub(crate) const fn fixed(address: u32) -> NonZeroU32 {
    match NonZeroU32::new(address) {
        Some(address) => address,
        None => panic!("a fixed object at address 0"),
    }
}

/// A place in guest memory holding a `T`.
pub struct Var<T> {
    address: NonZeroU32,
    kind: PhantomData<fn() -> T>,
}

impl<T> Var<T> {
    /// The place at a guest address (the bridge's declarations only).
    #[inline]
    pub(crate) const fn at(address: u32) -> Self {
        match NonZeroU32::new(address) {
            Some(address) => Var { address, kind: PhantomData },
            None => panic!("a Var at address 0"),
        }
    }
}

impl<T: GuestValue> Var<T> {
    #[inline]
    pub fn get(self) -> T {
        T::load(self.address.get(), TOKEN)
    }
    #[inline]
    pub fn set(self, value: T) {
        T::store(self.address.get(), value, TOKEN)
    }
    /// Sets the value to what `f` makes of it; returns the new value.
    pub fn update(self, f: impl FnOnce(T) -> T) -> T {
        let value = f(self.get());
        self.set(value);
        value
    }
}

impl<T> Clone for Var<T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Var<T> {}
impl<T> Var<T> {
    /// Where it is, as an identity to key tables by and to print.
    #[inline]
    pub fn place(self) -> Place {
        Place(self.address.get())
    }
}

/// Where a value is in guest memory: an identity to key tables by and to print (the runtime
/// cannot turn it back into a value to read).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Place(u32);

impl Place {
    /// A place the game keeps from tick to tick: the heap or a VirtualAlloc region, not the
    /// stack (the megabyte above the game thread's stack pointer) and not the exe's globals.
    pub fn is_lasting(self) -> bool {
        let c = crate::machine::current();
        // SAFETY: the bridge's registers of this game thread, read once.
        let esp = unsafe { (*c).esp };
        (0x1000_0000..0x7ff0_0000).contains(&self.0) && !(esp..esp.saturating_add(0x10_0000)).contains(&self.0)
    }
}

/// Where a game object is (see `Place`).
#[inline]
pub fn place<H: Handle>(object: H) -> Place {
    Place(object.address(TOKEN).get())
}

impl fmt::LowerHex for Place {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::LowerHex::fmt(&self.0, f)
    }
}

impl<T> PartialEq for Var<T> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.address == other.address
    }
}
impl<T> Eq for Var<T> {}
impl<T> fmt::Debug for Var<T> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Var({:#x})", self.address)
    }
}

impl<T> sealed::Address for Var<T> {
    const NAME: &'static str = "pointer";
    #[inline]
    fn from_address(address: NonZeroU32, _: Token) -> Self {
        Var { address, kind: PhantomData }
    }
    #[inline]
    fn address(self, _: Token) -> NonZeroU32 {
        self.address
    }
}
impl<T> Handle for Var<T> {}

/// The guest-value and register impls of a handle type and of its `Option` (null = `None`).
macro_rules! handle_values {
    ([$($generics:tt)*] $t:ty) => {
        impl<$($generics)*> $crate::GuestValue for $t {
            const SIZE: u32 = 4;
            #[inline]
            fn load(address: u32, _: $crate::Token) -> Self {
                <Option<$t> as $crate::GuestValue>::load(address, $crate::value::TOKEN)
                    .unwrap_or_else(|| $crate::value::null(<$t as $crate::value::sealed::Address>::NAME))
            }
            #[inline]
            fn store(address: u32, value: Self, _: $crate::Token) {
                $crate::machine::wr32(address, <$t as $crate::value::sealed::Address>::address(value, $crate::value::TOKEN).get())
            }
        }
        impl<$($generics)*> $crate::GuestValue for Option<$t> {
            const SIZE: u32 = 4;
            #[inline]
            fn load(address: u32, _: $crate::Token) -> Self {
                ::std::num::NonZeroU32::new($crate::machine::rd32(address))
                    .map(|a| <$t as $crate::value::sealed::Address>::from_address(a, $crate::value::TOKEN))
            }
            #[inline]
            fn store(address: u32, value: Self, _: $crate::Token) {
                $crate::machine::wr32(address, value.map_or(0, |v| <$t as $crate::value::sealed::Address>::address(v, $crate::value::TOKEN).get()))
            }
        }
        impl<$($generics)*> $crate::Register for $t {
            #[inline]
            fn from_reg(value: u32, _: $crate::Token) -> Self {
                ::std::num::NonZeroU32::new(value)
                    .map(|a| <$t as $crate::value::sealed::Address>::from_address(a, $crate::value::TOKEN))
                    .unwrap_or_else(|| $crate::value::null(<$t as $crate::value::sealed::Address>::NAME))
            }
            #[inline]
            fn to_reg(self, _: $crate::Token) -> u32 {
                <$t as $crate::value::sealed::Address>::address(self, $crate::value::TOKEN).get()
            }
        }
        impl<$($generics)*> $crate::Register for Option<$t> {
            #[inline]
            fn from_reg(value: u32, _: $crate::Token) -> Self {
                ::std::num::NonZeroU32::new(value).map(|a| <$t as $crate::value::sealed::Address>::from_address(a, $crate::value::TOKEN))
            }
            #[inline]
            fn to_reg(self, _: $crate::Token) -> u32 {
                self.map_or(0, |v| <$t as $crate::value::sealed::Address>::address(v, $crate::value::TOKEN).get())
            }
        }
    };
}
pub(crate) use handle_values;

handle_values!([T] Var<T>);

/// Anything below this is not a guest pointer (the first 64 KB are never mapped).
pub(crate) const MIN_POINTER: u32 = 0x1_0000;
/// Nor anything from here on: the game is not large-address-aware, so its memory ends below 2 GB
/// as on Windows (above are only the Windows functions' placeholder addresses), and a word
/// such as -1 read as a pointer would reach past the end of guest memory.
pub(crate) const END_POINTER: u32 = 0x8000_0000;

impl<H: Handle> Var<Option<H>> {
    /// The pointer here, when it is a real pointer: None for anything below 64 KB (never
    /// mapped) or from 2 GB on (`END_POINTER`). For fields that hold junk in objects of another
    /// kind, or before they are set.
    pub fn get_checked(self) -> Option<H> {
        let value = crate::machine::rd32(self.address.get());
        if !(MIN_POINTER..END_POINTER).contains(&value) { None } else { NonZeroU32::new(value).map(|a| H::from_address(a, TOKEN)) }
    }
}

/// A zero-terminated string in guest memory (the game's text is Windows-1252).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GameStr(pub(crate) NonZeroU32);

impl GameStr {
    /// Its bytes, without the terminating zero.
    pub fn to_bytes(self) -> Vec<u8> {
        crate::machine::read_cstr(self.0.get())
    }
    /// True when its text is `text`, ignoring ASCII case (as the game compares names).
    pub fn eq_ignore_ascii_case(self, text: &[u8]) -> bool {
        let at = |i: usize| crate::machine::rd8(self.0.get().wrapping_add(i as u32));
        text.iter().enumerate().all(|(i, b)| at(i).eq_ignore_ascii_case(b)) && at(text.len()) == 0
    }
    /// Its text, for logs (bytes above 0x7f shown as their Windows-1252 Latin-1 subset).
    pub fn to_string_lossy(self) -> String {
        self.to_bytes().into_iter().map(char::from).collect()
    }
    /// `text` as a string in the game's heap (operator_new), never freed: for what the game
    /// keeps a pointer to (a console command's name). None if the heap has no room.
    pub fn lasting(text: &[u8]) -> Option<GameStr> {
        let at = crate::crt::allocate(text.len() as u32 + 1)?;
        crate::machine::write_bytes(at.get(), text);
        Some(GameStr(at))
    }
}
/// Runs `f` with `text` as a zero-terminated string in guest memory, for game functions that
/// take one. It lives on the game thread's stack, below what is in use, until `f` returns.
pub fn with_game_str<R>(text: &[u8], f: impl FnOnce(GameStr) -> R) -> R {
    let mut bytes = text.to_vec();
    bytes.push(0);
    with_stack_bytes(&bytes, |at| f(GameStr(at)))
}

/// Runs `f` with `bytes` copied to the game thread's stack, below what is in use, until `f`
/// returns (`f` gets their address; game calls inside it push below them).
pub(crate) fn with_stack_bytes<R>(bytes: &[u8], f: impl FnOnce(NonZeroU32) -> R) -> R {
    let c = crate::machine::current();
    // SAFETY: the bridge's registers of this game thread; no reference is held across `f`.
    let saved = unsafe { (*c).esp };
    let at = (saved - bytes.len() as u32) & !3;
    crate::machine::write_bytes(at, bytes);
    unsafe { (*c).esp = at - 16 };
    let result = f(NonZeroU32::new(at).unwrap_or_else(|| null("stack")));
    unsafe { (*c).esp = saved };
    result
}

/// A text buffer of the game's: a fixed place holding a zero-terminated string of at most
/// `capacity - 1` bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TextBuffer {
    text: GameStr,
    capacity: u32,
}

impl TextBuffer {
    /// The buffer at a guest address (the bridge's declarations only).
    #[inline]
    pub(crate) const fn at(address: u32, capacity: u32) -> Self {
        TextBuffer { text: GameStr(fixed(address)), capacity }
    }
    /// The buffer a string of the game's starts, `capacity` bytes long (the bridge's
    /// declarations only).
    pub(crate) fn of(text: GameStr, capacity: u32) -> Self {
        TextBuffer { text, capacity }
    }
    /// The length of its text, in bytes.
    pub fn len(self) -> usize {
        let start = self.text.0.get();
        (0..self.capacity - 1).take_while(|&i| crate::machine::rd8(start + i) != 0).count()
    }
    /// Adds `text` at the end of its text, zero-terminated; false (and nothing written) when
    /// it would not fit.
    pub fn append(self, text: &[u8]) -> bool {
        let len = self.len();
        if len + text.len() >= self.capacity as usize {
            return false;
        }
        let end = self.text.0.get() + len as u32;
        crate::machine::write_bytes(end, text);
        crate::machine::wr8(end + text.len() as u32, 0);
        true
    }
    /// Makes its text empty.
    pub fn clear(self) {
        crate::machine::wr8(self.text.0.get(), 0);
    }
    /// Its text as a string the game's functions take.
    pub fn text(self) -> GameStr {
        self.text
    }
    /// True when it holds no text.
    pub fn is_empty(self) -> bool {
        crate::machine::rd8(self.text.0.get()) == 0
    }
    /// Its bytes, without the terminating zero (at most `capacity - 1`).
    pub fn to_bytes(self) -> Vec<u8> {
        let start = self.text.0.get();
        (0..self.capacity - 1).map(|i| crate::machine::rd8(start + i)).take_while(|&b| b != 0).collect()
    }
    /// Writes `text` into it (cut to fit), zero-terminated.
    #[inline]
    pub fn set(self, text: &[u8]) {
        let text = &text[..text.len().min(self.capacity as usize - 1)];
        crate::machine::write_bytes(self.text.0.get(), text);
        crate::machine::wr8(self.text.0.get() + text.len() as u32, 0);
    }
}

impl fmt::Debug for GameStr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?}", self.to_string_lossy())
    }
}
impl sealed::Address for GameStr {
    const NAME: &'static str = "string";
    #[inline]
    fn from_address(address: NonZeroU32, _: Token) -> Self {
        GameStr(address)
    }
    #[inline]
    fn address(self, _: Token) -> NonZeroU32 {
        self.0
    }
}
impl Handle for GameStr {}
handle_values!([] GameStr);
