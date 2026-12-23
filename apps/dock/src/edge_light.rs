//! Light on the top edge of the screen, following the pointer.
//!
//! The glow is painted once. After that only its window moves, on a thread of
//! its own, and away from the top edge that thread reads the pointer a dozen
//! times a second and does nothing else.

use std::{
    cell::RefCell,
    sync::atomic::{AtomicIsize, Ordering},
    thread::JoinHandle,
};

use anyhow::{Result, ensure};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
            CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
            GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, MONITOR_DEFAULTTONEAREST, MONITORINFO,
            MonitorFromPoint, SelectObject,
        },
        System::Threading::GetCurrentThreadId,
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState},
            WindowsAndMessaging::{
                CURSOR_SHOWING, CURSORINFO, CreateWindowExW, DestroyWindow, DispatchMessageW,
                GWL_EXSTYLE, GetCursorInfo, GetMessageW, GetWindowLongPtrW, HWND_TOPMOST, MSG,
                PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SW_HIDE, SWP_NOACTIVATE,
                SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetTimer, SetWindowPos, ShowWindow,
                ULW_ALPHA, UpdateLayeredWindow, WM_QUIT, WM_TIMER, WS_EX_LAYERED,
                WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::w,
};

/// Reading the pointer while it is elsewhere, and while the light shows.
const FAR_MS: u32 = 80;
const NEAR_MS: u32 = 10;
/// How close to the edge the light begins to show.
const REACH: f32 = 90.0;
/// The glow at its usual size.
const HALF_WIDTH: f32 = 380.0;
const HEIGHT: f32 = 90.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub color: [u8; 3],
    /// Both from 0 to 1 and around 1.
    pub strength: f32,
    pub size: f32,
}

/// The menu bar's window: the light goes under it, so the notch stays black.
static BAR: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static LIGHT: RefCell<Option<(Look, Light)>> = const { RefCell::new(None) };
}

/// Shows the light as `look`, or not at all.
pub fn set(look: Option<Look>) {
    LIGHT.with_borrow_mut(|light| {
        if light.as_ref().map(|(shown, _)| *shown) == look {
            return;
        }
        *light = None;
        if let Some(look) = look {
            match Light::start(look) {
                Ok(started) => *light = Some((look, started)),
                Err(error) => camdok_shell::log::line(&format!("üst ışık: {error:#}")),
            }
        }
    });
}

pub fn set_bar(bar: Option<HWND>) {
    BAR.store(bar.map_or(0, |bar| bar.0 as isize), Ordering::Relaxed);
}

struct Light {
    thread: u32,
    join: Option<JoinHandle<()>>,
}

impl Light {
    fn start(look: Look) -> Result<Self> {
        let (sender, receiver) = std::sync::mpsc::channel();
        let join = std::thread::Builder::new()
            .name("camdok-light".into())
            .spawn(move || {
                let mut msg = MSG::default();
                // SAFETY: Makes this thread's queue, so WM_QUIT can reach it.
                unsafe {
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                    let _ = sender.send(GetCurrentThreadId());
                }
                if let Err(error) = run(look) {
                    camdok_shell::log::line(&format!("üst ışık: {error:#}"));
                }
            })?;
        Ok(Self {
            thread: receiver.recv()?,
            join: Some(join),
        })
    }
}

impl Drop for Light {
    fn drop(&mut self) {
        // SAFETY: Posting to the queue made before the thread said it is ready.
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn run(look: Look) -> Result<()> {
    let mut glow = Glow::create(look)?;
    let mut every = FAR_MS;
    // SAFETY: This thread's own timer and queue.
    unsafe {
        let timer = SetTimer(None, 0, every, None);
        ensure!(timer != 0, "no timer");
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message != WM_TIMER {
                DispatchMessageW(&msg);
                continue;
            }
            let wanted = if glow.step() { NEAR_MS } else { FAR_MS };
            if wanted != every {
                every = wanted;
                SetTimer(None, timer, every, None);
            }
        }
    }
    Ok(())
}

struct Picture {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    width: i32,
    height: i32,
    scale: f32,
}

impl Picture {
    fn paint(look: Look, scale: f32) -> Result<Self> {
        let half = (HALF_WIDTH * look.size * scale).round() as i32;
        let height = (HEIGHT * look.size * scale).round().max(4.0) as i32;
        let width = 2 * half;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: The section holds `width * height` pixels of four bytes, and
        // everything made here is freed in Drop.
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let pixels = std::slice::from_raw_parts_mut(
                bits.cast::<[u8; 4]>(),
                (width * height) as usize,
            );
            for (at, pixel) in pixels.iter_mut().enumerate() {
                let (x, y) = (at as i32 % width, at as i32 / width);
                let light = bright(
                    (x - half) as f32 / half as f32,
                    y as f32 / height as f32,
                    y as f32 / scale,
                ) * look.strength;
                let [red, green, blue] = look.color.map(|part| (f32::from(part) * light) as u8);
                *pixel = [blue, green, red, (255.0 * light) as u8];
            }
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bitmap.into());
            Ok(Self {
                dc,
                bitmap,
                old,
                width,
                height,
                scale,
            })
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        // SAFETY: Ours, freed once.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

/// A thin bright line on the edge and a soft glow under it, from 0 to 1.
/// `across` runs from -1 to 1, `down` from 0 to 1, `line` is in pixels.
fn bright(across: f32, down: f32, line: f32) -> f32 {
    // Ends at zero, so the picture has no border.
    let fade = (1.0 - across * across).max(0.0).powi(3) * (1.0 - down).max(0.0);
    (0.45 * (-line / 1.6).exp() + 0.55 * (-down * 2.6).exp()) * fade
}

struct Glow {
    hwnd: HWND,
    look: Look,
    picture: Option<Picture>,
    x: f32,
    shown: f32,
}

impl Glow {
    fn create(look: Look) -> Result<Self> {
        // SAFETY: A popup of this thread that lets every click through.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Camdok light"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )?
        };
        Ok(Self {
            hwnd,
            look,
            picture: None,
            x: 0.0,
            shown: 0.0,
        })
    }

    /// Follows the pointer; returns whether there is light to move.
    fn step(&mut self) -> bool {
        let mut cursor = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: Plain queries into live values.
        let (known, screen) = unsafe {
            let known = GetCursorInfo(&mut cursor).is_ok();
            let screen = MonitorFromPoint(cursor.ptScreenPos, MONITOR_DEFAULTTONEAREST);
            (
                known && GetMonitorInfoW(screen, &mut monitor).as_bool(),
                screen,
            )
        };
        // A game that looks around with the mouse hides the pointer.
        let known = known && cursor.flags.0 & CURSOR_SHOWING.0 != 0;
        let area = monitor.rcMonitor;
        let away = (cursor.ptScreenPos.y - area.top) as f32;
        let scale = self.picture.as_ref().map_or(1.0, |picture| picture.scale);
        let mut wanted = if known { nearness(away / scale) } else { 0.0 };
        if self.shown == 0.0 {
            if wanted == 0.0 {
                return false;
            }
            let mut dpi = (96, 96);
            // SAFETY: As above.
            let game = unsafe {
                let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dpi.0, &mut dpi.1);
                SHQueryUserNotificationState()
                    .is_ok_and(|state| state == QUNS_RUNNING_D3D_FULL_SCREEN)
            };
            if game {
                return false;
            }
            let scale = dpi.0 as f32 / 96.0;
            if self.picture.as_ref().is_none_or(|picture| picture.scale != scale) {
                self.picture = Picture::paint(self.look, scale).ok();
            }
            wanted = nearness(away / scale);
            self.x = cursor.ptScreenPos.x as f32;
            self.raise();
        }
        self.shown += (wanted - self.shown) * 0.2;
        self.x += (cursor.ptScreenPos.x as f32 - self.x) * 0.35;
        if wanted == 0.0 && self.shown < 0.01 {
            self.shown = 0.0;
            // SAFETY: Our own window.
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            return false;
        }
        self.place(area);
        true
    }

    fn raise(&self) {
        let bar = HWND(BAR.load(Ordering::Relaxed) as *mut _);
        // SAFETY: Our own window; a query on the bar, which may be gone.
        unsafe {
            let on_top = GetWindowLongPtrW(bar, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
            let _ = SetWindowPos(
                self.hwnd,
                Some(if on_top { bar } else { HWND_TOPMOST }),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    fn place(&self, area: RECT) {
        let Some(picture) = &self.picture else { return };
        let Some((left, from, width)) = cut(self.x as i32, picture.width, area) else {
            return;
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (self.shown * 255.0) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: Our own window and picture; `cut` stays inside the picture.
        unsafe {
            let _ = UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&POINT {
                    x: left,
                    y: area.top,
                }),
                Some(&SIZE {
                    cx: width,
                    cy: picture.height,
                }),
                Some(picture.dc),
                Some(&POINT { x: from, y: 0 }),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for Glow {
    fn drop(&mut self) {
        // SAFETY: Made by this thread, destroyed once.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// How bright the light is with the pointer this far from the edge.
fn nearness(away: f32) -> f32 {
    let near = (1.0 - away / REACH).clamp(0.0, 1.0);
    near * near * (3.0 - 2.0 * near)
}

/// The part of the glow around `x` that is on this screen and not on the one
/// beside it: where it starts, from which column of the picture, how wide.
fn cut(x: i32, width: i32, screen: RECT) -> Option<(i32, i32, i32)> {
    let left = x - width / 2;
    let from = (screen.left - left).max(0);
    let end = (screen.right - left).min(width);
    (from < end).then_some((left + from, from, end - from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_grows_towards_the_edge_and_is_off_away_from_it() {
        assert_eq!(nearness(0.0), 1.0);
        assert_eq!(nearness(REACH), 0.0);
        assert_eq!(nearness(500.0), 0.0);
        assert!(nearness(20.0) > nearness(50.0));
    }

    #[test]
    fn the_glow_has_no_visible_border() {
        assert!(bright(0.0, 0.0, 0.0) > 0.95);
        for (across, down) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0)] {
            assert!(bright(across, down, down * HEIGHT) < 0.004);
        }
    }

    #[test]
    fn the_glow_stays_on_its_own_screen() {
        let screen = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert_eq!(cut(960, 800, screen), Some((560, 0, 800)));
        assert_eq!(cut(0, 800, screen), Some((0, 400, 400)));
        assert_eq!(cut(1919, 800, screen), Some((1519, 0, 401)));
        assert_eq!(cut(5000, 800, screen), None);
    }
}
