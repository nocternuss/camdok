//! The time and date in the Dock (issue #159): a card beside the weather,
//! in the same retained window (`weather::Card`). The app redraws it once a
//! minute, on the minute (`app/clock.rs`), or once a second with seconds on.
pub mod panel;

use crate::{
    gfx::{Gfx, Ink},
    weather::{Face as Paint, Key, label},
};
use anyhow::Result;
use camdok_config::{ClockHours, Config, DockClockStyle};
use camdok_shell::system;
use windows::{
    UI::{Color, Composition::ContainerVisual},
    core::w,
};
use windows_numerics::Vector2;

/// The user's choices for the clock.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Options {
    pub style: DockClockStyle,
    pub hours: ClockHours,
    pub date: bool,
    pub seconds: bool,
}

impl Options {
    pub fn of(config: &Config) -> Self {
        Self {
            style: config.dock_clock_style,
            hours: config.dock_clock_hours,
            date: config.dock_clock_date,
            seconds: config.dock_clock_seconds,
        }
    }

    /// A number that changes with the time shown (`stamp`) and with every
    /// choice, so the card is drawn again exactly when it looks different.
    pub fn revision(self, stamp: u64) -> u64 {
        let style = match self.style {
            DockClockStyle::Glass => 0,
            DockClockStyle::Black => 1,
            DockClockStyle::White => 2,
        };
        let hours = match self.hours {
            ClockHours::Auto => 0,
            ClockHours::Twelve => 1,
            ClockHours::TwentyFour => 2,
        };
        stamp << 6 | style << 4 | hours << 2 | u64::from(self.date) << 1 | u64::from(self.seconds)
    }
}

/// The clock's tile and the ink on it: white, black or clear, never tinted.
fn tile(style: DockClockStyle, light: bool) -> (Color, Ink) {
    let (alpha, shade, ink) = match (style, light) {
        (DockClockStyle::Black, _) => (225, 8, Ink::Light),
        (DockClockStyle::White, _) => (235, 238, Ink::Dark),
        (DockClockStyle::Glass, true) => (120, 255, Ink::Dark),
        (DockClockStyle::Glass, false) => (26, 255, Ink::Light),
    };
    let color = Color {
        A: alpha,
        R: shade,
        G: shade,
        B: shade,
    };
    (color, ink)
}

/// The clock as it reads now.
pub struct Face {
    options: Options,
    time: String,
    marker: String,
    /// "Mar 8 dic" beside the weather; "8 dic." on a narrow side Dock.
    date: String,
    /// What a screen reader reads with the time: the full date.
    long_date: String,
}

impl Face {
    pub fn now(compact: bool, options: Options) -> Self {
        let picture = if compact {
            w!("d MMM")
        } else {
            w!("ddd d MMM")
        };
        let twenty_four = match options.hours {
            ClockHours::Auto => None,
            ClockHours::Twelve => Some(false),
            ClockHours::TwentyFour => Some(true),
        };
        let lines = system::clock_lines_as(picture, twenty_four, options.seconds);
        Self {
            options,
            time: lines.time,
            marker: lines.marker,
            // "ma. 8 dic." reads as "Ma 8 dic": abbreviations need no dots
            // in a label of their own.
            date: lines.date.replace('.', ""),
            long_date: system::long_date(),
        }
    }
}

impl Paint for Face {
    fn paint(&self, gfx: &Gfx, key: Key, root: &ContainerVisual, size: Vector2) -> Result<()> {
        let (width, height) = (size.X, size.Y);
        let (color, ink) = tile(self.options.style, key.look.light);
        let back = gfx.compositor.CreateSpriteVisual()?;
        back.SetSize(size)?;
        back.SetBrush(&gfx.compositor.CreateColorBrushWithColor(color)?)?;
        root.Children()?.InsertAtTop(&back)?;

        let compact = key.placement.compact;
        let u = if compact { width } else { height } / 48.0;
        let room = (width - 8.0 * u).max(1.0);
        let fit = |text: &str, font: f32, bold: bool, room: f32| {
            gfx.text_brush_fitted(text, u, font, bold, ink, room.max(1.0))
        };
        if compact {
            // Stacked and centred: time, then the marker, then the date.
            // Seconds make the time too long for its usual size.
            let font = if self.options.seconds { 10.0 } else { 15.0 };
            let mut lines = vec![(fit(&self.time, font, true, room)?, 1.0)];
            if !self.marker.is_empty() {
                lines.push((fit(&self.marker, 9.0, false, room)?, 0.8));
            }
            if self.options.date {
                lines.push((fit(&self.date, 10.0, false, room)?, 0.78));
            }
            let gap = 1.0 * u;
            let total: f32 = lines.iter().map(|(line, _)| line.height).sum::<f32>()
                + gap * (lines.len() - 1) as f32;
            let mut y = ((height - total) / 2.0).max(0.0);
            for (line, opacity) in lines {
                let (x, h) = (((width - line.width) / 2.0).max(0.0), line.height);
                label(gfx, root, line, x, y, opacity)?;
                y += h + gap;
            }
        } else {
            // One centred row: the time, its marker, then the date.
            let time = fit(&self.time, 19.0, true, room)?;
            let mut left = room - time.width;
            let mut row = vec![(time, 0.0, 1.0)];
            if !self.marker.is_empty() {
                let marker = fit(&self.marker, 11.0, false, left - 3.0 * u)?;
                left -= marker.width + 3.0 * u;
                row.push((marker, 3.0 * u, 0.8));
            }
            if self.options.date {
                row.push((fit(&self.date, 13.0, false, left - 10.0 * u)?, 10.0 * u, 0.8));
            }
            let total: f32 = row.iter().map(|(line, space, _)| line.width + space).sum();
            let mut x = ((width - total) / 2.0).max(0.0);
            for (line, space, opacity) in row {
                x += space;
                let (y, w) = (((height - line.height) / 2.0).max(0.0), line.width);
                label(gfx, root, line, x, y, opacity)?;
                x += w;
            }
        }
        Ok(())
    }

    fn caption(&self, _key: Key) -> String {
        if self.marker.is_empty() {
            format!("{}, {}", self.time, self.long_date)
        } else {
            format!("{} {}, {}", self.time, self.marker, self.long_date)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Face, Options};
    use crate::{
        appearance::{Look, Material},
        gfx::Gfx,
        weather::{Card, Key, Placement},
    };
    use anyhow::Result;
    use windows::Win32::{
        Foundation::RECT,
        System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        },
    };

    #[test]
    fn every_choice_and_every_tick_draws_the_clock_again() {
        use camdok_config::{ClockHours, DockClockStyle};
        let base = Options::default();
        let shown = [
            base.revision(7),
            base.revision(8),
            Options { date: true, ..base }.revision(7),
            Options {
                seconds: true,
                ..base
            }
            .revision(7),
            Options {
                style: DockClockStyle::White,
                ..base
            }
            .revision(7),
            Options {
                style: DockClockStyle::Black,
                ..base
            }
            .revision(7),
            Options {
                hours: ClockHours::Twelve,
                ..base
            }
            .revision(7),
            Options {
                hours: ClockHours::TwentyFour,
                ..base
            }
            .revision(7),
        ];
        let distinct: std::collections::HashSet<_> = shown.iter().collect();
        assert_eq!(distinct.len(), shown.len());
    }

    #[test]
    fn the_clock_tile_is_never_tinted() {
        use camdok_config::DockClockStyle::{Black, Glass, White};
        for style in [Black, Glass, White] {
            for light in [false, true] {
                let (color, _) = super::tile(style, light);
                assert!(color.R == color.G && color.G == color.B);
            }
        }
    }

    /// Draws the four clocks (wide and narrow, dark and light) at the top
    /// left of the screen; with `CAMDOK_CLOCK_SHOT` set they stay a moment
    /// to be captured.
    #[test]
    #[ignore = "native: draws on screen"]
    fn native_clock_cards_draw_the_time_and_date() -> Result<()> {
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let scale = 1.5;

        let mut cards = Vec::new();
        let mut x = 40;
        for light in [false, true] {
            for compact in [false, true] {
                let (width, height) = if compact { (48.0, 72.0) } else { (153.6, 48.0) };
                let bounds = RECT {
                    left: x,
                    top: 40,
                    right: x + (width * scale) as i32,
                    bottom: 40 + (height * scale) as i32,
                };
                x = bounds.right + 20;
                let key = Key {
                    placement: Placement { bounds, compact },
                    screen: RECT {
                        left: 0,
                        top: 0,
                        right: 4000,
                        bottom: 4000,
                    },
                    look: Look {
                        material: Material::Standard,
                        light,
                        glass: crate::appearance::Glass::Blurred,
                    },
                    scale,
                    revision: 0,
                    language: camdok_config::Language::Es,
                    temperature_unit: Default::default(),
                    style: Default::default(),
                };
                let face = Face::now(
                    compact,
                    Options {
                        date: true,
                        ..Default::default()
                    },
                );
                assert!(!face.time.is_empty() && !face.date.is_empty());
                cards.push(Card::new(&gfx, key, &face)?);
            }
        }
        if std::env::var_os("CAMDOK_CLOCK_SHOT").is_some() {
            use windows::Win32::UI::WindowsAndMessaging::{
                DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
            };
            // The compositor commits on this thread's messages.
            let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
            while std::time::Instant::now() < until {
                let mut msg = MSG::default();
                // SAFETY: Pumps this thread's own queue.
                unsafe {
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(16));
            }
        }
        drop(cards);
        Ok(())
    }
}
