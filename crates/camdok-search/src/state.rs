//! What the launcher shows while it is open.

use crate::launchpad::{self, Area, Lens, Popup, SEARCH_TOP, Screen, Slot};
use crate::search::Entry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// The button is down on it.
    Pressed,
    /// Its menu is open.
    Open,
    /// Let go, on its way back.
    Dropping,
}

/// How long a let go icon takes to settle back.
pub const DROP_MS: u32 = 220;
/// How long the button is held on an item before its menu opens.
pub const HOLD_MS: u32 = 450;

pub struct Launch {
    /// The screen's size, in device independent pixels.
    pub width: f32,
    pub height: f32,
    /// Round icons in staggered rows. They have no sections: the pinned apps
    /// come first among `apps`.
    pub watch: bool,
    pub pinned: Vec<Entry>,
    /// Files opened lately, each with when.
    pub recommended: Vec<(Entry, String)>,
    pub apps: Vec<Entry>,
    pub page: usize,
    /// How far the watch's one page has scrolled down.
    pub scroll: f32,
    pub selected: Option<Slot>,
    pub popup: Option<Popup>,
    /// The menu item waiting for a second click.
    pub confirming: Option<usize>,
    pub user: String,
    /// Hidden apps are listed, to bring them back.
    pub show_hidden: bool,
    /// The app whose icon is off its place on the grid.
    pub hold: Option<(Slot, Held)>,
}

impl Launch {
    pub fn screen(&self) -> Screen {
        if self.watch {
            return launchpad::honeycomb(self.width, self.height, self.apps.len());
        }
        launchpad::screen(
            self.width,
            self.height,
            self.pinned.len(),
            self.recommended.len(),
            self.apps.len(),
            self.page,
        )
    }

    /// What the watch's page is seen through. `None` for the grid.
    pub fn lens(&self) -> Option<Lens> {
        self.watch.then(|| Lens::new(self.width, self.height))
    }

    /// What is under a point of the screen, wherever the page has scrolled.
    pub fn at(&self, x: f32, y: f32) -> Option<Slot> {
        let screen = self.screen();
        let Some(lens) = self.lens() else {
            return screen.at(x, y);
        };
        let shown = |slot, area| match slot {
            Slot::App(_) => lens.through(area, self.scroll),
            _ => Some(area),
        };
        screen
            .cells
            .iter()
            .find(|&&(slot, area)| shown(slot, area).is_some_and(|area| area.contains(x, y)))
            .map(|&(slot, _)| slot)
    }

    /// Where `slot` shows now.
    pub fn area(&self, slot: Slot) -> Option<Area> {
        let area = self.screen().area(slot)?;
        match self.lens() {
            Some(lens) => lens.through(area, self.scroll),
            None => Some(area),
        }
    }

    /// Scrolls the watch's page. `false` when it was at that end already.
    pub fn scroll_to(&mut self, to: f32) -> bool {
        let Some(lens) = self.lens() else {
            return false;
        };
        let to = to.clamp(0.0, lens.end(&self.screen().cells));
        let moved = to != self.scroll;
        self.scroll = to;
        moved
    }

    /// Scrolls just far enough for the app chosen with the keys to be whole.
    pub fn follow_selected(&mut self) {
        let Some(lens) = self.lens() else {
            return;
        };
        let Some(area) = self.selected.and_then(|slot| self.screen().area(slot)) else {
            return;
        };
        let y = area.top + area.height / 2.0 - lens.middle.1;
        let room = lens.half.1 * Lens::FROM;
        self.scroll_to(self.scroll.clamp(y - room, y + room));
    }

    /// Where the results panel of a search goes.
    pub fn panel_origin(&self, panel_width: f32) -> (f32, f32) {
        ((self.width - panel_width) / 2.0, SEARCH_TOP - 8.0)
    }

    pub fn entry(&self, slot: Slot) -> Option<&Entry> {
        match slot {
            Slot::Pinned(i) => self.pinned.get(i),
            Slot::Recommended(i) => self.recommended.get(i).map(|(entry, _)| entry),
            Slot::App(i) => self.apps.get(i),
            _ => None,
        }
    }

    pub fn turn(&mut self, pages: isize) {
        if let Some(lens) = self.lens() {
            self.scroll_to(self.scroll + pages as f32 * lens.half.1 * 1.5);
        } else {
            let last = self.screen().pages.saturating_sub(1);
            self.page = self.page.saturating_add_signed(pages).min(last);
        }
        self.selected = None;
        self.hold = None;
    }

    /// Lets go of the icon whose menu has closed, or which was `released`
    /// before one opened. `true` if it now has to settle back.
    pub fn let_go(&mut self, released: bool) -> bool {
        let Some((slot, held)) = self.hold else {
            return false;
        };
        let closed = held == Held::Open && self.popup.is_none();
        if !closed && !(released && held == Held::Pressed) {
            return false;
        }
        self.hold = Some((slot, Held::Dropping));
        // No highlight appears around it until the pointer moves again.
        self.selected = None;
        true
    }
}
