//! Red, yellow and green buttons for the window in front.
//!
//! Windows has no way to restyle another app's caption buttons, so the app's own
//! title bar is drawn on over them (see `plate`) with one small window of ours
//! on top, which passes the clicks on. Nothing is injected into the app. It only
//! follows the front window: the others keep their own buttons until they come
//! forward. So does an app that does not tell where its buttons are.

mod plate;

use std::cell::RefCell;

use anyhow::Result;
use camdok_shell::{launcher, sample, system, tracker};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::{
            Dwm::{DWMWA_CAPTION_BUTTON_BOUNDS, DwmGetWindowAttribute},
            Gdi::{
                AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
                CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
                GetDC, ReleaseDC, SelectObject,
            },
        },
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentProcessId},
        UI::{
            Controls::WM_MOUSELEAVE,
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
                ReleaseCapture, SendInput, SetCapture, TME_LEAVE, TRACKMOUSEEVENT,
                TrackMouseEvent, VK_F11,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_STYLE, GetClassNameW, GetCursorPos, GetWindowLongW,
                GetWindowRect, GetWindowThreadProcessId, HTCLOSE, HTHELP, HTMAXBUTTON, HTMINBUTTON, HWND_TOPMOST, IDC_ARROW, IsIconic,
                IsWindowVisible, IsZoomed, KillTimer, LoadCursorW, MA_NOACTIVATE, PostMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
                RegisterClassW, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SW_HIDE, SW_MINIMIZE,
                SW_SHOWNOACTIVATE, ShowWindowAsync, WM_CLOSE, SWP_NOACTIVATE, SWP_NOSIZE, SetTimer, SetWindowPos, ShowWindow,
                ULW_ALPHA, UpdateLayeredWindow, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
                WM_MOUSEMOVE, WM_NCHITTEST, WM_RBUTTONUP, WM_SYSCOMMAND, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_EX_LAYERED,
                WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
                WS_POPUP, WS_THICKFRAME,
            },
        },
    },
    core::w,
};

use plate::Plate;

const CLASS: windows::core::PCWSTR = w!("CamdokWindowButtons");
const COLUMN_TIMER: usize = 1;
const CORNER_TIMER: usize = 2;
const FULL_TIMER: usize = 3;
/// How often to look whether the pointer is in the corner of a full screen.
const CORNER_MS: u32 = 150;
/// By when an app asked to go full screen has done it.
const FULL_MS: u32 = 700;
/// Apps that go full screen and back with F11. Others use that key for
/// something else (Excel adds a chart sheet), so they are only maximized.
const F11_APPS: [&str; 12] = [
    "brave.exe",
    "chrome.exe",
    "code.exe",
    "cursor.exe",
    "discord.exe",
    "explorer.exe",
    "firefox.exe",
    "msedge.exe",
    "opera.exe",
    "vivaldi.exe",
    "windowsterminal.exe",
    "zed.exe",
];
const WM_NCMOUSELEAVE: u32 = 0x02A2;
/// An app that has just opened or turned a page may still be drawing its title
/// bar, so the empty place in it is looked for again.
const COLUMN_CHECKS: [u32; 3] = [250, 700, 2000];

const RED: [u8; 3] = [255, 95, 87];
const YELLOW: [u8; 3] = [254, 188, 46];
const GREEN: [u8; 3] = [40, 200, 64];
const OFF: [u8; 3] = [98, 98, 102];

const RADIUS: f32 = 6.5;
const STEP: f32 = 21.0;
const MARGIN: f32 = 18.0;
/// Discord and Zed report the usual 146 by 30 to Windows, but their toolkit
/// draws three buttons of 36 in a taller bar, and it answers only for where
/// the pointer is, so it cannot be asked (see `measure`).
const SLIM_CLASS: &str = "Zed::Window";
const SLIM_WIDTH: f32 = 108.0;
const SLIM_HEIGHT: f32 = 33.0;
/// The corners Windows 11 gives a window that is not maximized.
const CORNER: f32 = 8.0;
/// How much of the title bar beside the buttons is searched for an empty place.
const BESIDE: f32 = 40.0;
/// Not quite see-through: Windows lets clicks fall through what is.
const CLEAR: u32 = 0x0100_0000;

thread_local! {
    static BUTTONS: RefCell<Option<Buttons>> = const { RefCell::new(None) };
}

/// Where the buttons go and what they can do.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    window: isize,
    rect: RECT,
    scale: f32,
    /// Close, minimize, maximize. Only close when there is no room for more.
    works: [bool; 3],
    count: usize,
    /// The whole window with its unseen borders, and the part that shows.
    whole: RECT,
    visible: RECT,
    zoomed: bool,
    /// Over a full screen without a title bar, where they only come out for the
    /// pointer.
    full: bool,
    /// The app is full screen, with or without its title bar.
    fills_screen: bool,
    /// Its title bar is that of `SLIM_CLASS`.
    slim: bool,
}

struct Buttons {
    hwnd: HWND,
    plate: Plate,
    spot: Option<Spot>,
    /// The empty place in the title bar, left of the buttons by this much.
    /// None if it is full: the app keeps its own buttons then.
    column: Option<i32>,
    /// The rows where its colour changes.
    changes: Vec<i32>,
    checks: usize,
    hover: bool,
    pressed: Option<usize>,
    /// The last window looked up, and whether to leave it alone.
    skipped: (isize, bool),
    /// Whether that window goes full screen with F11.
    fills: bool,
    /// A window asked to go full screen.
    asked: Option<isize>,
    /// Room of the front window's own buttons, and for which state of it.
    room: Option<(isize, bool, Room)>,
}

/// Width and height of an app's own buttons, from its top right corner.
type Room = (i32, i32);

/// Turns the buttons on or off.
pub fn set_enabled(on: bool) {
    BUTTONS.with_borrow_mut(|buttons| {
        if on == buttons.is_some() {
            return;
        }
        *buttons = None;
        if on {
            match Buttons::create() {
                Ok(created) => *buttons = Some(created),
                Err(error) => {
                    camdok_shell::log::line(&format!("pencere düğmeleri: {error:#}"));
                }
            }
        }
    });
    refresh();
}

/// Moves them to the window in front.
pub fn refresh() {
    with(Buttons::follow_front);
}

/// The card over the front window is gone: its title bar can be seen now.
pub fn uncovered() {
    with(Buttons::check_column);
}

/// `window` moved or changed size.
pub fn moved(window: HWND) {
    if window.0 as isize == tracker::foreground_window() {
        refresh();
    }
}

fn with(action: impl FnOnce(&mut Buttons)) {
    BUTTONS.with(|buttons| {
        // Busy means one of our own calls is on the stack.
        if let Ok(mut buttons) = buttons.try_borrow_mut()
            && let Some(buttons) = buttons.as_mut()
        {
            action(buttons);
        }
    });
}

impl Buttons {
    fn create() -> Result<Self> {
        // SAFETY: A popup of ours on the UI thread, destroyed in Drop.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None)?;
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: CLASS,
                ..Default::default()
            });
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                w!("Camdok"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?
        };
        Ok(Self {
            hwnd,
            plate: Plate::create()?,
            spot: None,
            column: None,
            changes: Vec::new(),
            checks: 0,
            hover: false,
            pressed: None,
            skipped: (0, true),
            fills: false,
            asked: None,
            room: None,
        })
    }

    fn follow_front(&mut self) {
        let front = tracker::foreground_window();
        let mut pid = 0;
        // SAFETY: Read-only query, fine on a dead window.
        unsafe { GetWindowThreadProcessId(HWND(front as *mut _), Some(&mut pid)) };
        // SAFETY: Always succeeds.
        if pid == unsafe { GetCurrentProcessId() } {
            // One of our menus took the focus, the app is still in front.
            return;
        }
        if self.skipped.0 != front {
            self.skipped = (front, leave_alone(pid));
            self.fills = tracker::process_image(pid).is_some_and(|image| has_f11(&image));
        }
        let next = if self.skipped.1 {
            None
        } else {
            spot(front, self.fills, &mut self.room)
        };
        if next == self.spot {
            return;
        }
        let Some(next) = next else {
            self.spot = None;
            self.pressed = None;
            self.hide();
            // SAFETY: Our own window.
            unsafe {
                let _ = KillTimer(Some(self.hwnd), COLUMN_TIMER);
                let _ = KillTimer(Some(self.hwnd), CORNER_TIMER);
            }
            return;
        };
        let size = |rect: RECT| (rect.right - rect.left, rect.bottom - rect.top);
        let same_look = self.spot.is_some_and(|old| {
            (old.window, old.zoomed, old.full, old.scale, old.works, old.count)
                == (next.window, next.zoomed, next.full, next.scale, next.works, next.count)
                && size(old.rect) == size(next.rect)
        });
        self.spot = Some(next);
        if same_look {
            self.show();
            return;
        }
        self.hover = false;
        self.pressed = None;
        if next.full {
            // SAFETY: Our own window and timers.
            unsafe {
                let _ = KillTimer(Some(self.hwnd), COLUMN_TIMER);
                SetTimer(Some(self.hwnd), CORNER_TIMER, CORNER_MS, None);
            }
            self.paint();
            self.show();
            return;
        }
        // SAFETY: Our own window.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), CORNER_TIMER);
        }
        // Until it can be seen, the place right beside the buttons.
        (self.column, self.changes) = find_column(&next).unwrap_or((Some(3), Vec::new()));
        self.checks = 0;
        self.paint();
        self.show();
        // SAFETY: Our own window and timer.
        unsafe {
            SetTimer(Some(self.hwnd), COLUMN_TIMER, COLUMN_CHECKS[0], None);
        }
    }

    /// Puts the title bar over the app's buttons and ours on top of it, or
    /// neither where that cannot be done.
    fn show(&mut self) {
        let Some(spot) = self.spot else { return };
        if spot.full {
            self.plate.hide();
            self.look_for_pointer();
            return;
        }
        let Some(beside) = self.column else {
            self.hide();
            return;
        };
        let (width, height) = (
            spot.rect.right - spot.rect.left,
            spot.rect.bottom - spot.rect.top,
        );
        let (line, radius) = if spot.zoomed {
            (0, 0)
        } else {
            let line = (spot.rect.right - spot.visible.right + spot.scale.round() as i32).max(0);
            (line, (CORNER * spot.scale).round() as i32)
        };
        let look = plate::Look {
            window: spot.window,
            rect: spot.rect,
            whole: spot.whole,
            visible: spot.visible,
            column: spot.rect.left - beside,
            bands: if spot.zoomed {
                plate::full_bands(width, height, &self.changes)
            } else {
                plate::bands(width, height, line, radius)
            },
        };
        // SAFETY: Our own window.
        let shown = unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                spot.rect.left,
                spot.rect.top,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            )
        }
        .map_err(Into::into)
        .and_then(|()| self.plate.show(look, self.hwnd));
        if let Err(error) = shown {
            camdok_shell::log::line(&format!("pencere düğmeleri: {error:#}"));
            self.hide();
            return;
        }
        // SAFETY: Our own window; the message only tells the app that the
        // pointer left. With the pointer on the old buttons when ours come, it
        // would never learn that and keep them lit.
        unsafe {
            if !IsWindowVisible(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                let _ = PostMessageW(
                    Some(HWND(spot.window as *mut _)),
                    WM_NCMOUSELEAVE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    fn hide(&mut self) {
        self.plate.hide();
        // SAFETY: Our own window.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// Over a full screen the buttons are out only with the pointer near them.
    fn look_for_pointer(&self) {
        let Some(spot) = self.spot.filter(|spot| spot.full) else {
            return;
        };
        let mut pointer = POINT::default();
        // SAFETY: Reads the pointer's place; the window is our own.
        unsafe {
            let near = GetCursorPos(&mut pointer).is_ok() && near_corner(&spot, pointer);
            if near != IsWindowVisible(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, if near { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }

    /// Presses F11 for the app, and checks later what came of it.
    fn toggle_full(&mut self, spot: Spot) {
        if tracker::foreground_window() != spot.window {
            return;
        }
        let key = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_F11,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        let keys = [key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)];
        // SAFETY: Two whole key events, and a timer on our own window.
        unsafe {
            SendInput(&keys, size_of::<INPUT>() as i32);
            if !spot.fills_screen {
                self.asked = Some(spot.window);
                SetTimer(Some(self.hwnd), FULL_TIMER, FULL_MS, None);
            }
        }
    }

    /// An app that did not go full screen is at least maximized.
    fn check_full(&mut self) {
        // SAFETY: Our own timer.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), FULL_TIMER);
        }
        let asked = self.asked.take();
        self.follow_front();
        if let Some(spot) = self.spot
            && asked == Some(spot.window)
            && !spot.fills_screen
        {
            toggle_zoom(spot.window);
        }
    }

    fn check_column(&mut self) {
        self.checks += 1;
        // SAFETY: Our own window and timer.
        unsafe {
            match COLUMN_CHECKS.get(self.checks) {
                Some(&wait) => {
                    SetTimer(Some(self.hwnd), COLUMN_TIMER, wait, None);
                }
                None => {
                    let _ = KillTimer(Some(self.hwnd), COLUMN_TIMER);
                }
            }
        }
        if let Some(spot) = self.spot.filter(|spot| !spot.full)
            && let Some((column, changes)) = find_column(&spot)
            // Just as a window grows its thumbnail may still have the old size.
            && (column != self.column || changes != self.changes || !self.plate.shown())
        {
            (self.column, self.changes) = (column, changes);
            self.show();
        }
    }

    fn paint(&self) {
        let Some(spot) = &self.spot else { return };
        let (width, height) = (
            spot.rect.right - spot.rect.left,
            spot.rect.bottom - spot.rect.top,
        );
        let pixels = draw(spot, self.hover);
        if let Err(error) = show_pixels(self.hwnd, spot.rect, width, height, &pixels) {
            camdok_shell::log::line(&format!("pencere düğmeleri: {error:#}"));
        }
    }

    fn set_hover(&mut self, hover: bool) {
        if self.hover != hover {
            self.hover = hover;
            self.paint();
        }
    }

    fn button_at(&self, x: f32, y: f32) -> Option<usize> {
        let spot = self.spot.as_ref()?;
        (0..spot.count).find(|&index| {
            let (cx, cy) = centre(spot, index);
            (x - cx).abs() <= STEP / 2.0 * spot.scale && (y - cy).abs() <= STEP / 2.0 * spot.scale
        })
    }

    fn press(&mut self, index: usize) {
        let Some(spot) = self.spot.filter(|spot| spot.works[index]) else {
            return;
        };
        match index {
            // Without a frame of its own while full screen, Discord may not
            // take the commands of a title bar, so it is asked directly.
            0 if spot.slim => close(spot.window),
            1 if spot.slim => minimize(spot.window),
            0 => command(spot.window, SC_CLOSE),
            1 => command(spot.window, SC_MINIMIZE),
            _ if self.fills && green_fills_screen(&spot) => self.toggle_full(spot),
            _ => toggle_zoom(spot.window),
        }
    }

    /// The right button on the green one only maximizes, as Option does on a Mac.
    fn press_other(&mut self, index: usize) {
        if let Some(spot) = self.spot
            && index == 2
            && spot.works[index]
            && !spot.fills_screen
        {
            toggle_zoom(spot.window);
        }
    }
}

/// Full screen, Discord and Zed look just as they do maximized, but cannot be
/// moved. So green only maximizes them, and still ends a full screen.
fn green_fills_screen(spot: &Spot) -> bool {
    !spot.slim || spot.fills_screen
}

fn close(window: isize) {
    // SAFETY: Posted, so a hung app cannot hold us.
    unsafe {
        let _ = PostMessageW(
            Some(HWND(window as *mut _)),
            WM_CLOSE,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

fn minimize(window: isize) {
    // SAFETY: Does not wait for the app.
    unsafe {
        let _ = ShowWindowAsync(HWND(window as *mut _), SW_MINIMIZE);
    }
}

fn toggle_zoom(window: isize) {
    // SAFETY: Read-only query.
    let zoomed = unsafe { IsZoomed(HWND(window as *mut _)).as_bool() };
    command(window, if zoomed { SC_RESTORE } else { SC_MAXIMIZE });
}

fn command(window: isize, command: u32) {
    // SAFETY: The same message the real buttons send; posted, so a hung app
    // cannot hold us.
    unsafe {
        let _ = PostMessageW(
            Some(HWND(window as *mut _)),
            WM_SYSCOMMAND,
            WPARAM(command as usize),
            LPARAM(0),
        );
    }
}

fn has_f11(image: &str) -> bool {
    let name = image.rsplit(['\\', '/']).next().unwrap_or(image);
    F11_APPS.iter().any(|app| name.eq_ignore_ascii_case(app))
}

/// Whether the app of `window` is full screen by F11, unlike a game.
pub fn fills_by_key(window: isize) -> bool {
    let mut pid = 0;
    // SAFETY: Read-only query, fine on a dead window.
    unsafe { GetWindowThreadProcessId(HWND(window as *mut _), Some(&mut pid)) };
    tracker::process_image(pid).is_some_and(|image| has_f11(&image))
}

fn near_corner(spot: &Spot, pointer: POINT) -> bool {
    let around = (24.0 * spot.scale) as i32;
    (spot.rect.left - around..=spot.rect.right).contains(&pointer.x)
        && (spot.rect.top..spot.rect.bottom + around).contains(&pointer.y)
}

impl Drop for Buttons {
    fn drop(&mut self) {
        // SAFETY: Our own window; its timer goes with it.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Windows does not let us send clicks to a program running as administrator,
/// and our own settings window has no use for them.
fn leave_alone(pid: u32) -> bool {
    (launcher::process_is_elevated(pid) && !launcher::process_is_elevated(std::process::id()))
        || tracker::process_image(pid).is_none_or(|image| {
            image
                .to_ascii_lowercase()
                .ends_with("\\camdok-settings.exe")
        })
}

/// Where the window says its own buttons are, from the top right corner of what
/// shows of it. Browsers report 30 px to Windows and draw 41, and apps that draw
/// their own report nothing, but both have to answer this question right.
fn measure(hwnd: HWND, corner: POINT, scale: f32) -> Option<Room> {
    let at = |left: i32, down: i32| {
        let (x, y) = (corner.x - left, corner.y + down);
        let point = (y as u16 as u32) << 16 | x as u16 as u32;
        let mut answer = 0usize;
        // SAFETY: A read-only question with a time limit, so a hung app
        // cannot hold us.
        let sent = unsafe {
            SendMessageTimeoutW(
                hwnd,
                WM_NCHITTEST,
                WPARAM(0),
                LPARAM(point as i32 as isize),
                SMTO_ABORTIFHUNG,
                40,
                Some(&mut answer),
            )
        };
        if sent.0 == 0 { 0 } else { answer as u32 }
    };
    let px = |dips: f32| (dips * scale) as i32;
    let (inside, middle) = (px(20.0), px(14.0));
    let height = reach(px(12.0), px(64.0), |down| at(inside, down) == HTCLOSE)?;
    let width = reach(inside, px(260.0), |left| {
        matches!(at(left, middle), HTCLOSE | HTMAXBUTTON | HTMINBUTTON | HTHELP)
    })?;
    Some((width, height))
}

/// The first step from `from` on where `inside` stops holding.
fn reach(from: i32, to: i32, inside: impl Fn(i32) -> bool) -> Option<i32> {
    if !inside(from) || inside(to) {
        return None;
    }
    let (mut last, mut first_out) = (from, to);
    while first_out - last > 1 {
        let middle = (last + first_out) / 2;
        if inside(middle) {
            last = middle;
        } else {
            first_out = middle;
        }
    }
    Some(first_out)
}

fn spot(front: isize, fills: bool, room: &mut Option<(isize, bool, Room)>) -> Option<Spot> {
    let hwnd = HWND(front as *mut _);
    if hwnd.is_invalid() || tracker::is_desktop(hwnd) || tracker::is_launcher(hwnd) {
        return None;
    }
    let (mut whole, mut caption) = (RECT::default(), RECT::default());
    // SAFETY: Read-only queries with outputs on the stack.
    let (style, scale) = unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        GetWindowRect(hwnd, &mut whole).ok()?;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_BUTTON_BOUNDS,
            (&raw mut caption).cast(),
            size_of::<RECT>() as u32,
        );
        (
            GetWindowLongW(hwnd, GWL_STYLE) as u32,
            GetDpiForWindow(hwnd).max(96) as f32 / 96.0,
        )
    };
    let has = |flags: u32| style & flags == flags;
    let visible = tracker::visible_rect(front)?;
    let screen = system::monitor_at(POINT {
        x: (visible.left + visible.right) / 2,
        y: (visible.top + visible.bottom) / 2,
    })?
    .screen;
    if tracker::foreground_is_fullscreen(screen) {
        // Never over a game or a video player. Discord and Zed keep their title
        // bar and its buttons even then, so those are covered as ever.
        return fills.then(|| {
            let mut spot = over_full(front, screen, scale);
            if is_slim(hwnd) {
                spot.rect.left = screen.right - (SLIM_WIDTH * scale).round() as i32;
                spot.full = false;
                spot.slim = true;
            }
            spot
        });
    }
    if !has(WS_CAPTION.0) && !has(WS_THICKFRAME.0) {
        return None;
    }
    // SAFETY: Read-only query.
    let zoomed = unsafe { IsZoomed(hwnd).as_bool() };
    let native = caption.right > caption.left && caption.bottom > caption.top;
    let corner = POINT {
        x: visible.right,
        y: visible.top,
    };
    let known = room.filter(|&(window, state, _)| (window, state) == (front, zoomed));
    let slim = is_slim(hwnd);
    let measured = if slim {
        let px = |dips: f32| (dips * scale).round() as i32;
        Some((px(SLIM_WIDTH), px(SLIM_HEIGHT)))
    } else if let Some((_, _, known)) = known {
        Some(known)
    } else {
        let measured = measure(hwnd, corner, scale);
        if let Some(measured) = measured {
            *room = Some((front, zoomed, measured));
        }
        measured
    };
    let reported = (native && !slim).then(|| {
        (
            visible.right - whole.left - caption.left,
            whole.top + caption.bottom - visible.top,
        )
    });
    // It has none, or does not tell: better left alone than half covered.
    let (width, height) = widest(measured, reported)?;
    let rect = RECT {
        left: visible.right - width,
        top: visible.top,
        right: visible.right,
        bottom: visible.top + height,
    };
    let rect = clip(rect, visible)?;
    let width = (rect.right - rect.left) as f32;
    Some(Spot {
        window: front,
        rect,
        scale,
        works: [
            true,
            has(WS_MINIMIZEBOX.0),
            has(WS_MAXIMIZEBOX.0),
        ],
        count: if width >= 90.0 * scale { 3 } else { 1 },
        whole,
        visible,
        zoomed,
        full: false,
        fills_screen: false,
        slim,
    })
}

/// In the top right corner of a full screen.
fn over_full(window: isize, screen: RECT, scale: f32) -> Spot {
    let px = |dips: f32| (dips * scale).round() as i32;
    let rect = RECT {
        left: screen.right - px(2.0 * (MARGIN + STEP)),
        top: screen.top,
        right: screen.right,
        bottom: screen.top + px(SLIM_HEIGHT),
    };
    Spot {
        window,
        rect,
        scale,
        works: [true; 3],
        count: 3,
        whole: screen,
        visible: screen,
        zoomed: true,
        full: true,
        fills_screen: true,
        slim: false,
    }
}

/// Browsers report less to Windows than they draw, and plain windows answer with
/// the sizes of an older Windows, so each is right where the other falls short.
fn widest(measured: Option<Room>, reported: Option<Room>) -> Option<Room> {
    match (measured, reported) {
        (Some(one), Some(other)) => Some((one.0.max(other.0), one.1.max(other.1))),
        (one, other) => one.or(other),
    }
}

fn is_slim(hwnd: HWND) -> bool {
    let mut name = [0; 32];
    // SAFETY: Writes at most the buffer's length.
    let length = unsafe { GetClassNameW(hwnd, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize]) == SLIM_CLASS
}

fn clip(rect: RECT, to: RECT) -> Option<RECT> {
    let rect = RECT {
        left: rect.left.max(to.left),
        top: rect.top.max(to.top),
        right: rect.right.min(to.right),
        bottom: rect.bottom.min(to.bottom),
    };
    (rect.right - rect.left >= 16 && rect.bottom - rect.top >= 16).then_some(rect)
}

/// The empty place in the title bar, by how far left of the buttons it is. The
/// inner None means there is none, the outer one that it cannot be seen now.
/// Then the rows where it changes colour.
fn find_column(spot: &Spot) -> Option<(Option<i32>, Vec<i32>)> {
    if crate::launch_card::flying() {
        return None;
    }
    let width = (BESIDE * spot.scale) as i32;
    let height = spot.rect.bottom - spot.rect.top;
    let column = sample::empty_column(spot.rect.left - width - 1, spot.rect.top, width, height)?;
    Some(match column {
        Some((column, changes)) => (Some(width + 1 - column), changes),
        None => (None, Vec::new()),
    })
}

/// Middle of button `index`, red first.
fn centre(spot: &Spot, index: usize) -> (f32, f32) {
    let width = (spot.rect.right - spot.rect.left) as f32;
    let height = (spot.rect.bottom - spot.rect.top) as f32;
    let after = (spot.count - 1 - index) as f32;
    (
        width - (MARGIN + after * STEP) * spot.scale,
        (height / 2.0).round(),
    )
}

/// 32-bit pixels, top row first.
fn draw(spot: &Spot, hover: bool) -> Vec<u32> {
    let width = (spot.rect.right - spot.rect.left).max(0) as usize;
    let height = (spot.rect.bottom - spot.rect.top).max(0) as usize;
    // Around the circles the plate below shows, but the clicks stay here.
    let mut pixels = vec![CLEAR; width * height];
    let radius = RADIUS * spot.scale;
    for index in 0..spot.count {
        let colour = if spot.works[index] {
            [RED, YELLOW, GREEN][index]
        } else {
            OFF
        };
        let (cx, cy) = centre(spot, index);
        let reach = radius.ceil() as i32 + 1;
        for y in (cy as i32 - reach).max(0)..(cy as i32 + reach).min(height as i32) {
            for x in (cx as i32 - reach).max(0)..(cx as i32 + reach).min(width as i32) {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let inside = (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
                if inside <= 0.0 {
                    continue;
                }
                let mut ink = colour;
                if hover && spot.works[index] {
                    let mark = (0.65 * spot.scale - mark_distance(index, dx, dy, radius * 0.45)
                        + 0.5)
                        .clamp(0.0, 1.0);
                    ink = mix(ink, ink.map(|part| part / 3), mark);
                }
                pixels[y as usize * width + x as usize] = pack(ink, inside);
            }
        }
    }
    pixels
}

/// How far a point is from the sign in the circle: ×, − or +.
fn mark_distance(index: usize, x: f32, y: f32, arm: f32) -> f32 {
    let bar = |along: f32, across: f32| (along.abs() - arm).max(0.0).hypot(across);
    match index {
        0 => {
            let half = std::f32::consts::FRAC_1_SQRT_2;
            let (u, v) = ((x + y) * half, (x - y) * half);
            bar(u, v).min(bar(v, u))
        }
        1 => bar(x, y),
        _ => bar(x, y).min(bar(y, x)),
    }
}

fn mix(from: [u8; 3], to: [u8; 3], amount: f32) -> [u8; 3] {
    std::array::from_fn(|part| {
        let (from, to) = (f32::from(from[part]), f32::from(to[part]));
        (from + (to - from) * amount).round() as u8
    })
}

/// A pixel as layered windows take it: the colour already times its opacity.
fn pack(colour: [u8; 3], opacity: f32) -> u32 {
    let [red, green, blue] = mix([0; 3], colour, opacity);
    u32::from_be_bytes([(opacity * 255.0).round().max(1.0) as u8, red, green, blue])
}

fn show_pixels(hwnd: HWND, rect: RECT, width: i32, height: i32, pixels: &[u32]) -> Result<()> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative: first row on top.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: Every handle made here is released below, and the bitmap holds
    // exactly `width * height` pixels, as many as `pixels`.
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let result = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .and_then(|bitmap| {
                if !bits.is_null() {
                    std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
                }
                let previous = SelectObject(memory, bitmap.into());
                let shown = UpdateLayeredWindow(
                    hwnd,
                    Some(screen),
                    Some(&POINT {
                        x: rect.left,
                        y: rect.top,
                    }),
                    Some(&SIZE {
                        cx: width,
                        cy: height,
                    }),
                    Some(memory),
                    Some(&POINT::default()),
                    COLORREF(0),
                    Some(&BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        BlendFlags: 0,
                        SourceConstantAlpha: 255,
                        AlphaFormat: AC_SRC_ALPHA as u8,
                    }),
                    ULW_ALPHA,
                );
                SelectObject(memory, previous);
                let _ = DeleteObject(bitmap.into());
                shown
            });
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        result?;
    }
    Ok(())
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = || {
        let point = l.0 as u32;
        (
            f32::from(point as u16 as i16),
            f32::from((point >> 16) as u16 as i16),
        )
    };
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: Describes our own window.
            unsafe {
                let _ = TrackMouseEvent(&mut track);
            }
            with(|buttons| buttons.set_hover(true));
        }
        WM_MOUSELEAVE => with(|buttons| buttons.set_hover(false)),
        WM_LBUTTONDOWN => {
            let (x, y) = at();
            with(|buttons| buttons.pressed = buttons.button_at(x, y));
            // SAFETY: Our own window on its thread.
            unsafe { SetCapture(hwnd) };
        }
        WM_LBUTTONUP => {
            let (x, y) = at();
            // SAFETY: Taken in the matching press.
            unsafe {
                let _ = ReleaseCapture();
            }
            with(|buttons| {
                let pressed = buttons.pressed.take();
                if let Some(index) = pressed.filter(|_| pressed == buttons.button_at(x, y)) {
                    buttons.press(index);
                }
            });
        }
        WM_RBUTTONUP => {
            let (x, y) = at();
            with(|buttons| {
                if let Some(index) = buttons.button_at(x, y) {
                    buttons.press_other(index);
                }
            });
        }
        WM_TIMER if w.0 == COLUMN_TIMER => with(Buttons::check_column),
        WM_TIMER if w.0 == CORNER_TIMER => with(|buttons| buttons.look_for_pointer()),
        WM_TIMER if w.0 == FULL_TIMER => with(Buttons::check_full),
        // SAFETY: Everything else is standard.
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(count: usize) -> Spot {
        let rect = RECT {
            left: 100,
            top: 0,
            right: if count == 3 { 238 } else { 146 },
            bottom: 30,
        };
        Spot {
            window: 1,
            rect,
            scale: 1.0,
            works: [true, true, false],
            count,
            whole: rect,
            visible: rect,
            zoomed: false,
            full: false,
            fills_screen: false,
            slim: false,
        }
    }

    #[test]
    fn green_never_locks_discord_in_a_full_screen() {
        let window = Spot { slim: true, ..wide(3) };
        assert!(!green_fills_screen(&window));
        // Already there, it leads out again.
        assert!(green_fills_screen(&Spot { fills_screen: true, ..window }));
        assert!(green_fills_screen(&wide(3)));
    }

    #[test]
    fn buttons_go_red_yellow_green_and_grey_out_what_the_window_cannot_do() {
        let spot = wide(3);
        let pixels = draw(&spot, false);
        let at = |index| {
            let (x, y) = centre(&spot, index);
            pixels[y as usize * 138 + x as usize]
        };
        assert_eq!(at(0), pack(RED, 1.0));
        assert_eq!(at(1), pack(YELLOW, 1.0));
        assert_eq!(at(2), pack(OFF, 1.0));
        assert!(centre(&spot, 0).0 < centre(&spot, 2).0);
        // No colour of ours around them, and the clicks still land there.
        assert_eq!((pixels[0], pixels[15 * 138 + 20]), (CLEAR, CLEAR));
    }

    #[test]
    fn a_dialog_with_only_a_close_button_gets_only_the_red_one() {
        let pixels = draw(&wide(1), false);
        assert!(pixels.contains(&pack(RED, 1.0)));
        assert!(!pixels.contains(&pack(YELLOW, 1.0)));
    }

    #[test]
    fn over_a_full_screen_they_wait_for_the_pointer_in_the_corner() {
        let screen = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let spot = over_full(1, screen, 1.0);
        assert_eq!((spot.rect.right, spot.rect.top), (1920, 0));
        assert!(centre(&spot, 0).0 > RADIUS);
        assert!(near_corner(&spot, POINT { x: 1919, y: 0 }));
        assert!(!near_corner(&spot, POINT { x: 960, y: 0 }));
        assert!(!near_corner(&spot, POINT { x: 1919, y: 200 }));
    }

    #[test]
    fn the_whole_of_the_old_buttons_counts_whoever_reports_it() {
        // Notepad, then Brave, then an app that draws its own.
        assert_eq!(widest(Some((104, 30)), Some((139, 30))), Some((139, 30)));
        assert_eq!(widest(Some((138, 41)), Some((147, 22))), Some((147, 41)));
        assert_eq!(widest(Some((138, 43)), None), Some((138, 43)));
        assert_eq!(widest(None, None), None);
    }

    #[test]
    fn only_apps_known_for_it_get_f11() {
        assert!(has_f11(r"C:\Program Files\Brave\Brave.exe"));
        assert!(!has_f11(r"C:\Office\EXCEL.EXE"));
        assert!(!has_f11(r"C:\Games\notchrome.exe"));
    }

    #[test]
    fn the_height_of_the_old_buttons_is_found_step_by_step() {
        assert_eq!(reach(12, 64, |down| down < 41), Some(41));
        assert_eq!(reach(12, 64, |down| down < 13), Some(13));
        // An app that draws its own buttons says nothing useful.
        assert_eq!(reach(12, 64, |_| false), None);
        assert_eq!(reach(12, 64, |_| true), None);
    }

    #[test]
    fn buttons_outside_the_visible_window_are_dropped() {
        let window = RECT {
            left: 0,
            top: 28,
            right: 1920,
            bottom: 1000,
        };
        let caption = RECT {
            left: 1773,
            top: 20,
            right: 1919,
            bottom: 50,
        };
        let cut = clip(caption, window).unwrap_or_default();
        assert_eq!((cut.top, cut.bottom), (28, 50));
        let away = RECT {
            top: 0,
            bottom: 30,
            ..caption
        };
        assert!(clip(away, window).is_none());
    }
}
