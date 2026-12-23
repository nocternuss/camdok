//! The clock's panel: opening it over the Dock's clock or under the menu bar's,
//! its second hand and its countdown.
use super::{App, CLOCK_PANEL_TIMER, HIDE_DELAY_MS, HIDE_TIMER, MAIN_WINDOW};
use crate::clock::panel::{Action, Place};
use anyhow::Result;
use std::sync::atomic::Ordering;
use windows::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
    System::{Diagnostics::Debug::MessageBeep, SystemInformation::GetLocalTime},
    UI::WindowsAndMessaging::{
        KillTimer, MB_ICONASTERISK, PostMessageW, SetTimer, WM_APP,
    },
};

pub(super) const OPEN: u32 = WM_APP + 115;

/// Both halves of a point, also on a monitor left of the first one.
fn pack(x: i32, y: i32) -> isize {
    (i64::from(x as u32) | i64::from(y) << 32) as isize
}

fn unpack(at: isize) -> POINT {
    POINT {
        x: at as i32,
        y: (at as i64 >> 32) as i32,
    }
}

/// The clock of the menu bar `source` was clicked; it is at `x`, `y`.
pub(crate) fn signal(source: HWND, x: i32, y: i32) {
    // SAFETY: Posting two numbers to our own window.
    unsafe {
        let _ = PostMessageW(
            Some(HWND(MAIN_WINDOW.load(Ordering::Relaxed) as *mut _)),
            OPEN,
            WPARAM(source.0 as usize),
            LPARAM(pack(x, y)),
        );
    }
}

impl App {
    pub(super) fn clock_panel_from_bar(&mut self, at: isize) -> Result<()> {
        self.toggle_clock_panel(None, unpack(at))
    }

    /// Over `card`, or under `at` in the menu bar.
    pub(super) fn toggle_clock_panel(&mut self, card: Option<RECT>, at: POINT) -> Result<()> {
        if self.clock.panel.is_some() {
            self.close_clock_panel();
            return Ok(());
        }
        let Some(stage) = &self.stage else { return Ok(()) };
        let monitor = camdok_shell::system::monitor_at(at);
        let place = match card {
            Some(anchor) => Place {
                anchor,
                screen: stage.key.screen,
                edge: Some(stage.key.edge),
                scale: stage.scale,
                look: stage.key.look,
            },
            None => Place {
                anchor: RECT {
                    left: at.x,
                    top: at.y,
                    right: at.x,
                    bottom: at.y,
                },
                screen: monitor.as_ref().map_or(stage.key.screen, |monitor| monitor.screen),
                edge: None,
                scale: monitor.as_ref().map_or(stage.scale, |monitor| monitor.scale),
                look: stage.key.look,
            },
        };
        self.close_preview();
        self.close_group_view();
        self.close_folder_stack();
        self.clock.panel =
            crate::clock::panel::Panel::open(&self.gfx, place, &self.clock.countdown)?;
        self.arm_clock_panel();
        Ok(())
    }

    pub(super) fn close_clock_panel(&mut self) {
        if self.clock.panel.take().is_none() {
            return;
        }
        self.queue_weather_graphics_trim();
        self.arm_clock_panel();
        if self.config.hides_automatically() {
            // SAFETY: Our own window, on its thread.
            unsafe {
                SetTimer(Some(self.input), HIDE_TIMER, HIDE_DELAY_MS, None);
            }
        }
    }

    /// Returns whether `source` is the panel.
    pub(super) fn clock_panel_event(&mut self, source: HWND, event: isize) -> Result<bool> {
        let Some(panel) = &mut self.clock.panel else { return Ok(false) };
        if panel.hwnd() != source {
            return Ok(false);
        }
        match panel.action(event) {
            None => {}
            Some(Action::Close) => self.close_clock_panel(),
            Some(action) => {
                self.clock.countdown.press(action);
                panel.update(&self.gfx, action, &self.clock.countdown)?;
                self.arm_clock_panel();
            }
        }
        Ok(true)
    }

    pub(super) fn clock_panel_tick(&mut self) -> Result<()> {
        let ended = self.clock.countdown.ended();
        if ended {
            crate::edge_light::music(true);
            // SAFETY: Plays the sound set in Windows for this.
            unsafe {
                let _ = MessageBeep(MB_ICONASTERISK);
            }
        }
        self.arm_clock_panel();
        if let Some(panel) = &mut self.clock.panel {
            if ended {
                // Its button starts again.
                panel.update(&self.gfx, Action::Count, &self.clock.countdown)?;
            }
            panel.tick(&self.gfx, &self.clock.countdown)?;
        }
        Ok(())
    }

    /// Once a second while it shows; else only as the countdown ends.
    fn arm_clock_panel(&self) {
        let wait = if self.clock.panel.is_some() {
            // SAFETY: Returns the local time by value.
            let now = unsafe { GetLocalTime() };
            Some(1_010 - u32::from(now.wMilliseconds).min(1_000))
        } else {
            self.clock
                .countdown
                .left()
                .map(|left| u32::try_from(left.as_millis()).unwrap_or(u32::MAX / 2) + 10)
        };
        // SAFETY: Our own window, on its thread; the same id replaces it.
        unsafe {
            match wait {
                Some(wait) => {
                    SetTimer(Some(self.input), CLOCK_PANEL_TIMER, wait, None);
                }
                None => {
                    let _ = KillTimer(Some(self.input), CLOCK_PANEL_TIMER);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_click_keeps_its_place_on_every_monitor() {
        for (x, y) in [(0, 0), (1900, 12), (-1200, 14), (300, -1066), (-5, -7)] {
            let at = super::unpack(super::pack(x, y));
            assert_eq!((at.x, at.y), (x, y));
        }
    }
}
