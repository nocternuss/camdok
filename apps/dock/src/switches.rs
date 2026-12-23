//! What the notch's controls tab switches. A monitor takes tens of
//! milliseconds to say how bright it is, so all of it is read and changed on
//! a thread that lives only while the tab is open.

use std::sync::{
    Mutex, PoisonError,
    mpsc::{Receiver, Sender, channel},
};

use camdok_shell::{
    audio_devices::{self, Flow},
    power_mode::{self, PowerMode},
    switches::{self, Backlight},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
    UI::WindowsAndMessaging::PostMessageW,
};

/// `None` is what this PC does not have, or Windows does not let us change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub brightness: Option<u8>,
    pub night_light: Option<bool>,
    pub do_not_disturb: Option<bool>,
    pub microphone_muted: Option<bool>,
    /// Names of the devices in use.
    pub output: Option<String>,
    pub input: Option<String>,
    /// The inner one is `None` while battery saver has taken over.
    pub power: Option<Option<PowerMode>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    NightLight,
    DoNotDisturb,
    Microphone,
    /// On to the next speaker or microphone.
    NextOutput,
    NextInput,
    Power(PowerMode),
}

enum Ask {
    Brightness(u8),
    Turn(Switch),
}

struct Session {
    /// The bar whose tab is open.
    owner: isize,
    asks: Sender<Ask>,
    number: u64,
    state: Option<State>,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn session() -> std::sync::MutexGuard<'static, Option<Session>> {
    SESSION.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The tab opened on the bar `owner`; `message` goes to it on every change.
pub fn open(owner: HWND, message: u32) {
    let owner = owner.0 as isize;
    let mut current = session();
    if current.as_ref().is_some_and(|open| open.owner == owner) {
        return;
    }
    static NUMBERS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let number = NUMBERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (asks, incoming) = channel();
    let started = std::thread::Builder::new()
        .name("camdok-switches".into())
        .spawn(move || work(number, owner, message, &incoming));
    *current = started.is_ok().then_some(Session {
        owner,
        asks,
        number,
        state: None,
    });
}

/// The tab closed on `owner`. The thread ends once it runs out of work.
pub fn close(owner: HWND) {
    let mut current = session();
    if current
        .as_ref()
        .is_some_and(|open| open.owner == owner.0 as isize)
    {
        *current = None;
    }
}

/// `None` until the first reading is there.
pub fn state() -> Option<State> {
    session().as_ref().and_then(|open| open.state.clone())
}

pub fn set_brightness(percent: u8) {
    if let Some(open) = session().as_mut() {
        if let Some(state) = &mut open.state {
            state.brightness = Some(percent);
        }
        let _ = open.asks.send(Ask::Brightness(percent));
    }
}

pub fn turn(switch: Switch) {
    if let Some(open) = session().as_ref() {
        let _ = open.asks.send(Ask::Turn(switch));
    }
}

fn work(number: u64, owner: isize, message: u32, incoming: &Receiver<Ask>) {
    // SAFETY: COM for this thread, given back below.
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    // What answers at once shows first, the monitor after it.
    let mut known = read(None);
    publish(number, owner, message, &known);
    let light = Backlight::open();
    known.brightness = light.as_ref().and_then(Backlight::percent);
    publish(number, owner, message, &known);
    while let Ok(first) = incoming.recv() {
        let mut brightness = None;
        for ask in std::iter::once(first).chain(incoming.try_iter()) {
            match ask {
                // Only where the slider is now matters, not its way there.
                Ask::Brightness(percent) => brightness = Some(percent),
                Ask::Turn(switch) => change(switch, &known),
            }
        }
        if let (Some(percent), Some(light)) = (brightness, &light)
            && light.set(percent)
        {
            known.brightness = Some(percent);
        }
        known = read(known.brightness);
        publish(number, owner, message, &known);
    }
    drop(light);
    if com {
        // SAFETY: Balances the call above.
        unsafe { CoUninitialize() };
    }
}

fn read(brightness: Option<u8>) -> State {
    let used = |flow| {
        audio_devices::devices(flow)
            .into_iter()
            .find(|device| device.default)
            .map(|device| device.name)
    };
    State {
        brightness,
        night_light: switches::night_light(),
        do_not_disturb: switches::do_not_disturb(),
        microphone_muted: audio_devices::muted(Flow::Input),
        output: used(Flow::Output),
        input: used(Flow::Input),
        power: power_mode::current(),
    }
}

fn change(switch: Switch, known: &State) {
    let done = match switch {
        Switch::NightLight => {
            switches::set_night_light(!known.night_light.unwrap_or_default())
        }
        Switch::DoNotDisturb => {
            switches::set_do_not_disturb(!known.do_not_disturb.unwrap_or_default())
        }
        Switch::Microphone => {
            let muted = audio_devices::muted(Flow::Input).unwrap_or_default();
            audio_devices::set_muted(Flow::Input, !muted).is_ok()
        }
        Switch::NextOutput => next_device(Flow::Output),
        Switch::NextInput => next_device(Flow::Input),
        Switch::Power(mode) => power_mode::set(mode),
    };
    if !done {
        camdok_shell::log::line(&format!("çentik: {switch:?} değiştirilemedi"));
    }
}

fn next_device(flow: Flow) -> bool {
    let devices = audio_devices::devices(flow);
    if devices.len() < 2 {
        return true;
    }
    let used = devices.iter().position(|device| device.default);
    let next = used.map_or(0, |at| (at + 1) % devices.len());
    audio_devices::set_default(&devices[next].id).is_ok()
}

fn publish(number: u64, owner: isize, message: u32, state: &State) {
    let mut current = session();
    let Some(open) = current.as_mut().filter(|open| open.number == number) else {
        return;
    };
    open.state = Some(state.clone());
    drop(current);
    // SAFETY: Posting to the bar, which may be gone.
    unsafe {
        let _ = PostMessageW(
            Some(HWND(owner as *mut _)),
            message,
            WPARAM(0),
            LPARAM(0),
        );
    }
}
