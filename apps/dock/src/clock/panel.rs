//! What a click on the clock opens: the time, a month at a time and a countdown.
//! Drawn once; only the time and the countdown change each second.
use std::time::{Duration, Instant};

use anyhow::Result;
use camdok_core::frame::DockEdge;
use camdok_shell::system;
use chrono::{Datelike, Days, Local, Months, NaiveDate};
use windows::{
    UI::Composition::ContainerVisual,
    Win32::Foundation::{HWND, POINT, RECT},
    core::{HSTRING, w},
};
use windows_numerics::Vector2;

use crate::{
    appearance::Look,
    gfx::{Gfx, Ink},
    scene::Theme,
    strings::own as say,
    weather::{
        close_tree,
        popup::{
            CLOSE, NEXT_HOURS, PREVIOUS_HOURS, TODAY, Window,
            layout::Layout,
            unpack,
            view::{Painter, rgba},
        },
    },
};

const WIDTH: f32 = 312.0;
const HEIGHT: f32 = 418.0;
const PAD: f32 = 20.0;
const GRID: f32 = 160.0;
const ROW: f32 = 29.0;
const COUNT: f32 = 362.0;
const BUTTON: f32 = 34.0;

const SHORTEST: u32 = 5;
const LONGEST: u32 = 240;
const STEP: u32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    PreviousMonth,
    NextMonth,
    ThisMonth,
    Less,
    More,
    /// Starts the countdown, or stops it.
    Count,
}

/// The countdown, which goes on while the panel is closed.
pub struct Countdown {
    minutes: u32,
    until: Option<Instant>,
}

impl Default for Countdown {
    fn default() -> Self {
        Self {
            minutes: 30,
            until: None,
        }
    }
}

impl Countdown {
    pub fn press(&mut self, action: Action) {
        match action {
            // Not drawn while it runs.
            Action::Less | Action::More if self.until.is_some() => {}
            Action::Less => self.minutes = (self.minutes - STEP).max(SHORTEST),
            Action::More => self.minutes = (self.minutes + STEP).min(LONGEST),
            Action::Count => {
                self.until = match self.until {
                    Some(_) => None,
                    None => {
                        Some(Instant::now() + Duration::from_secs(u64::from(self.minutes) * 60))
                    }
                };
            }
            _ => {}
        }
    }

    pub fn left(&self) -> Option<Duration> {
        self.until
            .map(|until| until.saturating_duration_since(Instant::now()))
    }

    /// Whether it has just run out, once.
    pub fn ended(&mut self) -> bool {
        let ended = self.left().is_some_and(|left| left.is_zero());
        if ended {
            self.until = None;
        }
        ended
    }

    fn text(&self) -> String {
        match self.left() {
            None => format!("{} {}", self.minutes, say("dk", "min")),
            Some(left) => {
                let seconds = left.as_millis().div_ceil(1000);
                format!("{}:{:02}", seconds / 60, seconds % 60)
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Place {
    /// What was clicked.
    pub anchor: RECT,
    pub screen: RECT,
    /// Where the Dock is; `None` opens under the menu bar.
    pub edge: Option<DockEdge>,
    pub scale: f32,
    pub look: Look,
}

pub struct Panel {
    window: Window,
    place: Place,
    layout: Layout,
    root: ContainerVisual,
    /// The time and the countdown.
    live: ContainerVisual,
    /// The first of the month that shows, and the day it was drawn on.
    month: NaiveDate,
    today: NaiveDate,
    pressed: Option<Action>,
    pub from_dock: bool,
}

impl Panel {
    /// `None` where it cannot be shown, as over an app that keeps the focus.
    pub fn open(gfx: &Gfx, place: Place, countdown: &Countdown) -> Result<Option<Self>> {
        let layout = Layout::beside(
            place.anchor,
            place.screen,
            place.edge,
            place.scale,
            (WIDTH, HEIGHT),
        )
        .ok_or_else(|| anyhow::anyhow!("no room for the clock's panel"))?;
        let today = Local::now().date_naive();
        let month = today.with_day(1).unwrap_or(today);
        let window = Window::new(gfx, layout.bounds)?;
        let (root, live) = draw(gfx, place.look, layout, month, today, countdown)?;
        window.target.SetRoot(&root)?;
        // SAFETY: Our own window.
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                window.hwnd,
                &HSTRING::from(system::long_date()),
            )?;
        }
        let mut panel = Self {
            window,
            place,
            layout,
            root,
            live,
            month,
            today,
            pressed: None,
            from_dock: place.edge.is_some(),
        };
        Ok(panel.window.show().then_some(panel))
    }

    pub fn hwnd(&self) -> HWND {
        self.window.hwnd
    }

    /// A button counts once it is pressed and let go of.
    pub fn action(&mut self, event: isize) -> Option<Action> {
        match event {
            CLOSE => Some(Action::Close),
            NEXT_HOURS => Some(Action::NextMonth),
            PREVIOUS_HOURS => Some(Action::PreviousMonth),
            TODAY => Some(Action::ThisMonth),
            down if down <= -16 => {
                self.pressed = hit(unpack(-16 - down), self.layout.scale);
                None
            }
            click if click >= 0 => {
                let hit = hit(unpack(click), self.layout.scale);
                hit.filter(|_| hit == self.pressed.take())
            }
            _ => None,
        }
    }

    pub fn update(&mut self, gfx: &Gfx, action: Action, countdown: &Countdown) -> Result<()> {
        self.month = turned(self.month, self.today, action);
        self.redraw(gfx, countdown)
    }

    pub fn tick(&mut self, gfx: &Gfx, countdown: &Countdown) -> Result<()> {
        let today = Local::now().date_naive();
        if today != self.today {
            self.today = today;
            return self.redraw(gfx, countdown);
        }
        // The new one first, so there is no moment without.
        let live = draw_live(gfx, self.place.look, self.layout.scale, &self.root, countdown)?;
        self.root.Children()?.Remove(&self.live)?;
        close_tree(&self.live);
        self.live = live;
        Ok(())
    }

    fn redraw(&mut self, gfx: &Gfx, countdown: &Countdown) -> Result<()> {
        let (root, live) = draw(
            gfx,
            self.place.look,
            self.layout,
            self.month,
            self.today,
            countdown,
        )?;
        self.window.target.SetRoot(&root)?;
        close_tree(&self.root);
        (self.root, self.live) = (root, live);
        Ok(())
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        close_tree(&self.root);
    }
}

fn turned(month: NaiveDate, today: NaiveDate, action: Action) -> NaiveDate {
    match action {
        Action::PreviousMonth => month.checked_sub_months(Months::new(1)),
        Action::NextMonth => month.checked_add_months(Months::new(1)),
        Action::ThisMonth => today.with_day(1),
        _ => None,
    }
    .unwrap_or(month)
}

/// The first of the 42 days shown for `month`, a week beginning on day `first`
/// counted from Monday.
fn first_shown(month: NaiveDate, first: u32) -> NaiveDate {
    let before = (month.weekday().num_days_from_monday() + 7 - first) % 7;
    month
        .checked_sub_days(Days::new(u64::from(before)))
        .unwrap_or(month)
}

fn hit(point: POINT, scale: f32) -> Option<Action> {
    let (x, y) = (point.x as f32 / scale, point.y as f32 / scale);
    let right = WIDTH - PAD;
    if (102.0..130.0).contains(&y) {
        return match x {
            x if (right - 60.0..right - 30.0).contains(&x) => Some(Action::PreviousMonth),
            x if (right - 30.0..right).contains(&x) => Some(Action::NextMonth),
            x if (PAD..right - 60.0).contains(&x) => Some(Action::ThisMonth),
            _ => None,
        };
    }
    if (COUNT..COUNT + BUTTON).contains(&y) {
        return match x {
            x if (PAD..PAD + BUTTON).contains(&x) => Some(Action::Less),
            x if (PAD + 110.0..PAD + 110.0 + BUTTON).contains(&x) => Some(Action::More),
            x if (right - 104.0..right).contains(&x) => Some(Action::Count),
            _ => None,
        };
    }
    None
}

fn ink(look: Look) -> (Ink, bool) {
    let light = Theme::for_popup_look(look).light;
    (if light { Ink::Dark } else { Ink::Light }, light)
}

fn painter<'a>(gfx: &'a Gfx, root: &'a ContainerVisual, scale: f32, ink: Ink) -> Painter<'a> {
    Painter {
        gfx,
        root,
        scale,
        ink,
        icons: Vec::new(),
    }
}

/// Returns the panel and the part of it that changes each second.
fn draw(
    gfx: &Gfx,
    look: Look,
    layout: Layout,
    month: NaiveDate,
    today: NaiveDate,
    countdown: &Countdown,
) -> Result<(ContainerVisual, ContainerVisual)> {
    let scale = layout.scale;
    let size = Vector2::new(WIDTH * scale, HEIGHT * scale);
    let root = Theme::for_popup_look(look).panel(gfx, size, 20.0 * scale, scale)?;
    let (ink, light) = ink(look);
    let shade = |alpha| {
        let part = if light { 0 } else { 255 };
        rgba(part, part, part, alpha)
    };
    let p = painter(gfx, &root, scale, ink);
    let inner = WIDTH - 2.0 * PAD;
    let right = WIDTH - PAD;
    p.text(&system::long_date(), (PAD, 65.0), inner, 12.0, false, 0.65)?;
    p.fill(PAD, 93.0, inner, 1.0, 0.0, shade(26))?;

    let date = |day: NaiveDate, picture| {
        system::date_as(day.year() as u16, day.month() as u16, day.day() as u16, picture)
    };
    let mut title = date(month, w!("MMMM yyyy"));
    if let Some(first) = title.chars().next() {
        title.replace_range(..first.len_utf8(), &first.to_uppercase().to_string());
    }
    p.text(&title, (PAD + 4.0, 107.0), inner - 70.0, 13.0, true, 1.0)?;
    for (x, arrow) in [(right - 58.0, "‹"), (right - 28.0, "›")] {
        p.fill(x, 103.0, 26.0, 26.0, 13.0, shade(24))?;
        p.centered(arrow, (x + 13.0, 102.0), 26.0, 18.0, false, 0.9)?;
    }

    let column = inner / 7.0;
    let start = first_shown(month, system::first_weekday());
    for (at, day) in start.iter_days().take(42).enumerate() {
        let x = PAD + (at % 7) as f32 * column + column / 2.0;
        if at < 7 {
            p.centered(&date(day, w!("ddd")), (x, 138.0), column, 10.5, true, 0.5)?;
        }
        let y = GRID + (at / 7) as f32 * ROW;
        let number = day.day().to_string();
        if day == today {
            p.fill(x - 13.0, y, 26.0, 26.0, 13.0, shade(240))?;
            let ink = if light { Ink::Light } else { Ink::Dark };
            painter(gfx, &root, scale, ink).centered(&number, (x, y + 5.0), column, 12.0, true, 1.0)?;
        } else {
            let opacity = if day.month() == month.month() { 0.95 } else { 0.3 };
            p.centered(&number, (x, y + 5.0), column, 12.0, false, opacity)?;
        }
    }

    p.fill(PAD, COUNT - 14.0, inner, 1.0, 0.0, shade(26))?;
    let counting = countdown.left().is_some();
    if !counting {
        for (x, sign) in [(PAD, "−"), (PAD + 110.0, "+")] {
            p.fill(x, COUNT, BUTTON, BUTTON, BUTTON / 2.0, shade(24))?;
            p.centered(sign, (x + BUTTON / 2.0, COUNT + 5.0), BUTTON, 17.0, false, 0.9)?;
        }
    }
    let (name, fill, ink) = if counting {
        (say("Durdur", "Stop"), shade(36), ink)
    } else {
        let ink = if light { Ink::Light } else { Ink::Dark };
        (say("Başlat", "Start"), shade(240), ink)
    };
    p.fill(right - 104.0, COUNT, 104.0, BUTTON, BUTTON / 2.0, fill)?;
    painter(gfx, &root, scale, ink).centered(
        name,
        (right - 52.0, COUNT + 8.5),
        96.0,
        12.5,
        true,
        1.0,
    )?;

    let live = draw_live(gfx, look, scale, &root, countdown)?;
    Ok((root, live))
}

fn draw_live(
    gfx: &Gfx,
    look: Look,
    scale: f32,
    root: &ContainerVisual,
    countdown: &Countdown,
) -> Result<ContainerVisual> {
    let live = gfx.compositor.CreateContainerVisual()?;
    live.SetSize(Vector2::new(WIDTH * scale, HEIGHT * scale))?;
    let p = painter(gfx, &live, scale, ink(look).0);
    let inner = WIDTH - 2.0 * PAD;
    p.text(&system::clock_time(true), (PAD, 14.0), inner, 36.0, true, 1.0)?;
    let text = countdown.text();
    if countdown.left().is_some() {
        p.text(&text, (PAD, COUNT + 1.0), 150.0, 22.0, true, 1.0)?;
    } else {
        p.centered(&text, (PAD + 72.0, COUNT + 8.0), 72.0, 13.0, true, 1.0)?;
    }
    root.Children()?.InsertAtTop(&live)?;
    Ok(live)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap_or_default()
    }

    #[test]
    fn a_month_begins_in_the_right_column() {
        // December 2026 begins on a Tuesday, February 2027 on a Monday.
        assert_eq!(first_shown(day(2026, 12, 1), 0), day(2026, 11, 30));
        assert_eq!(first_shown(day(2026, 12, 1), 6), day(2026, 11, 29));
        assert_eq!(first_shown(day(2027, 2, 1), 0), day(2027, 2, 1));
    }

    #[test]
    fn months_turn_over_the_year_and_back_to_today() {
        let (month, today) = (day(2026, 12, 1), day(2026, 12, 23));
        let next = turned(month, today, Action::NextMonth);
        assert_eq!(next, day(2027, 1, 1));
        assert_eq!(turned(next, today, Action::PreviousMonth), month);
        assert_eq!(turned(next, today, Action::ThisMonth), month);
        assert_eq!(turned(next, today, Action::More), next);
    }

    #[test]
    fn the_countdown_keeps_to_its_range_and_ends_once() {
        let mut countdown = Countdown::default();
        for _ in 0..100 {
            countdown.press(Action::Less);
        }
        assert_eq!(countdown.minutes, SHORTEST);
        for _ in 0..100 {
            countdown.press(Action::More);
        }
        assert_eq!(countdown.minutes, LONGEST);
        assert!(!countdown.ended());
        countdown.press(Action::Count);
        assert!(countdown.left() > Some(Duration::from_secs(239 * 60)));
        countdown.press(Action::Less);
        assert_eq!(countdown.minutes, LONGEST);
        assert!(!countdown.ended());
        countdown.until = Some(Instant::now());
        assert!(countdown.ended() && !countdown.ended());
    }

    #[test]
    fn buttons_are_where_they_are_drawn() {
        let at = |x: f32, y: f32| {
            hit(
                POINT {
                    x: (x * 1.5) as i32,
                    y: (y * 1.5) as i32,
                },
                1.5,
            )
        };
        assert_eq!(at(WIDTH - PAD - 45.0, 116.0), Some(Action::PreviousMonth));
        assert_eq!(at(WIDTH - PAD - 15.0, 116.0), Some(Action::NextMonth));
        assert_eq!(at(PAD + 17.0, COUNT + 17.0), Some(Action::Less));
        assert_eq!(at(PAD + 127.0, COUNT + 17.0), Some(Action::More));
        assert_eq!(at(WIDTH - PAD - 50.0, COUNT + 17.0), Some(Action::Count));
        assert_eq!(at(PAD + 40.0, GRID + 40.0), None);
    }
}
