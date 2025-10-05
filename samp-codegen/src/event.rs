use proc_macro::TokenStream;
use quote::{quote, quote_spanned};

use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{parse_macro_input, Error, FnArg, Ident, ItemFn, LitStr, Pat, Result, Token};

use crate::EVENT_PREFIX;
use crate::REG_EVENT_PREFIX;

struct EventName {
    pub name: String,
}

impl Parse for EventName {
    fn parse(input: ParseStream) -> Result<Self> {
        let mut name = String::new();

        while !input.is_empty() {
            let ident: Ident = input.parse()?;

            if ident == "name" {
                let _: Token![=] = input.parse()?;
                let event_name: LitStr = input.parse()?;
                name = event_name.value();
            } else {
                return Err(Error::new(
                    ident.span(),
                    "Unexpected argument. Only \"name\" is supported.",
                ));
            }

            let _: Option<Token![,]> = input.parse()?;
        }

        Ok(EventName { name })
    }
}

// Generate event glue very similar to #[native], but routed from OnPublicCall.
pub fn create_event(args: TokenStream, input: TokenStream) -> TokenStream {
    let event = parse_macro_input!(args as EventName);
    let origin_fn = parse_macro_input!(input as ItemFn);

    let vis = &origin_fn.vis;
    let origin_name = &origin_fn.ident;
    let args_iter = origin_fn.decl.inputs.iter();

    let event_tramp = prepend(&origin_fn.ident, EVENT_PREFIX);
    let reg_name = prepend(&origin_fn.ident, REG_EVENT_PREFIX);
    let amx_name = &event.name;

    // Skip &self and &Amx
    let fn_input = origin_fn.decl.inputs.iter().skip(2);
    let fn_input_idents = fn_input
        .map(|arg| match arg {
            FnArg::Captured(capt) => {
                if let Pat::Ident(pat_ident) = &capt.pat {
                    let ident = &pat_ident.ident;
                    Some(quote_spanned!(capt.span() => #ident))
                } else {
                    None
                }
            }
            _ => None,
        })
        .flatten();

    let args_parsing: proc_macro2::TokenStream = args_iter
        .skip(2)
        .map(|arg| {
            match arg {
                FnArg::Captured(capt) => {
                    if let Pat::Ident(pat_ident) = &capt.pat {
                        let ident = &pat_ident.ident;
                        Some(quote_spanned! {
                            capt.span() =>
                                let #ident = match args.next() {
                                    Some(#ident) => #ident,
                                    None => {
                                        println!("error: couldn't parse variable {:?} in {:?} event.", stringify!(#ident), #amx_name);
                                        return 1; // keep callback chain going
                                    }
                                };
                        })
                    } else {
                        None
                    }
                }
                _ => None,
            }
        })
        .flatten()
        .collect();

    let generated_tramp = quote! {
        // Trampoline called from the central dispatcher.
        #vis extern "C" fn #event_tramp(amx: *mut samp::raw::types::AMX, params: *mut i32, retval: *mut i32) -> i32 {
            let amx_ident = samp::amx::AmxIdent::from(amx);

            let amx = match samp::amx::get(amx_ident) {
                Some(amx) => amx,
                None => {
                    // For compatibility with plugins which didn't insert AMX in time (GDK),
                    // insert it lazily.
                    samp::amx::add(amx);
                    samp::amx::get(amx_ident).unwrap()
                }
            };

            let mut args = samp::args::Args::new(amx, params);
            let plugin = samp::plugin::get::<Self>();

            #(#args_parsing)*

            unsafe {
                match plugin.as_ref().#origin_name(amx, #(#fn_input_idents),*) {
                    Ok(ret) => {
                        if !retval.is_null() {
                            *retval = samp::plugin::convert_return_value(ret);
                        }
                        1
                    }
                    Err(err) => {
                        println!("error: {}", err);
                        1
                    }
                }
            }
        }
    };

    let generated_reg = quote! {
        // Registration shim invoked from initialize_plugin!(...).
        #vis fn #reg_name() {
            samp::events::register(#amx_name, Self::#event_tramp);
        }
    };

    let generated = quote! {
        #origin_fn
        #generated_reg
        #generated_tramp
    };

    generated.into()
}

fn prepend(ident: &Ident, prefix: &str) -> Ident {
    Ident::new(&format!("{}{}", prefix, ident), ident.span())
}
