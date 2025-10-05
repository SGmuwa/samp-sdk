//! Runtime support for subscribing and dispatching public functions (events) from SA-MP.
//
// MVP: Only two callbacks are supported—OnGameModeInit and OnPlayerConnect.
// However, the registry and API have been made generalized: other subscribers (including third-party libraries)
// can be added without changing the plugin code.

use std::collections::HashMap;
use std::ffi::CStr;
use std::sync::{Mutex, Once};

use crate::amx::{Amx, AmxIdent};
use crate::runtime::Runtime;
use samp_sdk::raw::types::AMX;

// Event handler function type: receives a reference to Amx and a raw pointer to params.
type EventThunk = fn(&Amx, *mut i32) -> i32;

static INIT: Once = Once::new();
static mut REGISTRY: Option<Mutex<HashMap<&'static str, EventThunk>>> = None;

fn registry() -> &'static Mutex<HashMap<&'static str, EventThunk>> {
    INIT.call_once(|| {
        unsafe { REGISTRY = Some(Mutex::new(HashMap::new())); }
    });
    unsafe { REGISTRY.as_ref().unwrap() }
}

/// Registers an event handler by name (called from #[event] generation)
pub fn register_event(name: &'static str, thunk: EventThunk) {
    let mut map = registry().lock().unwrap();
    map.insert(name, thunk);
}

/// Called from the exported `OnPublicCall` (see samp-codegen/src/plugin.rs)
pub fn on_public_call(
    amx_ptr: *mut AMX,
    name: *const i8,
    params: *mut i32,
    retval: *mut i32,
) -> i32 {
    // Public name
    let name = unsafe { CStr::from_ptr(name) }.to_string_lossy();
    // For debugging
    println!("[samp-rs][DEBUG] OnPublicCall: {}", name);

    // We extract the &Amx of this script from Runtime (it is placed there in AmxLoad)
    let amx_ref = match crate::amx::get(AmxIdent::from(amx_ptr)) {
        Some(a) => a,
        None => {
            // If for some reason you didn't find it, we'll try to build it from the export table.
            let rt = Runtime::get();
            let amx = Amx::new(amx_ptr, rt.amx_exports());
            // We don't put it in Runtime, we just pass a temporary wrapper (a rare case).
            return dispatch_with_amx(&amx, &name, params, retval);
        }
    };

    dispatch_with_amx(amx_ref, &name, params, retval)
}

fn dispatch_with_amx(amx: &Amx, name: &str, params: *mut i32, retval: *mut i32) -> i32 {
    let thunk = {
        let map = registry().lock().unwrap();
        // MVP: We expect an exact match of the public name
        map.get(name).cloned()
    };

    if let Some(handler) = thunk {
        let result = handler(amx, params);
        unsafe {
            if !retval.is_null() {
                *retval = result;
            }
        }
    }
    // by default we do not block the chain (0 - block, 1 - continue)
    1
}
