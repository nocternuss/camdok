//! Loads icons on a background thread, as the dock loads its own: what was
//! saved last time at once, and once all are there, whatever has changed.

use std::collections::{HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use camdok_shell::icon_cache::{AppVisual, IconCache};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Icons are requested at this size and scaled down when drawn, which stays
/// sharp up to 200% display scaling.
const ICON_PIXELS: u32 = 64;
/// What Windows gives without a frame for an app that has only a small icon.
const SMALL_PIXELS: u32 = 48;

/// Saved icons are checked once nothing has been asked for this long, so that
/// it never slows the launcher's opening.
const SETTLED: Duration = Duration::from_millis(1500);
const BETWEEN: Duration = Duration::from_millis(5);

pub struct Icon {
    pub width: u32,
    pub height: u32,
    /// Top-down, premultiplied BGRA.
    pub pixels: Vec<u8>,
}

/// Whether this is a small icon set in the thin square Windows draws for apps
/// that have no larger one.
fn framed(width: u32, height: u32, pixels: &[u8]) -> bool {
    if width < 64 || width != height {
        return false;
    }
    let drawn = |x: u32, y: u32| pixels[((y * width + x) * 4 + 3) as usize] > 8;
    // Nothing between the frame and the middle.
    let ring = width / 6;
    let empty = (ring..width - ring).all(|i| {
        !drawn(i, ring)
            && !drawn(i, width - 1 - ring)
            && !drawn(ring, i)
            && !drawn(width - 1 - ring, i)
    });
    // Something along all four sides.
    let edge = |side: u32| {
        let hits = (width / 4..width * 3 / 4)
            .filter(|&i| {
                (0..4).any(|d| match side {
                    0 => drawn(i, d),
                    1 => drawn(i, width - 1 - d),
                    2 => drawn(d, i),
                    _ => drawn(width - 1 - d, i),
                })
            })
            .count();
        hits as u32 * 10 >= width / 2 * 9
    };
    empty && (0..4).all(edge)
}

pub struct Loaded {
    pub target: String,
    pub icon: Option<Icon>,
}

/// Starts the loader. Send it targets; after each one it queues a `Loaded` and
/// posts `message` to `window`.
pub fn spawn(window: HWND, message: u32) -> (Sender<String>, Receiver<Loaded>) {
    let (requests, incoming) = channel::<String>();
    let (outgoing, results) = channel();
    let window = window.0 as isize;
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let cache = IconCache::default();
        // Shown as saved, each with a mark of what that was.
        let mut unchecked: VecDeque<(String, u64)> = VecDeque::new();
        // Asked for again, they are not checked a second time.
        let mut checked = HashSet::new();
        let trusted = std::env::args_os().any(|argument| argument == crate::RENEWED);
        let mut patience = SETTLED;
        loop {
            let asked = if unchecked.is_empty() {
                incoming.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                incoming.recv_timeout(patience)
            };
            let (target, icon) = match asked {
                Ok(target) => {
                    patience = SETTLED;
                    let icon = match load(&cache, &target, true) {
                        Some(icon) => {
                            if !trusted && checked.insert(target.clone()) {
                                unchecked.push_back((target.clone(), mark(&icon)));
                            }
                            Some(icon)
                        }
                        None => load(&cache, &target, false),
                    };
                    (target, icon)
                }
                Err(RecvTimeoutError::Timeout) => {
                    patience = BETWEEN;
                    let Some((target, before)) = unchecked.pop_front() else {
                        continue;
                    };
                    match load(&cache, &target, false) {
                        Some(icon) if mark(&icon) != before => (target, Some(icon)),
                        _ => continue,
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if outgoing.send(Loaded { target, icon }).is_err() {
                break;
            }
            unsafe {
                let _ = PostMessageW(Some(HWND(window as *mut _)), message, WPARAM(0), LPARAM(0));
            }
        }
    });
    (requests, results)
}

fn mark(icon: &Icon) -> u64 {
    let mut hasher = DefaultHasher::new();
    icon.pixels.hash(&mut hasher);
    hasher.finish()
}

/// The icon for `key`; with `saved`, only as it was kept on disk.
fn load(cache: &IconCache, key: &str, saved: bool) -> Option<Icon> {
    // The launcher draws its icons larger.
    let (target, pixels) = match key.strip_prefix(crate::launchpad::LARGE) {
        Some(target) => (target, 2 * ICON_PIXELS),
        None => (key, ICON_PIXELS),
    };
    let read = |pixels| -> Option<AppVisual> {
        if saved {
            cache.stored(target, "", pixels)
        } else {
            cache.get(target, pixels).ok()
        }
    };
    let mut image = read(pixels)?.icon;
    if framed(image.width, image.height, &image.bgra) {
        image = read(SMALL_PIXELS)?.icon;
    }
    Some(Icon {
        width: image.width,
        height: image.height,
        pixels: image.bgra,
    })
}
