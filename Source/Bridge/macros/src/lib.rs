//! The bridge's declaration attributes. They run inside the compiler while the bridge builds:
//! each reads a declaration in plain Rust syntax, checks it, and writes the bridge's code for it
//! (calls, hooks, field accessors). Only the bridge uses them; the game program never contains
//! this crate.
//!
//! **`#[game_function(ADDRESS, CONVENTION, sure|guess[, hook = replace|entry])]`** on a function
//! without a body:
//! ```ignore
//! /// The battle panel's update: hover, buttons, hero portraits; true when the mouse is over it.
//! #[game_function(0x004b_2440, cdecl, sure)]
//! pub fn battle_panel_update() -> bool;
//!
//! /// Ends the game, with an error message if given.
//! #[game_function(0x0040_1f20, untyped, guess)]
//! pub fn exit_with_message();
//! ```
//! CONVENTION is `cdecl`, `stdcall`, `thiscall` or `fastcall`, or `untyped` when the signature
//! is not known yet. `sure`: its purpose is established (decompiled and read, or seen in a run);
//! `guess`: a good guess from its calls, strings or callers. The analysis scripts read these
//! declarations too (Tools/Analysis/Scripts/FunctionNames.py), so each keeps this shape: `///`
//! lines (the first says in one line what the function does), the attribute on one line, then
//! the `pub fn` line. `hook = replace` or `hook = entry` marks a hooked function: the recompiler
//! writes the call to our code at its start (Source/Bridge/declared_hooks.rs reads these
//! declarations for it and for the bridge's startup check, which wants exactly one hook in
//! hooks.rs for each). A typed declaration makes:
//! - `name(args) -> result`: calls the function;
//! - with `hook = replace`, `name::original(args)`: calls it without its replace hook (from
//!   inside that hook), and `name::replace(|args| -> Flow<result>)`: the hook, for `install`.
//!
//! Any declaration with `hook = entry` makes `name::entry(handler)`: the hook told when the
//! function starts.
//!
//! A float result is declared `f64`: it comes in st0, as the emulator holds it (a double).
//! - `name::FUNCTION`: the `Function` (its name and address).
//!
//! An untyped one makes only `name::FUNCTION`: type it before calling it.
//!
//! **`#[game_struct]`** on a struct whose fields carry `#[at(OFFSET)]`:
//! ```ignore
//! /// One row of the chest window.
//! #[game_struct]
//! pub struct ChestRow {
//!     /// The player picked the row.
//!     #[at(0x5)]
//!     picked: bool,
//!     /// The row's items.
//!     #[at(0x10)]
//!     item: [Option<Item>],
//! }
//! ```
//! It makes a handle type (a game object's address, which only the bridge can see) with one
//! accessor per field: `row.picked()`, a `Var` to `get` and `set`. A field typed `[T]` is an
//! array of values (`row.item(i)`, a `Var`); `#[at(OFFSET, stride = N)] name: [S]` is an array of
//! structs inside this one, N bytes apart (`window.row(i)`, a handle), and
//! `#[at(OFFSET, inline)] name: S` one struct inside this one (`effect.position()`, a handle).
//! Offsets must go up and
//! fields of known size must not overlap. A field we don't understand yet still gets a name and
//! a doc saying what is known: the runtime never writes an offset.
//!
//! **`#[vtable]`** on an `impl` of a game struct, with methods without bodies marked
//! `#[slot(OFFSET)]`: each is called through the object's vtable (thiscall), e.g.
//! `#[slot(0x68)] pub fn is_item(self) -> bool;`.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{Attribute, Error, FnArg, ForeignItemFn, Ident, ItemStruct, LitInt, Pat, ReturnType, Token, Type};

/// The most arguments a typed hook reads (the bridge's `Hook::typed`).
const MAX_ARGS: usize = 16;

/// See the crate docs.
#[proc_macro_attribute]
pub fn game_function(args: TokenStream, item: TokenStream) -> TokenStream {
    expand(|| game_function_impl(args.into(), item.into()))
}

/// See the crate docs.
#[proc_macro_attribute]
pub fn game_struct(args: TokenStream, item: TokenStream) -> TokenStream {
    expand(|| game_struct_impl(args.into(), item.into()))
}

/// See the crate docs.
#[proc_macro_attribute]
pub fn vtable(args: TokenStream, item: TokenStream) -> TokenStream {
    expand(|| vtable_impl(args.into(), item.into()))
}

fn expand(f: impl FnOnce() -> syn::Result<Tokens>) -> TokenStream {
    f().unwrap_or_else(Error::into_compile_error).into()
}

/// A declaration's `hook = replace` or `hook = entry`.
#[derive(Clone, Copy, PartialEq)]
enum HookKind {
    Replace,
    Entry,
}

/// `ADDRESS, CONVENTION, sure|guess` and optionally `, hook = replace|entry`.
struct FunctionArgs {
    address: LitInt,
    convention: Ident,
    sure: bool,
    hook: Option<HookKind>,
}

impl Parse for FunctionArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let address: LitInt = input.parse()?;
        address.base10_parse::<u32>()?;
        input.parse::<Token![,]>()?;
        let convention: Ident = input.parse()?;
        if !["cdecl", "stdcall", "thiscall", "fastcall", "untyped"].contains(&convention.to_string().as_str()) {
            return Err(Error::new(convention.span(), "expected cdecl, stdcall, thiscall, fastcall or untyped"));
        }
        input.parse::<Token![,]>()?;
        let certainty: Ident = input.parse()?;
        let sure = match certainty.to_string().as_str() {
            "sure" => true,
            "guess" => false,
            _ => return Err(Error::new(certainty.span(), "expected sure or guess")),
        };
        let mut hook = None;
        if input.parse::<Option<Token![,]>>()?.is_some() {
            let key: Ident = input.parse()?;
            if key != "hook" {
                return Err(Error::new(key.span(), "expected `hook = replace` or `hook = entry`"));
            }
            input.parse::<Token![=]>()?;
            let kind: Ident = input.parse()?;
            hook = Some(match kind.to_string().as_str() {
                "replace" => HookKind::Replace,
                "entry" => HookKind::Entry,
                _ => return Err(Error::new(kind.span(), "expected replace or entry")),
            });
        }
        Ok(FunctionArgs { address, convention, sure, hook })
    }
}

/// The bridge's `Convention` for a convention name.
fn convention_path(convention: &Ident) -> Tokens {
    let variant = match convention.to_string().as_str() {
        "cdecl" => "Cdecl",
        "stdcall" => "Stdcall",
        "thiscall" => "Thiscall",
        _ => "Fastcall",
    };
    let variant = Ident::new(variant, convention.span());
    quote!(crate::Convention::#variant)
}

/// The doc comments among `attrs`, kept on what is generated.
fn docs(attrs: &[Attribute]) -> Vec<&Attribute> {
    attrs.iter().filter(|a| a.path().is_ident("doc")).collect()
}

fn result_type(output: &ReturnType) -> Tokens {
    match output {
        ReturnType::Default => quote!(()),
        ReturnType::Type(_, t) => quote!(#t),
    }
}

/// The parameters of a declaration: names and types (plain identifiers only).
fn parameters<'a>(inputs: impl Iterator<Item = &'a FnArg>) -> syn::Result<(Vec<Ident>, Vec<Type>)> {
    let (mut names, mut types) = (Vec::new(), Vec::new());
    for input in inputs {
        let FnArg::Typed(typed) = input else {
            return Err(Error::new(input.span(), "a game function takes no `self`"));
        };
        let Pat::Ident(name) = &*typed.pat else {
            return Err(Error::new(typed.pat.span(), "a parameter is a plain name"));
        };
        names.push(name.ident.clone());
        types.push((*typed.ty).clone());
    }
    Ok((names, types))
}

fn game_function_impl(args: Tokens, item: Tokens) -> syn::Result<Tokens> {
    let FunctionArgs { address, convention, sure, hook } = syn::parse2(args)?;
    let function: ForeignItemFn = syn::parse2(item)?;
    let docs = docs(&function.attrs);
    let vis = &function.vis;
    let name = &function.sig.ident;
    let name_text = name.to_string();
    let entry = (hook == Some(HookKind::Entry)).then(|| {
        quote! {
            /// The entry hook on this function (told when it starts), for `install`.
            pub fn entry(handler: fn()) -> crate::Hook {
                crate::Hook::entry(FUNCTION, handler)
            }
        }
    });
    let descriptor = quote! {
        pub const FUNCTION: crate::Function = crate::Function::new(#address, #name_text, #sure);
        #entry
    };
    if convention == "untyped" {
        if !function.sig.inputs.is_empty() || !matches!(function.sig.output, ReturnType::Default) {
            return Err(Error::new(function.sig.span(), "an untyped game function is declared as `fn name();`"));
        }
        // A replace hook needs the arguments and result: without them there is no `replace`
        // or `original`, yet the recompiler and the startup check would count it as hooked.
        if hook == Some(HookKind::Replace) {
            return Err(Error::new(function.sig.span(), "`hook = replace` needs a typed function: give its convention and signature"));
        }
        return Ok(quote! {
            #(#docs)*
            #vis mod #name {
                #descriptor
            }
        });
    }
    let (names, types) = parameters(function.sig.inputs.iter())?;
    if names.len() > MAX_ARGS {
        return Err(Error::new(function.sig.inputs.span(), format!("a hook reads at most {MAX_ARGS} arguments")));
    }
    if convention == "thiscall" && names.is_empty() {
        return Err(Error::new(function.sig.span(), "a thiscall game function takes `this` first"));
    }
    // A float result comes in st0: the call pops it, `Done` pushes it.
    if let ReturnType::Type(_, t) = &function.sig.output
        && quote!(#t).to_string() == "f32"
    {
        return Err(Error::new(t.span(), "a float result comes in st0: declare it `f64`"));
    }
    if let Some(t) = types.iter().find(|t| quote!(#t).to_string() == "f64") {
        return Err(Error::new(t.span(), "an f64 is only a result (st0)"));
    }
    let float = matches!(&function.sig.output, ReturnType::Type(_, t) if quote!(#t).to_string() == "f64");
    let convention = convention_path(&convention);
    let result = result_type(&function.sig.output);
    let count = names.len();
    let index = 0..count;
    let (call, call_original) = if float {
        (
            quote! { crate::function::call_float(#name::FUNCTION, #convention, args) },
            quote! { crate::function::call_float_original(FUNCTION, #convention, args) },
        )
    } else {
        (
            quote! { crate::Register::from_reg(crate::function::call(#name::FUNCTION, #convention, args), crate::value::TOKEN) },
            quote! { crate::Register::from_reg(crate::function::call_original(FUNCTION, #convention, args), crate::value::TOKEN) },
        )
    };
    // `original` and `replace` only on a replace-hooked function: the others have no hook to
    // skip or to make.
    let replace = (hook == Some(HookKind::Replace)).then(|| {
        quote! {
            /// Calls the game's own code, skipping the replace hook (for use inside that hook).
            pub fn original(#(#names: #types),*) -> #result {
                let args: &[u32] = &[#(crate::Register::to_reg(#names, crate::value::TOKEN)),*];
                #call_original
            }
            /// A replace hook on this function, for `install`.
            pub fn replace(handler: impl Fn(#(#types),*) -> crate::Flow<#result> + Send + Sync + 'static) -> crate::Hook {
                crate::Hook::typed(FUNCTION, #convention, #count, move |_values: &[u32]| {
                    handler(#(<#types as crate::Register>::from_reg(_values[#index], crate::value::TOKEN)),*)
                })
            }
        }
    });
    Ok(quote! {
        #(#docs)*
        #vis fn #name(#(#names: #types),*) -> #result {
            let args: &[u32] = &[#(crate::Register::to_reg(#names, crate::value::TOKEN)),*];
            #call
        }
        #(#docs)*
        #vis mod #name {
            #[allow(unused_imports)] // the argument types are named in the parent module
            use super::*;
            #descriptor
            #replace
        }
    })
}

/// `#[at(OFFSET)]`, `#[at(OFFSET, stride = N)]` or `#[at(OFFSET, inline)]`.
struct At {
    offset: u32,
    offset_literal: LitInt,
    stride: Option<LitInt>,
    inline: bool,
}

impl Parse for At {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let offset_literal: LitInt = input.parse()?;
        let offset = offset_literal.base10_parse()?;
        let (mut stride, mut inline) = (None, false);
        if input.parse::<Option<Token![,]>>()?.is_some() {
            let key: Ident = input.parse()?;
            if key == "inline" {
                inline = true;
            } else if key == "stride" {
                input.parse::<Token![=]>()?;
                stride = Some(input.parse()?);
            } else {
                return Err(Error::new(key.span(), "expected `stride = N` or `inline`"));
            }
        }
        Ok(At { offset, offset_literal, stride, inline })
    }
}

/// The size in guest memory of a field type the macro can tell (numbers, flags, pointers and
/// handles); None for anything else, which the overlap check then skips.
fn guest_size(ty: &Type) -> Option<u32> {
    let Type::Path(path) = ty else { return None };
    let last = path.path.segments.last()?.ident.to_string();
    match last.as_str() {
        "u8" | "i8" | "bool" => Some(1),
        "u16" | "i16" => Some(2),
        "u32" | "i32" | "f32" => Some(4),
        // Option<handle>, Var<T>, GameStr and the game's object handles are guest pointers.
        _ if last.starts_with(|c: char| c.is_ascii_uppercase()) => Some(4),
        _ => None,
    }
}

fn game_struct_impl(args: Tokens, item: Tokens) -> syn::Result<Tokens> {
    if !args.is_empty() {
        return Err(Error::new(args.span(), "#[game_struct] takes no arguments"));
    }
    let item: ItemStruct = syn::parse2(item)?;
    let name = &item.ident;
    let name_text = name.to_string();
    let struct_docs = docs(&item.attrs);
    let vis = &item.vis;
    let syn::Fields::Named(fields) = &item.fields else {
        if matches!(item.fields, syn::Fields::Unit) {
            return Err(Error::new(item.span(), "write a game struct with braces: `pub struct Name {}`"));
        }
        return Err(Error::new(item.fields.span(), "a game struct has named fields"));
    };
    let mut accessors = Vec::new();
    let mut end: Option<(u32, &Ident)> = None; // where the last field of known size ends
    let mut last_offset: Option<u32> = None;
    for field in &fields.named {
        let field_name = field.ident.as_ref().expect("named field");
        let at_attr = field
            .attrs
            .iter()
            .find(|a| a.path().is_ident("at"))
            .ok_or_else(|| Error::new(field_name.span(), "a game struct field needs #[at(OFFSET)]"))?;
        let at: At = at_attr.parse_args()?;
        if last_offset.is_some_and(|last| at.offset <= last) {
            return Err(Error::new(at.offset_literal.span(), "fields go in order of their offsets"));
        }
        if let Some((end, previous)) = end
            && at.offset < end
        {
            return Err(Error::new(at.offset_literal.span(), format!("overlaps the field `{previous}` before it")));
        }
        last_offset = Some(at.offset);
        let field_docs = docs(&field.attrs);
        let offset = &at.offset_literal;
        let accessor = match (&field.ty, &at.stride) {
            (ty, None) if at.inline => {
                end = None;
                quote! {
                    #(#field_docs)*
                    pub fn #field_name(self) -> #ty {
                        <#ty as crate::value::sealed::Address>::from_address(
                            ::std::num::NonZeroU32::new(self.0.get() + #offset).unwrap_or_else(|| crate::value::null(stringify!(#ty))),
                            crate::value::TOKEN,
                        )
                    }
                }
            }
            (Type::Slice(slice), Some(stride)) => {
                end = None;
                let element = &slice.elem;
                quote! {
                    #(#field_docs)*
                    pub fn #field_name(self, index: u32) -> #element {
                        let address = self.0.get() + #offset + index * #stride;
                        <#element as crate::value::sealed::Address>::from_address(
                            ::std::num::NonZeroU32::new(address).unwrap_or_else(|| crate::value::null(stringify!(#element))),
                            crate::value::TOKEN,
                        )
                    }
                }
            }
            (Type::Slice(slice), None) => {
                end = None;
                let element = &slice.elem;
                quote! {
                    #(#field_docs)*
                    pub fn #field_name(self, index: u32) -> crate::Var<#element> {
                        crate::Var::at(self.0.get() + #offset + index * <#element as crate::GuestValue>::SIZE)
                    }
                }
            }
            (_, Some(stride)) => return Err(Error::new(stride.span(), "a stride is for an array of structs: `name: [S]`")),
            (ty, None) => {
                end = guest_size(ty).map(|size| (at.offset + size, field_name));
                quote! {
                    #(#field_docs)*
                    pub fn #field_name(self) -> crate::Var<#ty> {
                        crate::Var::at(self.0.get() + #offset)
                    }
                }
            }
        };
        accessors.push(accessor);
    }
    Ok(quote! {
        #(#struct_docs)*
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        #vis struct #name(pub(crate) ::std::num::NonZeroU32);

        impl crate::value::sealed::Address for #name {
            const NAME: &'static str = #name_text;
            fn from_address(address: ::std::num::NonZeroU32, _: crate::Token) -> Self {
                #name(address)
            }
            fn address(self, _: crate::Token) -> ::std::num::NonZeroU32 {
                self.0
            }
        }
        impl crate::Handle for #name {}
        crate::value::handle_values!([] #name);

        impl ::std::fmt::Debug for #name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter) -> ::std::fmt::Result {
                write!(f, "{}({:#x})", #name_text, self.0)
            }
        }

        impl #name {
            #(#accessors)*
        }
    })
}

/// `impl Name { #[slot(OFFSET)] pub fn method(self, ...) -> T; ... }`.
struct Vtable {
    name: Ident,
    methods: Vec<ForeignItemFn>,
}

impl Parse for Vtable {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        input.parse::<Token![impl]>()?;
        let name: Ident = input.parse()?;
        let body;
        syn::braced!(body in input);
        let mut methods = Vec::new();
        while !body.is_empty() {
            methods.push(body.parse()?);
        }
        Ok(Vtable { name, methods })
    }
}

fn vtable_impl(args: Tokens, item: Tokens) -> syn::Result<Tokens> {
    if !args.is_empty() {
        return Err(Error::new(args.span(), "#[vtable] takes no arguments"));
    }
    let Vtable { name, methods } = syn::parse2(item)?;
    let mut out = Vec::new();
    for method in &methods {
        let slot_attr = method
            .attrs
            .iter()
            .find(|a| a.path().is_ident("slot"))
            .ok_or_else(|| Error::new(method.sig.ident.span(), "a vtable method needs #[slot(OFFSET)]"))?;
        let slot: LitInt = slot_attr.parse_args()?;
        let mut inputs = method.sig.inputs.iter();
        if !matches!(inputs.next(), Some(FnArg::Receiver(r)) if r.reference.is_none()) {
            return Err(Error::new(method.sig.span(), "a vtable method takes `self` first"));
        }
        let (names, types) = parameters(inputs)?;
        if names.len() + 1 > MAX_ARGS {
            return Err(Error::new(method.sig.inputs.span(), format!("a call passes at most {MAX_ARGS} arguments")));
        }
        let docs = docs(&method.attrs);
        let vis = &method.vis;
        let method_name = &method.sig.ident;
        let method_text = method_name.to_string();
        let result = result_type(&method.sig.output);
        out.push(quote! {
            #(#docs)*
            #vis fn #method_name(self, #(#names: #types),*) -> #result {
                let this = self.0.get();
                let method = crate::machine::rd32(crate::machine::rd32(this) + #slot);
                let args: &[u32] = &[this, #(crate::Register::to_reg(#names, crate::value::TOKEN)),*];
                crate::Register::from_reg(
                    crate::function::call(crate::Function::new(method, #method_text, true), crate::Convention::Thiscall, args),
                    crate::value::TOKEN,
                )
            }
        });
    }
    Ok(quote! {
        impl #name {
            #(#out)*
        }
    })
}

#[cfg(test)]
mod tests {
    use super::game_function_impl;
    use quote::quote;

    fn error(args: super::Tokens, item: super::Tokens) -> Option<String> {
        game_function_impl(args, item).err().map(|e| e.to_string())
    }

    #[test]
    fn hooks_on_untyped_functions() {
        // An entry hook needs no signature; a replace hook does.
        assert_eq!(error(quote!(0x0040_1000, untyped, guess, hook = entry), quote!(pub fn f();)), None);
        let refused = error(quote!(0x0040_1000, untyped, guess, hook = replace), quote!(pub fn f();));
        assert!(refused.is_some_and(|e| e.contains("needs a typed function")));
        assert_eq!(error(quote!(0x0040_1000, cdecl, guess, hook = replace), quote!(pub fn f(a: u32) -> u32;)), None);
    }
}
