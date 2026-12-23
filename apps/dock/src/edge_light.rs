//! Light on the edges of the screen: one that follows the pointer along the top
//! and the sides, and a wave around all four as music starts or stops.
//!
//! Each glow is painted once. After that only its window moves, on a thread of
//! its own, and away from the edges that thread reads the pointer a dozen times
//! a second and does nothing else. The wave's pictures go as it ends.

use std::{
    cell::RefCell,
    sync::atomic::{AtomicIsize, Ordering},
    thread::JoinHandle,
    time::{Duration, Instant},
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
                GWL_EXSTYLE, GetCursorInfo, GetMessageW, GetWindowLongPtrW, HWND_TOPMOST,
                KillTimer, MSG,
                PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SW_HIDE, SWP_NOACTIVATE,
                SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetTimer, SetWindowPos, ShowWindow,
                ULW_ALPHA, UpdateLayeredWindow, WM_APP, WM_QUIT, WM_TIMER, WS_EX_LAYERED,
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
/// The wave: from crest to crest, how fast it runs, how long it lasts.
const WAVE: f32 = 320.0;
const WAVE_SPEED: f32 = 700.0;
const WAVE_SECONDS: f32 = 1.5;
/// A stop shorter than this is only the next song.
const PAUSE: Duration = Duration::from_millis(350);
/// Message to the light's thread: music started (1) or stopped (0).
const MUSIC: u32 = WM_APP + 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub color: [u8; 3],
    /// Both from 0 to 1 and around 1.
    pub strength: f32,
    pub size: f32,
    /// Follow the pointer.
    pub follow: bool,
    /// Run around the screen as music starts or stops.
    pub music: bool,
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

/// Music started or stopped.
pub fn music(playing: bool) {
    LIGHT.with_borrow(|light| {
        if let Some((_, light)) = light.as_ref().filter(|(look, _)| look.music) {
            // SAFETY: Posting to the queue made before the thread said it is ready.
            unsafe {
                let _ =
                    PostThreadMessageW(light.thread, MUSIC, WPARAM(playing.into()), LPARAM(0));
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
    let mut glows = [Edge::Top, Edge::Left, Edge::Right].map(|edge| Glow::new(look, edge));
    let mut wave = None;
    // Between two songs a player stops for a moment, which is no reason to.
    let mut stopped: Option<Instant> = None;
    let (mut timer, mut every) = (0, 0);
    // SAFETY: This thread's own timer and queue.
    unsafe {
        let mut msg = MSG::default();
        loop {
            let near = glows.iter().any(|glow| glow.shown > 0.0);
            let wanted = match (near || wave.is_some() || stopped.is_some(), look.follow) {
                (true, _) => NEAR_MS,
                (false, true) => FAR_MS,
                (false, false) => 0,
            };
            if wanted != every {
                every = wanted;
                if every == 0 {
                    let _ = KillTimer(None, timer);
                    timer = 0;
                } else {
                    timer = SetTimer(None, timer, every, None);
                    ensure!(timer != 0, "no timer");
                }
            }
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                return Ok(());
            }
            match msg.message {
                WM_TIMER => {
                    if look.follow {
                        let pointer = Pointer::read();
                        for glow in &mut glows {
                            glow.step(&pointer)?;
                        }
                    }
                    if stopped.is_some_and(|at| at.elapsed() >= PAUSE) {
                        stopped = None;
                        wave = Wave::start(look, false)?;
                    }
                    if wave.as_ref().is_some_and(|wave: &Wave| !wave.step()) {
                        wave = None;
                    }
                }
                MUSIC if msg.wParam.0 == 0 => stopped = Some(Instant::now()),
                MUSIC => {
                    if stopped.take().is_none() {
                        wave = Wave::start(look, true)?;
                    }
                }
                _ => {
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Edge {
    Top,
    Left,
    Right,
    Bottom,
}

impl Edge {
    fn upright(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    /// A pixel of a picture `depth` deep: how far along the edge it is, and how
    /// far from the screen's border.
    fn place(self, x: i32, y: i32, depth: i32) -> (i32, i32) {
        match self {
            Self::Top => (x, y),
            Self::Bottom => (x, depth - 1 - y),
            Self::Left => (y, x),
            Self::Right => (y, depth - 1 - x),
        }
    }

    /// Where this edge of the screen starts and ends.
    fn span(self, area: RECT) -> (i32, i32) {
        if self.upright() {
            (area.top, area.bottom)
        } else {
            (area.left, area.right)
        }
    }

    fn away(self, point: POINT, area: RECT) -> i32 {
        match self {
            Self::Top => point.y - area.top,
            Self::Bottom => area.bottom - 1 - point.y,
            Self::Left => point.x - area.left,
            Self::Right => area.right - 1 - point.x,
        }
    }
}

/// The pointer, and the screen it is on.
struct Pointer {
    at: POINT,
    area: RECT,
    scale: f32,
    /// A game that looks around with the mouse hides the pointer.
    seen: bool,
}

impl Pointer {
    fn read() -> Self {
        let mut cursor = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut dpi = (96, 96);
        // SAFETY: Plain queries into live values.
        let known = unsafe {
            let known = GetCursorInfo(&mut cursor).is_ok();
            let screen = MonitorFromPoint(cursor.ptScreenPos, MONITOR_DEFAULTTONEAREST);
            let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dpi.0, &mut dpi.1);
            GetMonitorInfoW(screen, &mut monitor).as_bool() && known
        };
        Self {
            at: cursor.ptScreenPos,
            area: monitor.rcMonitor,
            scale: dpi.0 as f32 / 96.0,
            seen: known && cursor.flags.0 & CURSOR_SHOWING.0 != 0,
        }
    }
}

fn in_a_game() -> bool {
    // SAFETY: A plain query.
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|state| state == QUNS_RUNNING_D3D_FULL_SCREEN)
}

struct Picture {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    edge: Edge,
    length: i32,
    depth: i32,
    scale: f32,
}

impl Picture {
    /// The glow around the pointer.
    fn glow(look: Look, edge: Edge, scale: f32) -> Result<Self> {
        let half = (HALF_WIDTH * look.size * scale).round() as i32;
        Self::paint(look, edge, scale, 2 * half, |along, down, line| {
            bright((along - half) as f32 / half as f32, down, line)
        })
    }

    /// Crests along the whole edge, and one more to run in from outside.
    fn wave(look: Look, edge: Edge, scale: f32, area: RECT) -> Result<Self> {
        let (start, end) = edge.span(area);
        let crest = WAVE * scale;
        let length = end - start + crest.ceil() as i32;
        Self::paint(look, edge, scale, length, |along, down, line| {
            let turn = along as f32 / crest * std::f32::consts::TAU;
            bright(0.0, down, line) * (0.6 + 0.4 * turn.cos())
        })
    }

    /// `light` is asked how far along the edge, how far from it from 0 to 1,
    /// and the same in pixels.
    fn paint(
        look: Look,
        edge: Edge,
        scale: f32,
        length: i32,
        light: impl Fn(i32, f32, f32) -> f32,
    ) -> Result<Self> {
        let depth = (HEIGHT * look.size * scale).round().max(4.0) as i32;
        let (width, height) = if edge.upright() { (depth, length) } else { (length, depth) };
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
                let (along, down) = edge.place(at as i32 % width, at as i32 / width, depth);
                let light =
                    light(along, down as f32 / depth as f32, down as f32 / scale) * look.strength;
                let [red, green, blue] = look.color.map(|part| (f32::from(part) * light) as u8);
                *pixel = [blue, green, red, (255.0 * light) as u8];
            }
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bitmap.into());
            Ok(Self {
                dc,
                bitmap,
                old,
                edge,
                length,
                depth,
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

/// A window that shows pictures and lets every click through.
struct Pane(HWND);

impl Pane {
    fn create() -> Result<Self> {
        // SAFETY: A popup of this thread, destroyed in Drop.
        Ok(Self(unsafe {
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
        }))
    }

    /// Shows the window, under the notch.
    fn raise(&self) {
        let bar = HWND(BAR.load(Ordering::Relaxed) as *mut _);
        // SAFETY: Our own window; a query on the bar, which may be gone.
        unsafe {
            let on_top = GetWindowLongPtrW(bar, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
            let _ = SetWindowPos(
                self.0,
                Some(if on_top { bar } else { HWND_TOPMOST }),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    fn hide(&self) {
        // SAFETY: Our own window.
        unsafe {
            let _ = ShowWindow(self.0, SW_HIDE);
        }
    }

    /// Puts `length` of the picture, from `from` on, at `start` of its edge.
    fn show(
        &self,
        picture: &Picture,
        area: RECT,
        (start, from, length): (i32, i32, i32),
        opacity: f32,
    ) {
        let depth = picture.depth;
        let (at, size, source) = if picture.edge.upright() {
            let x = if picture.edge == Edge::Left { area.left } else { area.right - depth };
            ((x, start), (depth, length), (0, from))
        } else {
            let y = if picture.edge == Edge::Top { area.top } else { area.bottom - depth };
            ((start, y), (length, depth), (from, 0))
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (opacity * 255.0) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: Our own window and picture; the callers stay inside it.
        unsafe {
            let _ = UpdateLayeredWindow(
                self.0,
                None,
                Some(&POINT { x: at.0, y: at.1 }),
                Some(&SIZE {
                    cx: size.0,
                    cy: size.1,
                }),
                Some(picture.dc),
                Some(&POINT {
                    x: source.0,
                    y: source.1,
                }),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        // SAFETY: Made by this thread, destroyed once.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

struct Glow {
    look: Look,
    edge: Edge,
    /// Made the first time the pointer comes to this edge.
    made: Option<(Pane, Picture)>,
    at: f32,
    shown: f32,
}

impl Glow {
    fn new(look: Look, edge: Edge) -> Self {
        Self {
            look,
            edge,
            made: None,
            at: 0.0,
            shown: 0.0,
        }
    }

    fn step(&mut self, pointer: &Pointer) -> Result<()> {
        let away = self.edge.away(pointer.at, pointer.area) as f32;
        let wanted = if pointer.seen { nearness(away / pointer.scale) } else { 0.0 };
        let at = if self.edge.upright() { pointer.at.y } else { pointer.at.x } as f32;
        if self.shown == 0.0 {
            if wanted == 0.0 || in_a_game() {
                return Ok(());
            }
            let old = self.made.take();
            let (pane, picture) = match old {
                Some((pane, picture)) if picture.scale == pointer.scale => (pane, picture),
                old => (
                    old.map_or_else(Pane::create, |(pane, _)| Ok(pane))?,
                    Picture::glow(self.look, self.edge, pointer.scale)?,
                ),
            };
            pane.raise();
            self.made = Some((pane, picture));
            self.at = at;
        }
        let Some((pane, picture)) = &self.made else { return Ok(()) };
        self.shown += (wanted - self.shown) * 0.2;
        self.at += (at - self.at) * 0.35;
        if wanted == 0.0 && self.shown < 0.01 {
            self.shown = 0.0;
            pane.hide();
            return Ok(());
        }
        let (start, end) = self.edge.span(pointer.area);
        if let Some(part) = cut(self.at as i32, picture.length, start, end) {
            pane.show(picture, pointer.area, part, self.shown);
        }
        Ok(())
    }
}

/// Light running around the screen, forward as music starts and back, a little
/// weaker, as it stops.
struct Wave {
    sides: Vec<(Pane, Picture)>,
    area: RECT,
    begun: Instant,
    playing: bool,
}

impl Wave {
    fn start(look: Look, playing: bool) -> Result<Option<Self>> {
        if in_a_game() {
            return Ok(None);
        }
        let Pointer { area, scale, .. } = Pointer::read();
        let sides = [Edge::Top, Edge::Right, Edge::Bottom, Edge::Left]
            .into_iter()
            .map(|edge| {
                let pane = Pane::create()?;
                pane.raise();
                Ok((pane, Picture::wave(look, edge, scale, area)?))
            })
            .collect::<Result<_>>()?;
        Ok(Some(Self {
            sides,
            area,
            begun: Instant::now(),
            playing,
        }))
    }

    /// Returns whether there is more to come.
    fn step(&self) -> bool {
        let seconds = self.begun.elapsed().as_secs_f32();
        let level = tremble(seconds) * if self.playing { 1.0 } else { 0.75 };
        for (pane, picture) in &self.sides {
            let crest = WAVE * picture.scale;
            let gone = (seconds * WAVE_SPEED * picture.scale) % crest;
            // Around the screen one way: right on top, left at the bottom.
            let forward = matches!(picture.edge, Edge::Top | Edge::Right) == self.playing;
            let from = if forward { crest - gone } else { gone };
            let (start, end) = picture.edge.span(self.area);
            pane.show(picture, self.area, (start, from as i32, end - start), level);
        }
        seconds < WAVE_SECONDS
    }
}

/// How bright the light is with the pointer this far from the edge.
fn nearness(away: f32) -> f32 {
    let near = (1.0 - away / REACH).clamp(0.0, 1.0);
    near * near * (3.0 - 2.0 * near)
}

/// The part of a glow `length` long around `at` that is between `start` and
/// `end` of its edge, and not on the screen beside it: where it begins, from
/// where in the picture, how long.
fn cut(at: i32, length: i32, start: i32, end: i32) -> Option<(i32, i32, i32)> {
    let first = at - length / 2;
    let from = (start - first).max(0);
    let to = (end - first).min(length);
    (from < to).then_some((first + from, from, to - from))
}

/// How bright the wave is `seconds` after it began: up at once, then trembling
/// away to nothing.
fn tremble(seconds: f32) -> f32 {
    let part = seconds / WAVE_SECONDS;
    if !(0.0..1.0).contains(&part) {
        return 0.0;
    }
    let rise = (part / 0.12).min(1.0);
    let left = 1.0 - part;
    rise * left * left.sqrt() * (0.72 + 0.28 * (seconds * 7.0 * std::f32::consts::TAU).cos())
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
        assert_eq!(cut(960, 800, 0, 1920), Some((560, 0, 800)));
        assert_eq!(cut(0, 800, 0, 1920), Some((0, 400, 400)));
        assert_eq!(cut(1919, 800, 0, 1920), Some((1519, 0, 401)));
        assert_eq!(cut(5000, 800, 0, 1920), None);
    }

    #[test]
    fn each_edge_is_brightest_at_the_screens_border() {
        assert_eq!(Edge::Top.place(5, 0, 90), (5, 0));
        assert_eq!(Edge::Bottom.place(5, 89, 90), (5, 0));
        assert_eq!(Edge::Left.place(0, 7, 90), (7, 0));
        assert_eq!(Edge::Right.place(89, 7, 90), (7, 0));
    }

    #[test]
    fn the_wave_comes_trembles_and_goes() {
        assert_eq!(tremble(-0.1), 0.0);
        assert_eq!(tremble(WAVE_SECONDS), 0.0);
        let levels: Vec<f32> = (0..150).map(|at| tremble(at as f32 / 100.0)).collect();
        assert!(levels.iter().copied().fold(0.0, f32::max) > 0.6);
        let turns = levels
            .windows(3)
            .filter(|level| level[1] > level[0] && level[1] > level[2])
            .count();
        assert!(turns > 4);
        assert!(levels[148] < 0.02);
    }
}
