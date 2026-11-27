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
}

macro_rules! integer {
    ($($t:ty: $size:literal, $read:ident, $write:ident;)*) => {$(
        impl GuestValue for $t {
            const SIZE: u32 = $size;
            fn load(address: u32, _: Token) -> Self {
                $read(address) as $t
            }
            fn store(address: u32, value: Self, _: Token) {
                $write(address, value as _)
            }
        }
        impl Register for $t {
            fn from_reg(value: u32, _: Token) -> Self {
                value as $t
            }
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

impl GuestValue for f32 {
    const SIZE: u32 = 4;
    fn load(address: u32, _: Token) -> Self {
        f32::from_bits(rd32(address))
    }
    fn store(address: u32, value: Self, _: Token) {
        wr32(address, value.to_bits())
    }
}

/// A one-byte flag in memory; as a result, the low byte of eax (what the game's `test al, al`
/// looks at).
impl GuestValue for bool {
    const SIZE: u32 = 1;
    fn load(address: u32, _: Token) -> Self {
        rd8(address) != 0
    }
    fn store(address: u32, value: Self, _: Token) {
        wr8(address, value as u8)
    }
}
impl Register for bool {
    fn from_reg(value: u32, _: Token) -> Self {
        value & 0xff != 0
    }
    fn to_reg(self, _: Token) -> u32 {
        self as u32
    }
}

impl Register for () {
    const VOID: bool = true;
    fn from_reg(_: u32, _: Token) -> Self {}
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

/// A place in guest memory holding a `T`.
pub struct Var<T> {
    address: NonZeroU32,
    kind: PhantomData<fn() -> T>,
}

impl<T> Var<T> {
    /// The place at a guest address (the bridge's declarations only).
    pub(crate) const fn at(address: u32) -> Self {
        match NonZeroU32::new(address) {
            Some(address) => Var { address, kind: PhantomData },
            None => panic!("a Var at address 0"),
        }
    }
}

impl<T: GuestValue> Var<T> {
    pub fn get(self) -> T {
        T::load(self.address.get(), TOKEN)
    }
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
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Var<T> {}
impl<T> PartialEq for Var<T> {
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
    fn from_address(address: NonZeroU32, _: Token) -> Self {
        Var { address, kind: PhantomData }
    }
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
            fn load(address: u32, _: $crate::Token) -> Self {
                <Option<$t> as $crate::GuestValue>::load(address, $crate::value::TOKEN)
                    .unwrap_or_else(|| $crate::value::null(<$t as $crate::value::sealed::Address>::NAME))
            }
            fn store(address: u32, value: Self, _: $crate::Token) {
                $crate::machine::wr32(address, <$t as $crate::value::sealed::Address>::address(value, $crate::value::TOKEN).get())
            }
        }
        impl<$($generics)*> $crate::GuestValue for Option<$t> {
            const SIZE: u32 = 4;
            fn load(address: u32, _: $crate::Token) -> Self {
                ::std::num::NonZeroU32::new($crate::machine::rd32(address))
                    .map(|a| <$t as $crate::value::sealed::Address>::from_address(a, $crate::value::TOKEN))
            }
            fn store(address: u32, value: Self, _: $crate::Token) {
                $crate::machine::wr32(address, value.map_or(0, |v| <$t as $crate::value::sealed::Address>::address(v, $crate::value::TOKEN).get()))
            }
        }
        impl<$($generics)*> $crate::Register for $t {
            fn from_reg(value: u32, _: $crate::Token) -> Self {
                ::std::num::NonZeroU32::new(value)
                    .map(|a| <$t as $crate::value::sealed::Address>::from_address(a, $crate::value::TOKEN))
                    .unwrap_or_else(|| $crate::value::null(<$t as $crate::value::sealed::Address>::NAME))
            }
            fn to_reg(self, _: $crate::Token) -> u32 {
                <$t as $crate::value::sealed::Address>::address(self, $crate::value::TOKEN).get()
            }
        }
        impl<$($generics)*> $crate::Register for Option<$t> {
            fn from_reg(value: u32, _: $crate::Token) -> Self {
                ::std::num::NonZeroU32::new(value).map(|a| <$t as $crate::value::sealed::Address>::from_address(a, $crate::value::TOKEN))
            }
            fn to_reg(self, _: $crate::Token) -> u32 {
                self.map_or(0, |v| <$t as $crate::value::sealed::Address>::address(v, $crate::value::TOKEN).get())
            }
        }
    };
}
pub(crate) use handle_values;

handle_values!([T] Var<T>);

/// A zero-terminated string in guest memory (the game's text is Windows-1252).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GameStr(NonZeroU32);

impl GameStr {
    /// Its bytes, without the terminating zero.
    pub fn to_bytes(self) -> Vec<u8> {
        crate::machine::read_cstr(self.0.get())
    }
    /// Its text, for logs (bytes above 0x7f shown as their Windows-1252 Latin-1 subset).
    pub fn to_string_lossy(self) -> String {
        self.to_bytes().into_iter().map(char::from).collect()
    }
}
impl fmt::Debug for GameStr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?}", self.to_string_lossy())
    }
}
impl sealed::Address for GameStr {
    const NAME: &'static str = "string";
    fn from_address(address: NonZeroU32, _: Token) -> Self {
        GameStr(address)
    }
    fn address(self, _: Token) -> NonZeroU32 {
        self.0
    }
}
impl Handle for GameStr {}
handle_values!([] GameStr);
