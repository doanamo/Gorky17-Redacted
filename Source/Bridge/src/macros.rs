//! The declaration macros of the bridge's area modules.
//!
//! **`game_functions!`**: the game's functions, one entry each. The analysis scripts read these
//! entries too (Tools/Analysis/Scripts/FunctionNames.py), so each keeps this shape: one or more
//! `///` lines (the first says in one line what the function does), then on one line
//! `sure|guess ADDRESS` and either a typed signature or `untyped NAME;`:
//! ```ignore
//! game_functions! {
//!     /// The battle panel's update: hover, buttons, hero portraits; true when the mouse is over it.
//!     sure 0x004b_2440 cdecl fn battle_panel_update() -> bool;
//!     /// Ends the game, with an error message if given.
//!     guess 0x0040_1f20 untyped exit_with_message;
//! }
//! ```
//! `sure`: its purpose is established (decompiled and read, or seen in a run); `guess`: a good
//! guess from its calls, strings or callers. A typed entry makes:
//! - `name(args) -> result`: calls the function;
//! - `name::original(args)`: calls it without its replace hook (from inside that hook);
//! - `name::replace(|args| -> Flow<result>)`: a replace hook, for `install`;
//! - `name::FUNCTION`: the `Function` (its name, and the address for `raw` hooks).
//!
//! An untyped entry makes only `name::FUNCTION`: type it before calling it.
//!
//! **`game_struct!`**: a game object type, used through a handle that wraps its address:
//! ```ignore
//! game_struct! {
//!     /// An item.
//!     pub struct Item {
//!         /// Its item id.
//!         0x58 id: u32;
//!         /// The picked flags of the rows, one byte each.
//!         0x10 picked[]: bool;
//!         /// The rows, 0x40 bytes apart.
//!         0x88 row[0x40]: ChestRow;
//!     }
//!     virtual {
//!         /// True for items (vtable +0x68).
//!         0x68 fn is_item() -> bool;
//!     }
//! }
//! ```
//! A field gives `item.id()`, a `Var` to `get` and `set`. `name[]: T` is an array of values
//! (`picked(i)`, a `Var`); `name[STRIDE]: S` an array of structs inside this one (`row(i)`, a
//! handle). A `virtual` method is called through the object's vtable (thiscall). A field we
//! don't understand yet still gets a name and a doc saying what is known: the runtime never
//! writes an offset.

/// See the module docs.
macro_rules! game_functions {
    () => {};
    (
        $(#[$meta:meta])*
        $certainty:ident $address:literal untyped $name:ident;
        $($rest:tt)*
    ) => {
        $(#[$meta])*
        pub mod $name {
            pub const FUNCTION: $crate::Function =
                $crate::Function::new($address, stringify!($name), __sure!($certainty));
        }
        game_functions!($($rest)*);
    };
    (
        $(#[$meta:meta])*
        $certainty:ident $address:literal $convention:ident fn $name:ident($($arg:ident: $type:ty),* $(,)?) $(-> $result:ty)?;
        $($rest:tt)*
    ) => {
        $(#[$meta])*
        pub fn $name($($arg: $type),*) -> __result!($($result)?) {
            let args: &[u32] = &[$($crate::Register::to_reg($arg, $crate::value::TOKEN)),*];
            $crate::Register::from_reg($crate::function::call($name::FUNCTION, __convention!($convention), args), $crate::value::TOKEN)
        }
        $(#[$meta])*
        pub mod $name {
            #[allow(unused_imports)] // the argument types are named in the parent module
            use super::*;
            pub const FUNCTION: $crate::Function =
                $crate::Function::new($address, stringify!($name), __sure!($certainty));
            /// Calls the game's own code, skipping the replace hook (for use inside that hook).
            pub fn original($($arg: $type),*) -> __result!($($result)?) {
                let args: &[u32] = &[$($crate::Register::to_reg($arg, $crate::value::TOKEN)),*];
                $crate::Register::from_reg($crate::function::call_original(FUNCTION, __convention!($convention), args), $crate::value::TOKEN)
            }
            const ARGS: usize = <[&str]>::len(&[$(stringify!($arg)),*]);
            const _: () = $crate::function::check_signature(__convention!($convention), ARGS);
            /// A replace hook on this function, for `install`.
            pub fn replace(
                handler: impl Fn($($type),*) -> $crate::Flow<__result!($($result)?)> + Send + Sync + 'static,
            ) -> $crate::Hook {
                $crate::Hook::typed(FUNCTION, __convention!($convention), ARGS, move |_values: &[u32]| {
                    let mut _next = _values.iter().copied();
                    handler($(<$type as $crate::Register>::from_reg(_next.next().unwrap_or(0), $crate::value::TOKEN)),*)
                })
            }
        }
        game_functions!($($rest)*);
    };
}

/// See the module docs.
macro_rules! game_struct {
    (
        $(#[$meta:meta])*
        pub struct $name:ident {
            $(
                $(#[$field_meta:meta])*
                $offset:literal $field:ident $([$($stride:literal)?])?: $type:ty;
            )*
        }
        $(virtual {
            $(
                $(#[$method_meta:meta])*
                $slot:literal fn $method:ident($($arg:ident: $arg_type:ty),* $(,)?) $(-> $result:ty)?;
            )*
        })?
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name(pub(crate) ::std::num::NonZeroU32);

        impl $crate::value::sealed::Address for $name {
            const NAME: &'static str = stringify!($name);
            fn from_address(address: ::std::num::NonZeroU32, _: $crate::Token) -> Self {
                $name(address)
            }
            fn address(self, _: $crate::Token) -> ::std::num::NonZeroU32 {
                self.0
            }
        }
        impl $crate::Handle for $name {}
        $crate::value::handle_values!([] $name);

        impl ::std::fmt::Debug for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter) -> ::std::fmt::Result {
                write!(f, "{}({:#x})", stringify!($name), self.0)
            }
        }

        impl $name {
            $(
                __field!($(#[$field_meta])* $offset $field [$([$($stride)?])?] $type);
            )*
            $($(
                $(#[$method_meta])*
                pub fn $method(self, $($arg: $arg_type),*) -> __result!($($result)?) {
                    let this = self.0.get();
                    let method = $crate::machine::rd32($crate::machine::rd32(this) + $slot);
                    let args: &[u32] = &[this, $($crate::Register::to_reg($arg, $crate::value::TOKEN)),*];
                    $crate::Register::from_reg($crate::function::call(
                        $crate::Function::new(method, stringify!($method), true),
                        $crate::Convention::Thiscall,
                        args,
                    ), $crate::value::TOKEN)
                }
            )*)?
        }
    };
}

macro_rules! __field {
    // A value.
    ($(#[$meta:meta])* $offset:literal $field:ident [] $type:ty) => {
        $(#[$meta])*
        pub fn $field(self) -> $crate::Var<$type> {
            $crate::Var::at(self.0.get() + $offset)
        }
    };
    // An array of values.
    ($(#[$meta:meta])* $offset:literal $field:ident [[]] $type:ty) => {
        $(#[$meta])*
        pub fn $field(self, index: u32) -> $crate::Var<$type> {
            $crate::Var::at(self.0.get() + $offset + index * <$type as $crate::GuestValue>::SIZE)
        }
    };
    // An array of structs inside this one.
    ($(#[$meta:meta])* $offset:literal $field:ident [[$stride:literal]] $type:ty) => {
        $(#[$meta])*
        pub fn $field(self, index: u32) -> $type {
            let address = self.0.get() + $offset + index * $stride;
            <$type as $crate::value::sealed::Address>::from_address(
                ::std::num::NonZeroU32::new(address).unwrap_or_else(|| $crate::value::null(stringify!($type))),
                $crate::value::TOKEN,
            )
        }
    };
}

macro_rules! __result {
    () => { () };
    ($t:ty) => { $t };
}

macro_rules! __sure {
    (sure) => { true };
    (guess) => { false };
}

macro_rules! __convention {
    (cdecl) => { $crate::Convention::Cdecl };
    (stdcall) => { $crate::Convention::Stdcall };
    (thiscall) => { $crate::Convention::Thiscall };
    (fastcall) => { $crate::Convention::Fastcall };
}
