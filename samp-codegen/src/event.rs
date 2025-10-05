use proc_macro::TokenStream;
use quote::{quote, quote_spanned};

use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{
    parse_macro_input, Error, FnArg, Ident, ItemFn, LitStr, Pat, Result, Token, Type,
};

/// event(name = "OnGameModeInit")
struct EventArgs {
    pub name: String,
}

impl Parse for EventArgs {
    fn parse(input: ParseStream) -> Result<Self> {
        // ожидаем: name = "..."
        let ident: Ident = input.parse()?;
        if ident != "name" {
            return Err(Error::new(ident.span(), "expected `name = \"...\"`"));
        }
        let _: Token![=] = input.parse()?;
        let lit: LitStr = input.parse()?;
        Ok(Self { name: lit.value() })
    }
}

pub fn create_event(args: TokenStream, input: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as EventArgs);
    let input_fn = parse_macro_input!(input as ItemFn);
    let user_fn_ident = input_fn.sig.ident.clone();
    let user_fn_ident_str = user_fn_ident.to_string();

    // Check signature: [&self], (&Amx), [typed parameters...]
    // MVP: We only support i32 event parameters other than &Amx.
    let mut inputs = input_fn.sig.inputs.clone().into_iter();

    // 1) &self / self — skip
    let _self_ok = match inputs.next() {
        Some(FnArg::Receiver(_)) => true,
        Some(FnArg::Typed(_)) => {
            return Error::new(
                user_fn_ident.span(),
                "#[event] method must be an inherent method (have `&self`)",
            )
            .to_compile_error()
            .into()
        }
        None => {
            return Error::new(
                user_fn_ident.span(),
                "#[event] method must have signature like `fn(&self, amx: &Amx, ...)`",
            )
            .to_compile_error()
            .into()
        }
    };

    // 2) &Amx — skip, but check if one exists
    let _amx_ok = match inputs.next() {
        Some(FnArg::Typed(pat_ty)) => {
            match *pat_ty.ty {
                Type::Path(_) | Type::Reference(_) => true,
                _ => false,
            }
        }
        _ => false,
    };

    if !_amx_ok {
        return Error::new(
            user_fn_ident.span(),
            "#[event] method must take `&Amx` as the second argument",
        )
        .to_compile_error()
        .into();
    }

    // Other parameters (MVP: i32 only)
    // For each, generate a read from Args::next::<i32>()
    let mut read_args: Vec<proc_macro2::TokenStream> = Vec::new();
    for (idx, arg) in inputs.enumerate() {
        match arg {
            FnArg::Typed(pat_ty) => {
                let var_ident = match *pat_ty.pat {
                    Pat::Ident(ref pi) => pi.ident.clone(),
                    _ => Ident::new(&format!("arg{}", idx), pat_ty.ty.span()),
                };

                let is_i32 = match *pat_ty.ty {
                    Type::Path(ref tp) => {
                        tp.path.segments.last().map(|s| s.ident == "i32").unwrap_or(false)
                    }
                    _ => false,
                };

                if !is_i32 {
                    return Error::new(
                        pat_ty.ty.span(),
                        "Only `i32` parameters are supported by #[event] MVP",
                    )
                    .to_compile_error()
                    .into();
                }

                read_args.push(quote_spanned! {pat_ty.ty.span()=>
                    let #var_ident: i32 = match __args.next::<i32>() {
                        Some(v) => v,
                        None => 0,
                    };
                });
            }
            _ => {
                return Error::new(
                    user_fn_ident.span(),
                    "Unsupported argument form in #[event] method",
                )
                .to_compile_error()
                .into();
            }
        }
    }

    // Name of the thunk and the registrar
    let thunk_ident = Ident::new(
        &format!("__samp_event_handler_{}", user_fn_ident_str),
        user_fn_ident.span(),
    );
    let reg_ident = Ident::new(
        &format!("__samp_reg_event_{}", user_fn_ident_str),
        user_fn_ident.span(),
    );

    // Generation:
    //
    // - leave the user function as is
    // - add a thunk: fn(&Amx, *mut i32) -> i32
    // - add a logger: call samp::events::register_event("Name", thunk)
    let expanded = quote! {
        #input_fn

        #[doc(hidden)]
        fn #thunk_ident(__amx: &samp::amx::Amx, __params: *mut i32) -> i32 {
            let __inst = unsafe { samp::plugin::get::<Self>() };
            let __inst = unsafe { __inst.as_ref() };

            // We create a stream of arguments and read them in the order specified by the user in the signature.
            let mut __args = samp::args::Args::new(__amx, __params);
            #(#read_args)*

            // Call a custom handler.
            match __inst.#user_fn_ident(__amx #(, #read_args)* ) {
                Ok(v) => samp::plugin::convert_return_value(v),
                Err(_) => 1, // by default we don't block the chain
            }
        }

        #[doc(hidden)]
        pub fn #reg_ident() {
            samp::events::register_event(#args.name, #thunk_ident);
        }
    };

    TokenStream::from(expanded)
}
