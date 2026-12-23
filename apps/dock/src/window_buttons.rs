//! Red, yellow and green buttons for the window in front.
//!
//! Windows has no way to restyle another app's caption buttons, so one small
//! window of ours sits on top of them and passes the clicks on. Nothing is
//! injected into the app. It only follows the front window: the others keep
//! their own buttons until they come forward.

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
                ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_STYLE, GetClassNameW, GetWindowLongW,
                GetWindowRect, GetWindowThreadProcessId, HTCLOSE, HWND_TOPMOST, IDC_ARROW, IsIconic,
                IsWindowVisible, IsZoomed, KillTimer, LoadCursorW, MA_NOACTIVATE, PostMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
                RegisterClassW, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SW_HIDE,
                SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SetTimer, SetWindowPos, ShowWindow,
                ULW_ALPHA, UpdateLayeredWindow, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
                WM_MOUSEMOVE, WM_NCHITTEST, WM_SYSCOMMAND, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_EX_LAYERED,
                WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
                WS_POPUP, WS_THICKFRAME,
            },
        },
    },
    core::w,
};

const CLASS: windows::core::PCWSTR = w!("CamdokWindowButtons");
const COLOUR_TIMER: usize = 1;
const WM_NCMOUSELEAVE: u32 = 0x02A2;
/// The title bar fades to its active colour, so look again a bit later, and
/// then every now and then: apps change theme and turn pages.
const COLOUR_CHECKS: [u32; 4] = [120, 220, 600, 2000];

const RED: [u8; 3] = [255, 95, 87];
const YELLOW: [u8; 3] = [254, 188, 46];
const GREEN: [u8; 3] = [40, 200, 64];
const OFF: [u8; 3] = [98, 98, 102];

const RADIUS: f32 = 6.5;
const STEP: f32 = 21.0;
const MARGIN: f32 = 18.0;
/// Room of the three buttons in apps that draw their own (Electron, Chrome).
const DRAWN_WIDTH: f32 = 138.0;
const DRAWN_HEIGHT: f32 = 32.0;
/// Discord and Zed report the usual 146 by 30 to Windows, but their toolkit
/// draws three buttons of 36 in a taller bar, and it answers only for where
/// the pointer is, so it cannot be asked (see `measure`).
const SLIM_CLASS: &str = "Zed::Window";
const SLIM_WIDTH: f32 = 108.0;
const SLIM_HEIGHT: f32 = 33.0;
/// The corners Windows 11 gives a window that is not maximized.
const CORNER: f32 = 8.0;
/// How much of the title bar beside the buttons is looked at for its colour.
const BESIDE: f32 = 24.0;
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
    /// Of the window's own border inside `rect`: its width at the top and at
    /// the right, and the middle of its rounded corner. None when maximized.
    border: Option<(i32, i32, POINT)>,
}

struct Buttons {
    hwnd: HWND,
    spot: Option<Spot>,
    /// Of the title bar, row by row.
    colours: Vec<[u8; 3]>,
    checks: usize,
    hover: bool,
    pressed: Option<usize>,
    /// The last window looked up, and whether to leave it alone.
    skipped: (isize, bool),
    /// How tall the front window's own buttons are, and for which state of it.
    tall: Option<(isize, bool, i32)>,
}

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

/// The card over the front window is gone: its colour can be read now.
pub fn uncovered() {
    with(Buttons::check_colour);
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
            spot: None,
            colours: Vec::new(),
            checks: 0,
            hover: false,
            pressed: None,
            skipped: (0, true),
            tall: None,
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
        }
        let next = if self.skipped.1 {
            None
        } else {
            spot(front, &mut self.tall)
        };
        if next == self.spot {
            return;
        }
        let Some(next) = next else {
            self.spot = None;
            self.pressed = None;
            // SAFETY: Our own window.
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                let _ = KillTimer(Some(self.hwnd), COLOUR_TIMER);
            }
            return;
        };
        let same_look = self.spot.is_some_and(|old| {
            let size = |rect: RECT| (rect.right - rect.left, rect.bottom - rect.top);
            Spot {
                rect: next.rect,
                ..old
            } == next
                && size(old.rect) == size(next.rect)
        });
        self.spot = Some(next);
        if same_look {
            // SAFETY: Our own window.
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    next.rect.left,
                    next.rect.top,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            return;
        }
        self.hover = false;
        self.pressed = None;
        if let Some(colours) = colours_beside(&next) {
            self.colours = colours;
        }
        self.paint();
        self.checks = 0;
        // SAFETY: Our own window and timer.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            // With the pointer already on the old buttons, the app would
            // never learn that it left and keep them lit.
            let _ = PostMessageW(
                Some(HWND(next.window as *mut _)),
                WM_NCMOUSELEAVE,
                WPARAM(0),
                LPARAM(0),
            );
            SetTimer(Some(self.hwnd), COLOUR_TIMER, COLOUR_CHECKS[0], None);
        }
    }

    fn check_colour(&mut self) {
        self.checks += 1;
        if let Some(&wait) = COLOUR_CHECKS.get(self.checks) {
            // SAFETY: Our own window and timer; the last one keeps coming.
            unsafe { SetTimer(Some(self.hwnd), COLOUR_TIMER, wait, None) };
        }
        if let Some(spot) = &self.spot
            && let Some(colours) = colours_beside(spot)
            && colours != self.colours
        {
            self.colours = colours;
            self.paint();
        }
    }

    fn paint(&self) {
        let Some(spot) = &self.spot else { return };
        let (width, height) = (
            spot.rect.right - spot.rect.left,
            spot.rect.bottom - spot.rect.top,
        );
        let pixels = draw(spot, &self.colours, self.hover);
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

    fn press(&self, index: usize) {
        let Some(spot) = self.spot.as_ref().filter(|spot| spot.works[index]) else {
            return;
        };
        let window = HWND(spot.window as *mut _);
        // SAFETY: The same message the real buttons send; posted, so a hung
        // app cannot hold us.
        unsafe {
            let command = match index {
                0 => SC_CLOSE,
                1 => SC_MINIMIZE,
                _ if IsZoomed(window).as_bool() => SC_RESTORE,
                _ => SC_MAXIMIZE,
            };
            let _ = PostMessageW(
                Some(window),
                WM_SYSCOMMAND,
                WPARAM(command as usize),
                LPARAM(0),
            );
        }
    }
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

/// How far down from `top` the window says its close button reaches. Browsers
/// report 30 px to Windows and draw 41, and only this question gets the truth.
fn measure(hwnd: HWND, x: i32, top: i32, scale: f32) -> Option<i32> {
    let closes = |down: i32| {
        let y = top + down;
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
        sent.0 != 0 && answer == HTCLOSE as usize
    };
    reach((12.0 * scale) as i32, (64.0 * scale) as i32, closes)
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

fn spot(front: isize, tall: &mut Option<(isize, bool, i32)>) -> Option<Spot> {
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
    if !has(WS_CAPTION.0) && !has(WS_THICKFRAME.0) {
        return None;
    }
    let visible = tracker::visible_rect(front)?;
    let screen = system::monitor_at(POINT {
        x: (visible.left + visible.right) / 2,
        y: (visible.top + visible.bottom) / 2,
    })?
    .screen;
    if tracker::foreground_is_fullscreen(screen) {
        return None;
    }
    let slim = is_slim(hwnd);
    let native = caption.right > caption.left && caption.bottom > caption.top;
    let mut rect = if slim {
        RECT {
            left: visible.right - (SLIM_WIDTH * scale).round() as i32,
            top: visible.top,
            right: visible.right,
            bottom: visible.top + (SLIM_HEIGHT * scale).round() as i32,
        }
    } else if native {
        RECT {
            left: whole.left + caption.left,
            top: whole.top + caption.top,
            right: whole.left + caption.right,
            bottom: whole.top + caption.bottom,
        }
    } else if has(WS_THICKFRAME.0 | WS_MINIMIZEBOX.0) {
        RECT {
            left: visible.right - (DRAWN_WIDTH * scale).round() as i32,
            top: visible.top,
            right: visible.right,
            bottom: visible.top + (DRAWN_HEIGHT * scale).round() as i32,
        }
    } else {
        return None;
    };
    // SAFETY: Read-only query.
    let zoomed = unsafe { IsZoomed(hwnd).as_bool() };
    let known = tall.filter(|&(window, state, _)| (window, state) == (front, zoomed));
    let height = known.map(|(_, _, height)| height).or_else(|| {
        if slim {
            return None;
        }
        let x = visible.right - (20.0 * scale) as i32;
        let height = measure(hwnd, x, visible.top, scale)?;
        *tall = Some((front, zoomed, height));
        Some(height)
    });
    if let Some(height) = height {
        rect.bottom = rect.bottom.max(visible.top + height);
    }
    // Nothing of the old buttons may show beside ours, and they are at the
    // edge even where the app reports a bit less.
    if zoomed || visible.right - rect.right <= (CORNER * scale) as i32 {
        rect.right = visible.right;
    }
    let rect = clip(rect, visible)?;
    let width = (rect.right - rect.left) as f32;
    Some(Spot {
        window: front,
        rect,
        scale,
        works: [true, has(WS_MINIMIZEBOX.0), has(WS_MAXIMIZEBOX.0)],
        count: if width >= 90.0 * scale { 3 } else { 1 },
        border: (!zoomed).then(|| {
            let line = scale.round() as i32;
            let corner = (CORNER * scale).round() as i32;
            (
                (visible.top + line - rect.top).max(0),
                (rect.right - visible.right + line).max(0),
                POINT {
                    x: visible.right - corner - rect.left,
                    y: visible.top + corner - rect.top,
                },
            )
        }),
    })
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

/// The title bar's colours, read just left of the buttons.
fn colours_beside(spot: &Spot) -> Option<Vec<[u8; 3]>> {
    if crate::launch_card::flying() {
        return None;
    }
    let width = (BESIDE * spot.scale) as i32;
    let height = spot.rect.bottom - spot.rect.top;
    sample::row_backgrounds(spot.rect.left - width - 2, spot.rect.top, width, height)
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
fn draw(spot: &Spot, backs: &[[u8; 3]], hover: bool) -> Vec<u32> {
    let width = (spot.rect.right - spot.rect.left).max(0) as usize;
    let height = (spot.rect.bottom - spot.rect.top).max(0) as usize;
    // The title bar goes on over the old buttons, whatever state they are in.
    // Only the window's border is as good as clear, and still takes the clicks.
    let mut pixels = vec![CLEAR; width * height];
    let back = |y: usize| backs.get(y).or(backs.last()).copied().unwrap_or_default();
    let (top, right, corner) = spot.border.unwrap_or_default();
    let round = CORNER * spot.scale - top.max(right) as f32;
    for y in top.max(0) as usize..height {
        for x in 0..width.saturating_sub(right.max(0) as usize) {
            let across = x as f32 + 0.5 - corner.x as f32;
            let above = corner.y as f32 - y as f32 - 0.5;
            let outside = spot.border.is_some()
                && across > 0.0
                && above > 0.0
                && across.hypot(above) > round;
            if !outside {
                pixels[y * width + x] = pack(back(y));
            }
        }
    }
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
                pixels[y as usize * width + x as usize] = pack(mix(back(y as usize), ink, inside));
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

fn pack([red, green, blue]: [u8; 3]) -> u32 {
    u32::from_be_bytes([255, red, green, blue])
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
        WM_TIMER if w.0 == COLOUR_TIMER => with(Buttons::check_colour),
        // SAFETY: Everything else is standard.
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(count: usize) -> Spot {
        let width = if count == 3 { 138 } else { 46 };
        Spot {
            window: 1,
            rect: RECT {
                left: 100,
                top: 0,
                right: 100 + width,
                bottom: 30,
            },
            scale: 1.0,
            works: [true, true, false],
            count,
            border: Some((1, 1, POINT { x: width - 8, y: 8 })),
        }
    }

    #[test]
    fn buttons_go_red_yellow_green_and_grey_out_what_the_window_cannot_do() {
        let spot = wide(3);
        let pixels = draw(&spot, &[[10; 3], [20; 3]], false);
        let at = |index| {
            let (x, y) = centre(&spot, index);
            pixels[y as usize * 138 + x as usize]
        };
        assert_eq!(at(0), pack(RED));
        assert_eq!(at(1), pack(YELLOW));
        assert_eq!(at(2), pack(OFF));
        assert!(centre(&spot, 0).0 < centre(&spot, 2).0);
        // All of the old buttons is covered, down to the last row and up to
        // the window's border and its round corner.
        assert_eq!(pixels[138], pack([20; 3]));
        assert_eq!(pixels[29 * 138 + 136], pack([20; 3]));
        assert_eq!(pixels[29 * 138 + 137], CLEAR);
        assert_eq!((pixels[0], pixels[138 + 136]), (CLEAR, CLEAR));
        // Maximized, there is no border to spare.
        let full = Spot { border: None, ..spot };
        assert!(!draw(&full, &[[10; 3]], false).contains(&CLEAR));
    }

    #[test]
    fn a_dialog_with_only_a_close_button_gets_only_the_red_one() {
        let spot = wide(1);
        let pixels = draw(&spot, &[[255; 3]], false);
        assert!(pixels.contains(&pack(RED)));
        assert!(!pixels.contains(&pack(YELLOW)));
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
