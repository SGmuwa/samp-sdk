use proc_macro::TokenStream;
use quote::{quote, quote_spanned};
use syn::parse::{Parse, ParseStream};
use syn::{parse_macro_input, Error, Ident, ItemFn, LitStr, Result, Token};

use crate::REG_EVENT_PREFIX;

struct EventName {
    pub name: String,
}

impl Parse for EventName {
    fn parse(input: ParseStream) -> Result<Self> {
        // We only support: #[event(name = "...")]
        let ident: Ident = input.parse()?;
        if ident != "name" {
            return Err(Error::new(ident.span(), "expected `name = \"...\"`"));
        }
        let _: Token![=] = input.parse()?;
        let lit: LitStr = input.parse()?;
        Ok(EventName { name: lit.value() })
    }
}

pub fn create_event(args: TokenStream, input: TokenStream) -> TokenStream {
    let ev = parse_macro_input!(args as EventName);
    let origin_fn = parse_macro_input!(input as ItemFn);

    let vis = &origin_fn.vis;
    let origin_name = &origin_fn.ident;
    let reg_name = prepend(&origin_fn.ident, REG_EVENT_PREFIX);

    // For MVP we support only 2 callbacks.
    let setter = match ev.name.as_str() {
        "OnGameModeInit" => {
            // set_on_game_mode_init(|amx| { Self::on_game_mode_init(amx) })
            quote_spanned! { origin_fn.span()=>
                unsafe {
                    samp::events::set_on_game_mode_init(|amx: &samp::amx::Amx| -> i32 {
                        let plugin = samp::plugin::get::<Self>();
                        let this = unsafe { plugin.as_ref() };
                        match this.#origin_name(amx) {
                            Ok(v) => samp::plugin::convert_return_value(v),
                            Err(_e) => 1, // continue the callback chain
                        }
                    });
                }
            }
        }
        "OnPlayerConnect" => {
            // set_on_player_connect(|amx, player_id| { Self::on_connect(amx, player_id) })
            quote_spanned! { origin_fn.span()=>
                unsafe {
                    samp::events::set_on_player_connect(|amx: &samp::amx::Amx, player_id: i32| -> i32 {
                        let plugin = samp::plugin::get::<Self>();
                        let this = unsafe { plugin.as_ref() };
                        match this.#origin_name(amx, player_id) {
                            Ok(v) => samp::plugin::convert_return_value(v),
                            Err(_e) => 1,
                        }
                    });
                }
            }
        }
        other => {
            return Error::new(
                origin_fn.sig.ident.span(),
                format!("unsupported event `{}` (MVP supports only OnGameModeInit, OnPlayerConnect)", other),
            )
            .to_compile_error()
            .into();
        }
    };

    let generated = quote! {
        #origin_fn

        #vis fn #reg_name() {
            #setter
        }
    };

    generated.into()
}

fn prepend(ident: &Ident, prefix: &str) -> Ident {
    Ident::new(&format!("{}{}", prefix, ident), ident.span())
}
