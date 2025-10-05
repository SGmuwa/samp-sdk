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
                let evt_name: LitStr = input.parse()?;
                name = evt_name.value();
            } else {
                return Err(Error::new(
                    ident.span(),
                    "Unexpected argument name. Currently supports only \"name\".",
                ));
            }

            let _: Option<Token![,]> = input.parse()?;
        }

        if name.is_empty() {
            return Err(Error::new(proc_macro2::Span::call_site(), "event name must be provided"));
        }

        Ok(EventName { name })
    }
}

// Создает обертку для callback'а и функцию-регистратор.
// Требования к исходной функции: метод вида
//   fn on_xxx(&self, amx: &Amx, <args...>) -> AmxResult<i32>
pub fn create_event(args: TokenStream, input: TokenStream) -> TokenStream {
    let event = parse_macro_input!(args as EventName);
    let origin_fn = parse_macro_input!(input as ItemFn);

    let vis = &origin_fn.vis;
    let origin_name = &origin_fn.ident;
    let event_wrapper = prepend(&origin_fn.ident, EVENT_PREFIX);
    let reg_name = prepend(&origin_fn.ident, REG_EVENT_PREFIX);

    let amx_event_name = &event.name;

    // Пропускаем первые два параметра (self, &Amx) и собираем идентификаторы остальных
    let fn_input_idents = origin_fn
        .decl
        .inputs
        .iter()
        .skip(2)
        .map(|arg| match arg {
            FnArg::Captured(capt) => {
                let pat = &capt.pat;
                if let Pat::Ident(pat_ident) = pat {
                    let ident = &pat_ident.ident;
                    Some(quote_spanned!(capt.span()=> #ident))
                } else {
                    None
                }
            }
            _ => None,
        })
        .flatten()
        .collect::<Vec<_>>();

    // Генерация извлечения аргументов из AMX (Args::next())
    let args_parsing: proc_macro2::TokenStream = if !fn_input_idents.is_empty() {
        origin_fn
            .decl
            .inputs
            .iter()
            .skip(2)
            .map(|arg| match arg {
                FnArg::Captured(capt) => {
                    let pat = &capt.pat;
                    if let Pat::Ident(pat_ident) = pat {
                        let ident = &pat_ident.ident;
                        Some(quote_spanned! {capt.span()=>
                            let #ident = match args.next() {
                                Some(#ident) => #ident,
                                None => {
                                    // не удалось распарсить — выставим возврат 0 и продолжим цепочку
                                    unsafe { if !retval.is_null() { *retval = 0; } }
                                    return 1;
                                }
                            };
                        })
                    } else { None }
                }
                _ => None,
            })
            .flatten()
            .collect()
    } else {
        proc_macro2::TokenStream::new()
    };

    // Вызов исходного метода плагина
    let call_origin = quote!(plugin.as_ref().#origin_name(amx, #(#fn_input_idents),*));

    // Обертка, вызываемая из диспетчера OnPublicCall
    let wrapper_generated = quote! {
        #vis fn #event_wrapper(
            amx_ptr: *mut samp::raw::types::AMX,
            params: *mut i32,
            retval: *mut i32
        ) -> i32 {
            let amx_ident = samp::amx::AmxIdent::from(amx_ptr);

            let amx = match samp::amx::get(amx_ident) {
                Some(amx) => amx,
                None => {
                    // Совместимость с случаями, когда Amx еще не занесен (например, GDK)
                    samp::amx::add(amx_ptr);
                    samp::amx::get(amx_ident).unwrap()
                }
            };

            let mut args = samp::args::Args::new(amx, params);
            let plugin = samp::plugin::get::<Self>();

            #args_parsing

            unsafe {
                match #call_origin {
                    Ok(ret) => {
                        if !retval.is_null() { *retval = samp::plugin::convert_return_value(ret); }
                        1
                    }
                    Err(err) => {
                        println!("error: {}", err);
                        if !retval.is_null() { *retval = 0; }
                        1
                    }
                }
            }
        }
    };

    // Регистратор: возвращает (имя callback'а, функция-обработчик)
    let reg_generated = quote! {
        #vis fn #reg_name() -> (&'static str, samp::events::EventCallback) {
            (#amx_event_name, Self::#event_wrapper)
        }
    };

    let generated = quote! {
        #origin_fn
        #reg_generated
        #wrapper_generated
    };

    generated.into()
}

fn prepend(ident: &Ident, prefix: &str) -> Ident {
    Ident::new(&format!("{}{}", prefix, ident), ident.span())
}
