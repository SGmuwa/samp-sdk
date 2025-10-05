//! Event runtime: registration + dispatch for plugin callbacks.

use crate::amx::Amx;
use crate::runtime::Runtime;

// Store the fn pointers. No blocking - SA:MP is single threaded.
static mut ON_GAME_MODE_INIT: Option<fn(&Amx) -> i32> = None;
static mut ON_PLAYER_CONNECT: Option<fn(&Amx, i32) -> i32> = None;

/// Called from generated reg functions #[event(name="OnGameModeInit")]
#[doc(hidden)]
pub unsafe fn set_on_game_mode_init(f: fn(&Amx) -> i32) {
    ON_GAME_MODE_INIT = Some(f);
}

/// Called from generated reg functions #[event(name="OnPlayerConnect")]
#[doc(hidden)]
pub unsafe fn set_on_player_connect(f: fn(&Amx, i32) -> i32) {
    ON_PLAYER_CONNECT = Some(f);
}

// Auxiliary: we take any loaded AMX.
// This is sufficient for MVP; later, we can differentiate between GM and FS.
fn pick_any_amx() -> Option<&'static Amx> {
    let rt = Runtime::get();
    rt.amx_list().values().next()
}

// ==== INPUTS FROM EXPORTED C FUNCTIONS ====

pub fn call_gamemode_init() -> i32 {
    let amx = match pick_any_amx() {
        Some(a) => a,
        None => return 1, // нет AMX — не блокируем цепочку
    };
    unsafe {
        match ON_GAME_MODE_INIT {
            Some(f) => f(amx),
            None => 1,
        }
    }
}

pub fn call_player_connect(player_id: i32) -> i32 {
    let amx = match pick_any_amx() {
        Some(a) => a,
        None => return 1,
    };
    unsafe {
        match ON_PLAYER_CONNECT {
            Some(f) => f(amx, player_id),
            None => 1,
        }
    }
}
