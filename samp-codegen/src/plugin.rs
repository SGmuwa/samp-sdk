use proc_macro::TokenStream;
use quote::quote;

use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{bracketed, parse_macro_input, Block, Ident, Path, Result, Stmt, Token};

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

        while input.peek(Ident) {
            let ident: Ident = input.parse()?;
            if ident == "natives" {
                let _: Token![:] = input.parse()?;
                let content;
                let _ = bracketed!(content in input);
                natives_list = Some(content.parse_terminated(Path::parse)?);
                let _: Option<Token![,]> = input.parse()?;
            } else if ident == "events" {
                let _: Token![:] = input.parse()?;
                let content;
                let _ = bracketed!(content in input);
                events_list = Some(content.parse_terminated(Path::parse)?);
                let _: Option<Token![,]> = input.parse()?;
            } else {
                return Err(syn::Error::new(ident.span(), "Expected `natives` or `events` section"));
            }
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
            quote!(#path(),)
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
        pub extern "system" fn OnPublicCall(
            amx: *mut samp::raw::types::AMX,
            name: *const i8,
            params: *mut i32,
            retval: *mut i32
        ) -> i32 {
            println!("OnPublicCall");
            samp::events::on_public_call(name, amx, params, retval)
        }

        #[no_mangle]
        pub extern "system" fn OnPublicCall2(
            amx: *mut samp::raw::types::AMX,
            name: *const i8,
            params: *mut i32,
            retval: *mut i32,
            stop: *mut bool
        ) -> i32 {
            println!("OnPublicCall2");
            samp::events::on_public_call2(name, amx, params, retval, stop)
        }

        #[no_mangle]
        pub extern "system" fn Supports() -> u32 {
            let constructor = || {
                #(#block)*
            };

            samp::plugin::initialize(constructor);

            let events = vec![#events];
            samp::events::register(events);

            samp::interlayer::supports()
        }

        #[no_mangle]
        pub extern "system" fn ProcessTick() {
            samp::interlayer::process_tick();
        }
    };

    generated.into()
}
