//! Runtime registry and dispatcher for Pawn public callbacks (SA-MP events).

use std::collections::HashMap;
use std::ffi::CStr;
use std::os::raw::c_char;

use samp_sdk::raw::types::AMX;

/// Event handler signature used by generated glue.
/// Handler must set `*retval` if it returns a meaningful value for Pawn.
pub type EventHandler = extern "C" fn(amx: *mut AMX, params: *mut i32, retval: *mut i32) -> i32;

// Very small/global registry; SA-MP is effectively single-threaded in practice.
static mut REGISTRY: Option<HashMap<&'static str, Vec<EventHandler>>> = None;

#[inline]
fn registry_mut() -> &'static mut HashMap<&'static str, Vec<EventHandler>> {
    unsafe {
        if REGISTRY.is_none() {
            REGISTRY = Some(HashMap::new());
        }
        REGISTRY.as_mut().unwrap()
    }
}

/// Register an event handler for a given Pawn public name.
/// Multiple handlers per public are allowed (will be called in registration order).
pub fn register(name: &'static str, handler: EventHandler) {
    let reg = registry_mut();
    reg.entry(name).or_default().push(handler);
}

/// Exported dispatcher entry from the plugin (called by SA-MP).
/// The codegen generates the actual `OnPublicCall` export and forwards here.
pub fn on_public_call(amx: *mut AMX, name: *const c_char, params: *mut i32, retval: *mut i32) -> i32 {
    // Safety: SA-MP passes valid null-terminated ASCII/UTF-8-ish names.
    let name = if name.is_null() {
        return 1;
    } else {
        unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned()
    };

    // Fast path: lookup and call all handlers; if none registered – do nothing.
    let maybe_handlers = unsafe { REGISTRY.as_ref() }
        .and_then(|m| m.get(name.as_str()))
        .cloned();

    if let Some(handlers) = maybe_handlers {
        for handler in handlers {
            // Each handler may parse params and set *retval as needed.
            let _ = handler(amx, params, retval);
        }
    }

    // Always continue callback chain (don't block Pawn/filter scripts).
    1
}
