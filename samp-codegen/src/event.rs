use proc_macro::TokenStream;
use quote::{quote, quote_spanned};

use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{
    parse_macro_input, Error, FnArg, Ident, ItemFn, LitStr, Pat, Result, Token,
};

/// #[event(name = "OnGameModeInit")]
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
    let origin_fn = parse_macro_input!(input as ItemFn);

    let origin_name = &origin_fn.ident;
    let origin_name_str = origin_name.to_string();

    // Checking the signature: (&self), (&Amx), (...optional i32 params...)
    let mut iter = origin_fn.decl.inputs.iter();

    // 1) self
    let self_ok = match iter.next() {
        Some(FnArg::SelfRef(_)) | Some(FnArg::SelfValue(_)) => true,
        _ => false,
    };
    if !self_ok {
        return Error::new(
            origin_fn.ident.span(),
            "#[event] method must be an inherent method (start with `&self`)",
        )
        .to_compile_error()
        .into();
    }

    // 2) &Amx – allow everything, don't strictly validate the type
    let amx_ok = match iter.next() {
        Some(FnArg::Captured(_)) => true,
        _ => false,
    };
    if !amx_ok {
        return Error::new(
            origin_fn.ident.span(),
            "#[event] method must take `&Amx` as the second argument",
        )
        .to_compile_error()
        .into();
    }

    // The remaining parameters - we collect their identifiers and generate a read from Args.
    let mut call_idents: Vec<proc_macro2::TokenStream> = Vec::new();
    let mut read_bindings: Vec<proc_macro2::TokenStream> = Vec::new();

    for (idx, arg) in iter.enumerate() {
        match arg {
            FnArg::Captured(capt) => {
                // argument name (if there is no name, we'll come up with argN)
                let var_ident = match &capt.pat {
                    Pat::Ident(pi) => pi.ident.clone(),
                    _ => Ident::new(&format!("arg{}", idx), capt.pat.span()),
                };

                // MVP: read as i32 (corresponds to OnPlayerConnect)
                read_bindings.push(quote_spanned! {capt.span()=>
                    let #var_ident: i32 = match __args.next::<i32>() {
                        Some(v) => v,
                        None => 0,
                    };
                });
                call_idents.push(quote_spanned! {capt.span()=> #var_ident });
            }
            _ => {
                return Error::new(
                    origin_fn.ident.span(),
                    "Unsupported argument form in #[event] method (use simple typed params)",
                )
                .to_compile_error()
                .into();
            }
        }
    }

    // thunk and logger (associated functions inside impl)
    let thunk_ident = Ident::new(
        &format!("__samp_event_thunk_{}", origin_name_str),
        origin_fn.ident.span(),
    );
    let reg_ident = Ident::new(
        &format!("__samp_reg_event_{}", origin_name_str),
        origin_fn.ident.span(),
    );

    let event_name_lit = LitStr::new(&args.name, origin_fn.ident.span());

    let expanded = quote! {
        #origin_fn

        // Called by the dispatcher when public is received (via OnPublicCall)
        #[doc(hidden)]
        fn #thunk_ident(__amx: &samp::amx::Amx, __params: *mut i32) -> i32 {
            // We get the plugin instance and create a stream of arguments
            let __inst = unsafe { samp::plugin::get::<Self>() };
            let __inst = unsafe { __inst.as_ref() };
            let mut __args = samp::args::Args::new(__amx, __params);

            // read the parameters (if any)
            #(#read_bindings)*

            // call a custom handler
            match __inst.#origin_name(__amx #(, #call_idents)* ) {
                Ok(v) => samp::plugin::convert_return_value(v),
                Err(_e) => 1,
            }
        }

        // Register thunk at runtime under a specific public name
        #[doc(hidden)]
        pub fn #reg_ident() {
            // IMPORTANT: associated function -> passed as Self::<fn>
            samp::events::register_event(#event_name_lit, Self::#thunk_ident);
        }
    };

    expanded.into()
}
