//! Discord's "Mute" and "Deafen" tasks. Its client still has them in its jump
//! list, but started with one it only comes to the front. Its shortcuts for the
//! same do work, in its own window: it comes forward for a moment, gets the
//! keys, and what was in front before returns.

use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput,
    VIRTUAL_KEY, VK_CONTROL, VK_D, VK_M, VK_SHIFT,
};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, SW_RESTORE, SW_SHOWMINNOACTIVE, SetForegroundWindow, ShowWindowAsync,
};
use windows::core::BOOL;

use crate::{tracker, winkey};

/// How often, and how many times, to look whether Discord is in front.
const LOOK: Duration = Duration::from_millis(50);
const LOOKS: usize = 20;
/// Its window has to have the keys before another one comes to the front.
const TAKEN: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    Mute,
    Deafen,
}

impl Toggle {
    /// What a task started with `arguments` is for.
    pub fn of(arguments: &str) -> Option<Self> {
        let mut words = arguments.split_whitespace();
        words.find(|word| *word == "--jump-task")?;
        match words.next()? {
            "mute" => Some(Self::Mute),
            "deafen" => Some(Self::Deafen),
            _ => None,
        }
    }

    fn key(self) -> VIRTUAL_KEY {
        match self {
            Self::Mute => VK_M,
            Self::Deafen => VK_D,
        }
    }
}

/// Presses the shortcut in the window of the Discord that `launcher` starts.
/// `false` if it shows none or does not come forward.
pub fn press(toggle: Toggle, launcher: &str) -> bool {
    let Some(window) = window_of(launcher) else {
        return false;
    };
    // SAFETY: Queries and requests on windows by handle, fine on dead ones.
    unsafe {
        let before = GetForegroundWindow();
        let minimized = IsIconic(window).as_bool();
        if minimized {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        if !bring_forward(window) {
            return false;
        }
        // Its window takes a moment to notice that it has the keyboard.
        sleep(LOOK);
        let sent = send(toggle.key());
        if before == window {
            return sent;
        }
        sleep(TAKEN);
        if minimized {
            let _ = ShowWindowAsync(window, SW_SHOWMINNOACTIVE);
        }
        // Unless the user has gone elsewhere in the meantime.
        if !before.is_invalid() && (minimized || GetForegroundWindow() == window) {
            let _ = SetForegroundWindow(before);
        }
        sent
    }
}

fn bring_forward(window: HWND) -> bool {
    for _ in 0..LOOKS {
        // SAFETY: As in `press`.
        unsafe {
            if GetForegroundWindow() == window && !IsIconic(window).as_bool() {
                return true;
            }
            winkey::touch();
            // Sharing the front window's input is what Windows always lets
            // change the front, with or without a click passed on to us.
            let front = GetWindowThreadProcessId(GetForegroundWindow(), None);
            let own = GetCurrentThreadId();
            let shared = front != 0 && AttachThreadInput(own, front, true).as_bool();
            let _ = BringWindowToTop(window);
            let _ = SetForegroundWindow(window);
            if shared {
                let _ = AttachThreadInput(own, front, false);
            }
        }
        sleep(LOOK);
    }
    false
}

fn send(key: VIRTUAL_KEY) -> bool {
    let stroke = |key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| {
        let mut input = winkey::stroke(key, flags);
        // SAFETY: Looks a key up in the layout; the input is a keyboard's.
        unsafe {
            input.Anonymous.ki.wScan = MapVirtualKeyW(u32::from(key.0), MAPVK_VK_TO_VSC) as u16;
        }
        input
    };
    let down = KEYBD_EVENT_FLAGS(0);
    let inputs = [
        stroke(VK_CONTROL, down),
        stroke(VK_SHIFT, down),
        stroke(key, down),
        stroke(key, KEYEVENTF_KEYUP),
        stroke(VK_SHIFT, KEYEVENTF_KEYUP),
        stroke(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    // SAFETY: A slice of complete inputs and the size of one.
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) == inputs.len() as u32 }
}

/// The task starts a launcher; the program it runs is in a folder beside it.
fn started_by(image: &str, launcher: &str) -> bool {
    let (image, launcher) = (image.to_lowercase(), launcher.to_lowercase());
    let (image, launcher) = (Path::new(&image), Path::new(&launcher));
    image.file_name().is_some()
        && image.file_name() == launcher.file_name()
        && launcher.parent().is_some_and(|folder| image.starts_with(folder))
}

fn window_of(launcher: &str) -> Option<HWND> {
    struct Search<'a> {
        launcher: &'a str,
        found: Option<HWND>,
    }
    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `search` is the one below, alive through the enumeration.
        let search = unsafe { &mut *(search.0 as *mut Search) };
        let mut pid = 0;
        // SAFETY: Read-only queries.
        let shows = unsafe {
            GetWindowThreadProcessId(window, Some(&mut pid));
            IsWindowVisible(window).as_bool() && GetWindowTextLengthW(window) > 0
        };
        if shows
            && tracker::process_image(pid).is_some_and(|image| started_by(&image, search.launcher))
        {
            search.found = Some(window);
        }
        search.found.is_none().into()
    }
    let mut search = Search {
        launcher,
        found: None,
    };
    // SAFETY: The callback only uses `search`, which outlives the call. It
    // reports an error when stopped early, which is not one here.
    unsafe {
        let _ = EnumWindows(Some(look), LPARAM(&raw mut search as isize));
    }
    search.found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_voice_tasks_are_taken() {
        assert_eq!(Toggle::of("--jump-task mute"), Some(Toggle::Mute));
        assert_eq!(Toggle::of("--flag --jump-task  deafen"), Some(Toggle::Deafen));
        assert_eq!(Toggle::of("--jump-task settings"), None);
        assert_eq!(Toggle::of("--jump-task"), None);
        assert_eq!(Toggle::of("mute"), None);
    }

    #[test]
    fn the_running_program_belongs_to_its_launcher() {
        let launcher = r"C:\Apps\Discord\Discord.exe";
        assert!(started_by(r"c:\apps\discord\phoenix-2.0\Discord.exe", launcher));
        assert!(started_by(launcher, launcher));
        assert!(!started_by(r"C:\Apps\DiscordPTB\app-1\Discord.exe", launcher));
        assert!(!started_by(r"C:\Apps\Discord\app-1\Update.exe", launcher));
    }
}
