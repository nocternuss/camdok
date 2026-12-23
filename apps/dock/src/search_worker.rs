//! The search window runs in a process of its own (`camdok.exe
//! --search-worker`), which the dock starts while search is on. It exits by
//! itself when the dock does.

use std::{
    env, process,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

use camdok_shell::{launcher, search_link};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

/// The setting in effect, for the menu bar's button.
static ENABLED: AtomicBool = AtomicBool::new(false);
/// Only runs while its window is open (`SearchConfig::on_demand`).
static ON_DEMAND: AtomicBool = AtomicBool::new(false);

/// Starts the search process as the dock starts, if search is on. A previous
/// dock's process may still be closing; the new one waits for it.
pub fn launch(enabled: bool, on_demand: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
    ON_DEMAND.store(on_demand, Ordering::Relaxed);
    if enabled && !on_demand {
        start(false);
    }
}

/// Starts, updates or closes the search process after the settings change.
/// Never waits for it.
pub fn sync(enabled: bool, on_demand: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
    ON_DEMAND.store(on_demand, Ordering::Relaxed);
    if !enabled || on_demand {
        search_link::quit();
    } else if search_link::is_running() {
        search_link::reload();
    } else {
        start(false);
    }
}

/// The dock's Start button while Launchpad takes Start's place.
pub fn open_launchpad() {
    if !search_link::show_launchpad() {
        // Not running: on demand, or it stopped by itself.
        start(true);
    }
}

/// The menu bar's search button: the search window, or Windows Search while
/// ours is off or not running.
pub fn open() {
    let enabled = ENABLED.load(Ordering::Relaxed);
    if enabled && search_link::show() {
        return;
    }
    if enabled && ON_DEMAND.load(Ordering::Relaxed) {
        start(true);
        return;
    }
    launcher::open_search();
    // If it stopped by itself, have it ready for next time.
    if enabled {
        start(false);
    }
}

fn start(open: bool) {
    // A second copy started meanwhile leaves the first in charge.
    let started = env::current_exe().and_then(|exe| {
        Command::new(exe)
            .args([camdok_search::FLAG, &process::id().to_string()])
            .args(open.then_some(camdok_search::OPEN))
            .spawn()
    });
    match started {
        // SAFETY: Passes on the right to come forward that the click gave us.
        Ok(child) => unsafe {
            let _ = AllowSetForegroundWindow(child.id());
        },
        Err(error) => {
            camdok_shell::log::line(&format!("no se pudo iniciar la búsqueda: {error}"));
        }
    }
}
