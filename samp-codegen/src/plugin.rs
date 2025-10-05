use proc_macro::TokenStream;
use quote::quote;

use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{bracketed, parse_macro_input, Block, Error, Ident, Path, Result, Stmt, Token};

use crate::{REG_PREFIX, REG_EVENT_PREFIX};

struct InitPlugin {
    natives_list: Option<Punctuated<Path, Token![,]>>,
    events_list: Option<Punctuated<Path, Token![,]>>,
    block: Vec<Stmt>,
}

impl Parse for InitPlugin {
    fn parse(input: ParseStream) -> Result<Self> {
        let mut natives_list: Option<Punctuated<Path, Token![,]>> = None;
        let mut events_list: Option<Punctuated<Path, Token![,]>> = None;

        // We allow sections in any order: natives: [...], events: [...],
        while !input.is_empty() && !input.peek(Token![{]) {
            if !input.peek(Ident) {
                break;
            }
            let ident: Ident = input.parse()?;
            let _: Token![:] = input.parse()?;

            let content;
            let _ = bracketed!(content in input);

            if ident == "natives" {
                natives_list = Some(content.parse_terminated(Path::parse)?);
            } else if ident == "events" {
                events_list = Some(content.parse_terminated(Path::parse)?);
            } else {
                return Err(Error::new(ident.span(), "expected `natives: [...]` or `events: [...]`"));
            }

            // optional comma after section
            let _: Option<Token![,]> = input.parse()?;
        }

        Ok(InitPlugin {
            natives_list,
            events_list,
            block: input.call(Block::parse_within)?,
        })
    }
}

pub fn create_plugin(input: TokenStream) -> TokenStream {
    let mut plugin = parse_macro_input!(input as InitPlugin);
    let block = &plugin.block;

    // Вектор рег-функций для native'ов
    let natives: proc_macro2::TokenStream = plugin
        .natives_list
        .iter_mut()
        .flatten()
        .map(|path| {
            if let Some(mut last_part) = path.segments.last_mut() {
                last_part.value_mut().ident = Ident::new(
                    &format!("{}{}", REG_PREFIX, last_part.value().ident),
                    last_part.value().ident.span(),
                );
            }
            quote!(#path(),)
        })
        .collect();

    // Calling reg functions for events
    let events: proc_macro2::TokenStream = plugin
        .events_list
        .iter_mut()
        .flatten()
        .map(|path| {
            if let Some(mut last_part) = path.segments.last_mut() {
                last_part.value_mut().ident = Ident::new(
                    &format!("{}{}", REG_EVENT_PREFIX, last_part.value().ident),
                    last_part.value().ident.span(),
                );
            }
            quote!(#path();)
        })
        .collect();

    let generated = quote! {
        #[no_mangle]
        pub extern "system" fn Load(server_data: *const usize) -> i32 {
            samp::interlayer::load(server_data);
            return 1;
        }

        #[no_mangle]
        pub extern "system" fn Unload() {
            samp::interlayer::unload();
        }

        #[no_mangle]
        pub extern "system" fn AmxLoad(amx: *mut samp::raw::types::AMX) {
            let natives = vec![#natives];
            samp::interlayer::amx_load(amx, &natives);
        }

        #[no_mangle]
        pub extern "system" fn AmxUnload(amx: *mut samp::raw::types::AMX) {
            samp::interlayer::amx_unload(amx);
        }

        #[no_mangle]
        pub extern "system" fn Supports() -> u32 {
            // First, we create a runtime + plugin instance.
            let constructor = || {
                #(#block)*
            };
            samp::plugin::initialize(constructor);

            // We register event handlers from the list.
            { #events }

            // We inform about supported features.
            samp::interlayer::supports()
        }

        // === SERVER COLLABORATION PLUGIN (MVP): ===

        // 1) OnGameModeInit
        #[no_mangle]
        pub extern "system" fn OnGameModeInit() -> i32 {
            samp::events::call_gamemode_init()
        }

        // 2) OnPlayerConnect
        #[no_mangle]
        pub extern "system" fn OnPlayerConnect(player_id: i32) -> i32 {
            samp::events::call_player_connect(player_id)
        }

        #[no_mangle]
        pub extern "system" fn ProcessTick() {
            samp::interlayer::process_tick();
        }
    };

    generated.into()
}
