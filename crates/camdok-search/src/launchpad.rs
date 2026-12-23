//! The full-screen launcher: what it lists and where everything goes. The
//! sections are those of the Start menu (Pinned, Recommended, All apps, the
//! user and the power button) in the shape of macOS's Launchpad.

use std::path::{Path, PathBuf};

use crate::search::{Entry, Kind};
use crate::uninstall::Removal;

/// The key under which the large icon of `target` is asked for and kept.
pub fn large(target: &str) -> String {
    format!("{LARGE}{target}")
}

pub const LARGE: &str = "large|";

const ICON: f32 = 72.0;
const CELL_WIDTH: f32 = 140.0;
const CELL_HEIGHT: f32 = 122.0;
const MAX_COLUMNS: usize = 8;
const SIDE: f32 = 80.0;
pub const SEARCH_TOP: f32 = 52.0;
const SEARCH_WIDTH: f32 = 360.0;
const SEARCH_HEIGHT: f32 = 40.0;
const CONTENT_TOP: f32 = 116.0;
const HEADER: f32 = 30.0;
const RECOMMENDED_HEIGHT: f32 = 52.0;
const RECOMMENDED_COLUMNS: usize = 3;
/// The watch's round icons, how far apart they are in a row and how far one
/// row is below another: touching neighbours would form even triangles.
pub const WATCH_ICON: f32 = 104.0;
const WATCH_PITCH: f32 = 122.0;
const WATCH_ROW: f32 = 106.0;
const WATCH_COLUMNS: usize = 11;
/// Below the search field and the name of the app pointed at.
const WATCH_TOP: f32 = 146.0;
/// Where that name goes.
pub const WATCH_NAME: (f32, f32) = (100.0, 128.0);
/// The glass launcher: a bar to type in and, below it, one panel of apps.
const GLASS_WIDTH: f32 = 908.0;
const GLASS_SIDE: f32 = 40.0;
pub const GLASS_BAR: f32 = 56.0;
const GLASS_GAP: f32 = 12.0;
const GLASS_TALL: f32 = 572.0;
pub const GLASS_CORNER: f32 = 28.0;
const GLASS_INSET: f32 = 22.0;
const GLASS_CELL: (f32, f32) = (116.0, 108.0);
const GLASS_COLUMNS: usize = 7;
const GLASS_ICON: f32 = 60.0;
/// The row of categories, and the line between the pinned apps and the rest.
const GLASS_CHIPS: f32 = 56.0;
const GLASS_CHIP: (f32, f32) = (116.0, 30.0);
const GLASS_RULE: f32 = 18.0;
const GLASS_POWER: f32 = 36.0;
/// Left free at the bottom for the page dots and the dock.
const BOTTOM: f32 = 150.0;
const FOOTER: f32 = 44.0;
/// The most the user's name takes, its picture included.
const USER_WIDTH: f32 = 320.0;
const POPUP_WIDTH: f32 = 300.0;
const POPUP_ROW: f32 = 36.0;
pub const POPUP_PADDING: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Search,
    Pinned(usize),
    Recommended(usize),
    App(usize),
    Page(usize),
    User,
    Power,
    /// A category of the glass launcher, by its place among those shown.
    Chip(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.left + self.width && y >= self.top && y < self.top + self.height
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heading {
    Pinned,
    Recommended,
    AllApps,
}

/// One page of the launcher.
#[derive(Default)]
pub struct Screen {
    pub cells: Vec<(Slot, Area)>,
    pub headings: Vec<(Heading, Area)>,
    pub pages: usize,
    /// Where the glass launcher draws its line.
    pub rule: Option<f32>,
}

impl Screen {
    pub fn at(&self, x: f32, y: f32) -> Option<Slot> {
        self.cells
            .iter()
            .find(|(_, area)| area.contains(x, y))
            .map(|&(slot, _)| slot)
    }

    pub fn area(&self, slot: Slot) -> Option<Area> {
        self.cells
            .iter()
            .find(|&&(s, _)| s == slot)
            .map(|&(_, area)| area)
    }

    /// Where the arrow keys go from `from`: the nearest thing that can be
    /// opened in the direction `(dx, dy)`.
    pub fn neighbour(&self, from: Option<Slot>, dx: i32, dy: i32) -> Option<Slot> {
        let openable =
            |slot: &Slot| matches!(slot, Slot::Pinned(_) | Slot::Recommended(_) | Slot::App(_));
        let Some(area) = from.and_then(|slot| self.area(slot)) else {
            return self.cells.iter().map(|&(s, _)| s).find(openable);
        };
        let middle = |a: Area| (a.left + a.width / 2.0, a.top + a.height / 2.0);
        let (x, y) = middle(area);
        self.cells
            .iter()
            .filter(|(slot, _)| openable(slot))
            .filter_map(|&(slot, other)| {
                let (ox, oy) = middle(other);
                let along = (ox - x) * dx as f32 + (oy - y) * dy as f32;
                let across = ((ox - x) * dy as f32).abs() + ((oy - y) * dx as f32).abs();
                // Left and right stay in their row.
                let allowed = along > 1.0 && (dx == 0 || across < 1.0);
                allowed.then_some((slot, along + across / 4.0))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(slot, _)| slot)
            .or(from)
    }
}

/// Lays out page `page` on a screen `width` by `height`.
pub fn screen(
    width: f32,
    height: f32,
    pinned: usize,
    recommended: usize,
    apps: usize,
    page: usize,
) -> Screen {
    let columns = (((width - 2.0 * SIDE) / CELL_WIDTH) as usize).clamp(1, MAX_COLUMNS);
    let grid = columns as f32 * CELL_WIDTH;
    let left = (width - grid) / 2.0;
    let area = |left, top, width, height| Area {
        left,
        top,
        width,
        height,
    };
    let cell = |index: usize, top: f32| {
        area(
            left + (index % columns) as f32 * CELL_WIDTH,
            top + (index / columns) as f32 * CELL_HEIGHT,
            CELL_WIDTH,
            CELL_HEIGHT,
        )
    };
    let bottom = height - BOTTOM;

    let mut screen = Screen::default();
    screen.cells.push(search_cell(width));

    // The first page opens with the pinned and recommended sections, two
    // rows of each where the screen is tall enough, as Start shows them.
    let rows = if height < 860.0 { 1 } else { 2 };
    let pinned = pinned.min(rows * columns);
    let pinned_height = pinned.div_ceil(columns) as f32 * CELL_HEIGHT;
    let recommended = recommended.min(rows * RECOMMENDED_COLUMNS);
    let mut y = CONTENT_TOP;
    if pinned > 0 {
        y += HEADER + pinned_height;
    }
    if recommended > 0 {
        y += HEADER + recommended.div_ceil(RECOMMENDED_COLUMNS) as f32 * RECOMMENDED_HEIGHT;
    }
    let first_top = y + HEADER;
    let fitting = |top: f32| (((bottom - top) / CELL_HEIGHT).max(0.0) as usize) * columns;
    // On a small screen the first page may hold no more than its sections.
    let first = fitting(first_top);
    let later = fitting(CONTENT_TOP + HEADER).max(columns);
    screen.pages = 1 + apps.saturating_sub(first).div_ceil(later);
    let page = page.min(screen.pages - 1);

    let heading = |top| area(left + 16.0, top, grid - 32.0, HEADER);
    let mut y = CONTENT_TOP;
    if page == 0 {
        if pinned > 0 {
            screen.headings.push((Heading::Pinned, heading(y)));
            y += HEADER;
            screen
                .cells
                .extend((0..pinned).map(|i| (Slot::Pinned(i), cell(i, y))));
            y += pinned_height;
        }
        if recommended > 0 {
            screen.headings.push((Heading::Recommended, heading(y)));
            y += HEADER;
            let wide = grid / RECOMMENDED_COLUMNS as f32;
            screen.cells.extend((0..recommended).map(|i| {
                let place = area(
                    left + (i % RECOMMENDED_COLUMNS) as f32 * wide,
                    y + (i / RECOMMENDED_COLUMNS) as f32 * RECOMMENDED_HEIGHT,
                    wide,
                    RECOMMENDED_HEIGHT,
                );
                (Slot::Recommended(i), place)
            }));
            y += recommended.div_ceil(RECOMMENDED_COLUMNS) as f32 * RECOMMENDED_HEIGHT;
        }
    }
    let (start, count) = match page {
        0 => (0, first),
        _ => (first + (page - 1) * later, later),
    };
    let shown = apps.saturating_sub(start).min(count);
    if shown > 0 || page > 0 {
        screen.headings.push((Heading::AllApps, heading(y)));
    }
    y += HEADER;
    screen
        .cells
        .extend((0..shown).map(|i| (Slot::App(start + i), cell(i, y))));

    add_footer(&mut screen, width, bottom);
    screen
}

fn search_cell(width: f32) -> (Slot, Area) {
    let area = Area {
        left: (width - SEARCH_WIDTH) / 2.0,
        top: SEARCH_TOP,
        width: SEARCH_WIDTH,
        height: SEARCH_HEIGHT,
    };
    (Slot::Search, area)
}

/// How many of the watch's icons a wide row holds.
fn watch_columns(width: f32) -> usize {
    (((width - 2.0 * SIDE) / WATCH_PITCH) as usize).clamp(2, WATCH_COLUMNS)
}

/// Lays the apps out as a watch does: round icons in staggered rows, one more
/// in every other row, each resting between two of the row above. They all go
/// on one page, which may reach far below the screen: `Lens` says what shows.
pub fn honeycomb(width: f32, height: f32, apps: usize) -> Screen {
    let bottom = height - BOTTOM;
    let wide = watch_columns(width);
    let mut screen = Screen {
        pages: 1,
        ..Screen::default()
    };
    screen.cells.push(search_cell(width));
    // Before the icons, which scroll beneath them.
    add_footer(&mut screen, width, bottom);

    let mut placed = 0;
    let mut row = 0;
    while placed < apps {
        let holds = if row % 2 == 0 { wide - 1 } else { wide };
        let count = holds.min(apps - placed);
        // A last row that is not full still rests between those above.
        let skipped = (holds - count) / 2;
        let left = (width - holds as f32 * WATCH_PITCH) / 2.0 + skipped as f32 * WATCH_PITCH;
        screen.cells.extend((0..count).map(|i| {
            let area = Area {
                left: left + i as f32 * WATCH_PITCH,
                top: WATCH_TOP + row as f32 * WATCH_ROW,
                width: WATCH_PITCH,
                height: WATCH_ROW,
            };
            (Slot::App(placed + i), area)
        }));
        placed += count;
        row += 1;
    }
    // A few apps sit in the middle.
    let spare = ((bottom - WATCH_TOP - row as f32 * WATCH_ROW) / 2.0).max(0.0);
    for (slot, area) in &mut screen.cells {
        if matches!(slot, Slot::App(_)) {
            area.top += spare;
        }
    }
    screen
}

/// How the watch's page looks through the screen: icons are whole in the
/// middle, and shrink, draw together and fade towards the edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    pub middle: (f32, f32),
    /// From the middle to the edges.
    pub half: (f32, f32),
}

impl Lens {
    /// How much being off to the side counts, next to being high or low.
    pub const ACROSS: f32 = 0.16;
    /// An icon starts to shrink this far out, 1 being the edge, and over
    /// `REACH` more loses `DEEP` of its size.
    pub const FROM: f32 = 0.7;
    pub const REACH: f32 = 0.5;
    pub const DEEP: f32 = 0.8;
    /// It is gone at `END`, having faded over the last `FADE`.
    pub const END: f32 = 1.1;
    pub const FADE: f32 = 0.16;
    /// How far an icon moves in for all of its size.
    pub const PULL: f32 = 60.0;

    pub fn new(width: f32, height: f32) -> Self {
        let bottom = (height - BOTTOM).max(WATCH_TOP + WATCH_ROW);
        Self {
            middle: (width / 2.0, (WATCH_TOP + bottom) / 2.0),
            half: (
                watch_columns(width) as f32 * WATCH_PITCH / 2.0,
                (bottom - WATCH_TOP) / 2.0,
            ),
        }
    }

    /// Where `area` shows once the page has scrolled by `scroll`. `None` when
    /// it has all but faded.
    pub fn through(&self, area: Area, scroll: f32) -> Option<Area> {
        let x = area.left + area.width / 2.0;
        let y = area.top + area.height / 2.0 - scroll;
        let across = (x - self.middle.0) / self.half.0;
        let along = (y - self.middle.1) / self.half.1;
        let far = (along * along + Self::ACROSS * across * across).sqrt();
        if (Self::END - far) / Self::FADE < 0.25 {
            return None;
        }
        let shrunk = ((far - Self::FROM) / Self::REACH).clamp(0.0, 1.0);
        let size = 1.0 - Self::DEEP * shrunk * shrunk;
        let pull = (1.0 - size) * Self::PULL;
        let (width, height) = (area.width * size, area.height * size);
        Some(Area {
            left: x - across * pull - width / 2.0,
            top: y - along * pull - height / 2.0,
            width,
            height,
        })
    }

    /// How far a page of `cells` scrolls.
    pub fn end(&self, cells: &[(Slot, Area)]) -> f32 {
        cells
            .iter()
            .filter(|(slot, _)| matches!(slot, Slot::App(_)))
            .map(|(_, area)| area.top + area.height - self.middle.1 - self.half.1)
            .fold(0.0, f32::max)
    }
}

/// Where the glass launcher's parts go on a screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    pub bar: Area,
    pub panel: Area,
    /// What of the panel the sheet of apps scrolls in.
    pub view: Area,
    columns: usize,
}

impl Glass {
    pub fn new(width: f32, height: f32, chips: bool) -> Self {
        let wide = (width - 2.0 * GLASS_SIDE).min(GLASS_WIDTH);
        let left = ((width - wide) / 2.0).round();
        let above = GLASS_BAR + GLASS_GAP;
        let room = height - BOTTOM - GLASS_SIDE - above;
        let tall = room.clamp(GLASS_CELL.1 * 2.0, GLASS_TALL);
        let top = (GLASS_SIDE + ((room - tall) / 2.0).max(0.0)).round();
        let area = |left, top, width, height| Area {
            left,
            top,
            width,
            height,
        };
        let panel = area(left, top + above, wide, tall);
        let head = if chips { GLASS_CHIPS } else { GLASS_INSET };
        Self {
            bar: area(left, top, wide, GLASS_BAR),
            panel,
            view: area(
                left + GLASS_INSET,
                panel.top + head,
                wide - 2.0 * GLASS_INSET,
                tall - head,
            ),
            columns: (((wide - 2.0 * GLASS_INSET) / GLASS_CELL.0) as usize)
                .clamp(2, GLASS_COLUMNS),
        }
    }

    /// The most a search's results may take, from the top of the bar.
    pub fn room(&self) -> f32 {
        self.panel.top + self.panel.height - self.bar.top
    }

    /// All of it on the screen: left, top, width and height in whole pixels.
    pub fn pixels(&self, scale: f32) -> (i32, i32, i32, i32) {
        let left = (self.bar.left * scale).floor() as i32;
        let top = (self.bar.top * scale).floor() as i32;
        let right = ((self.bar.left + self.bar.width) * scale).ceil() as i32;
        let bottom = ((self.bar.top + self.room()) * scale).ceil() as i32;
        (left, top, right - left, bottom - top)
    }

    /// Everything in its place before any scrolling.
    pub fn screen(&self, pinned: usize, apps: usize, chips: usize) -> Screen {
        let mut screen = Screen {
            pages: 1,
            ..Screen::default()
        };
        let bar = self.bar;
        let spare = (bar.height - GLASS_POWER) / 2.0;
        // Before the bar it is on.
        screen.cells.push((
            Slot::Power,
            Area {
                left: bar.left + bar.width - spare - GLASS_POWER,
                top: bar.top + spare,
                width: GLASS_POWER,
                height: GLASS_POWER,
            },
        ));
        screen.cells.push((Slot::Search, bar));
        let gap = 8.0;
        let each = ((self.view.width - gap * chips.saturating_sub(1) as f32)
            / chips.max(1) as f32)
            .min(GLASS_CHIP.0);
        screen.cells.extend((0..chips).map(|i| {
            let area = Area {
                left: self.view.left + i as f32 * (each + gap),
                top: self.panel.top + (GLASS_CHIPS - GLASS_CHIP.1) / 2.0,
                width: each,
                height: GLASS_CHIP.1,
            };
            (Slot::Chip(i), area)
        }));

        let wide = self.view.width / self.columns as f32;
        let cell = |index: usize, top: f32| Area {
            left: self.view.left + (index % self.columns) as f32 * wide,
            top: top + (index / self.columns) as f32 * GLASS_CELL.1,
            width: wide,
            height: GLASS_CELL.1,
        };
        let mut top = self.view.top;
        // One row of them; the rest are among all apps like any other.
        let pinned = pinned.min(self.columns);
        if pinned > 0 {
            screen
                .cells
                .extend((0..pinned).map(|i| (Slot::Pinned(i), cell(i, top))));
            top += GLASS_CELL.1;
            screen.rule = Some(top + 4.0);
            top += GLASS_RULE;
        }
        screen
            .cells
            .extend((0..apps).map(|i| (Slot::App(i), cell(i, top))));
        screen
    }

    /// How tall the sheet is.
    pub fn tall(&self, cells: &[(Slot, Area)]) -> f32 {
        cells
            .iter()
            .filter(|(slot, _)| matches!(slot, Slot::Pinned(_) | Slot::App(_)))
            .map(|(_, area)| area.top + area.height - self.view.top)
            .fold(0.0, f32::max)
            + 8.0
    }

    pub fn end(&self, cells: &[(Slot, Area)]) -> f32 {
        (self.tall(cells) - self.view.height).max(0.0)
    }

    /// Where an app's cell shows, and `None` once it is out of view.
    pub fn through(&self, area: Area, scroll: f32) -> Option<Area> {
        let top = area.top - scroll;
        let (from, to) = (self.view.top, self.view.top + self.view.height);
        (top + area.height > from && top < to).then_some(Area { top, ..area })
    }

    pub fn icon_in(area: Area) -> Area {
        Area {
            left: area.left + (area.width - GLASS_ICON) / 2.0,
            top: area.top + 10.0,
            width: GLASS_ICON,
            height: GLASS_ICON,
        }
    }
}

/// Where the icon is in an app's cell.
pub fn icon_in(area: Area, watch: bool) -> Area {
    let (side, top) = if watch {
        // The cell shrinks towards the edges of the screen, and the icon with it.
        let side = area.width * WATCH_ICON / WATCH_PITCH;
        (side, (area.height - side) / 2.0)
    } else {
        (ICON, 10.0)
    };
    Area {
        left: area.left + (area.width - side) / 2.0,
        top: area.top + top,
        width: side,
        height: side,
    }
}

/// The page dots, the user and the power button.
fn add_footer(screen: &mut Screen, width: f32, bottom: f32) {
    let area = |left, top, width, height| Area {
        left,
        top,
        width,
        height,
    };
    let dot = 22.0;
    let dots = if screen.pages > 1 { screen.pages } else { 0 };
    let from = (width - dots as f32 * dot) / 2.0;
    screen.cells.extend((0..dots).map(|i| {
        let place = area(from + i as f32 * dot, bottom + 10.0, dot, dot);
        (Slot::Page(i), place)
    }));
    // The user and the power button share the dots' row, above the dock,
    // which stays in front of the launcher along the bottom.
    let footer = bottom + 10.0 + (dot - FOOTER) / 2.0;
    let user = (from - 32.0 - 16.0).clamp(FOOTER, USER_WIDTH);
    screen
        .cells
        .push((Slot::User, area(32.0, footer, user, FOOTER)));
    screen.cells.push((
        Slot::Power,
        area(width - 32.0 - FOOTER, footer, FOOTER, FOOTER),
    ));
}

/// A small menu: the power choices, or what can be done with an item.
#[derive(Clone, Debug, PartialEq)]
pub struct Popup {
    pub items: Vec<Choice>,
    /// Where it was asked for; the menu opens above or below, inside the
    /// screen.
    pub at: (f32, f32),
    pub hovered: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
    Pin(String),
    Unpin(String),
    Open(String),
    /// Holds the program's own path.
    RunAsAdmin(String),
    /// Holds the path to show in its folder.
    Reveal(String),
    CopyPath(String),
    Uninstall(Removal),
    Hide(String),
    Unhide(String),
    /// Whether hidden apps are listed for the time being.
    ShowHidden(bool),
    AccountSettings,
}

/// Whether `path` is something Windows can run with more rights.
pub fn is_runnable(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| {
            ["exe", "bat", "cmd", "msi", "lnk"]
                .iter()
                .any(|known| e.eq_ignore_ascii_case(known))
        })
}

impl Choice {
    /// Whether unsaved work could be lost, so it takes a second click.
    pub fn confirms(&self) -> bool {
        matches!(
            self,
            Self::SignOut
                | Self::Restart
                | Self::ShutDown
                | Self::Uninstall(Removal::Package { .. } | Removal::Program { .. })
        )
    }
}

impl Popup {
    pub fn area(&self, width: f32, height: f32) -> Area {
        let tall = self.items.len() as f32 * POPUP_ROW + 2.0 * POPUP_PADDING;
        let (x, y) = self.at;
        let top = if y + tall > height - 8.0 { y - tall } else { y };
        Area {
            left: x.min(width - POPUP_WIDTH - 24.0).max(8.0),
            top: top.max(8.0),
            width: POPUP_WIDTH,
            height: tall,
        }
    }

    pub fn row(&self, index: usize, width: f32, height: f32) -> Area {
        let area = self.area(width, height);
        Area {
            left: area.left + POPUP_PADDING,
            top: area.top + POPUP_PADDING + index as f32 * POPUP_ROW,
            width: area.width - 2.0 * POPUP_PADDING,
            height: POPUP_ROW,
        }
    }

    pub fn item_at(&self, x: f32, y: f32, width: f32, height: f32) -> Option<usize> {
        (0..self.items.len()).find(|&i| self.row(i, width, height).contains(x, y))
    }
}

/// Every app by name, without the uninstallers that clutter the list. What
/// Windows and developer kits add for themselves comes last.
pub fn all_apps<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Vec<Entry> {
    let mut apps: Vec<Entry> = entries
        .into_iter()
        .filter(|e| e.kind == Kind::App && !is_uninstaller(e))
        .cloned()
        .collect();
    apps.sort_by_key(|e| (is_tool(&e.target), e.name.to_lowercase()));
    apps.dedup_by(|a, b| a.target.eq_ignore_ascii_case(&b.target));
    apps
}

fn is_uninstaller(app: &Entry) -> bool {
    let target = app.target.to_lowercase();
    let file = target.rsplit('\\').next().unwrap_or_default();
    // "Revo Uninstaller" is an app like any other.
    app.name.to_lowercase().starts_with("uninstall")
        || (file.starts_with("unins") && file.ends_with(".exe"))
}

/// The folders Windows keeps its own programs in: System32, SysWOW64 and
/// Windows. App ids name them by these numbers.
const SYSTEM_FOLDERS: [&str; 3] = [
    "{1ac14e77-02e7-4e5d-b744-2eb1ae5198b7}",
    "{d65231b0-b2f1-4857-a4ce-a8e7c6ea7d27}",
    "{f38bf404-1d43-42f2-9305-67de0b28fc23}",
];

/// Whether this is a system tool or a prepared command line rather than an
/// app: Event Viewer, Disk Cleanup, "Git CMD".
pub fn is_tool(target: &str) -> bool {
    let target = target.to_lowercase();
    let id = target.strip_prefix("shell:appsfolder\\").unwrap_or(&target);
    // Windows makes an id up for a shortcut that only passes arguments.
    id.starts_with("microsoft.autogenerated.")
        || matches!(
            id,
            "microsoft.windows.administrativetools"
                | "microsoft.windows.controlpanel"
                | "microsoft.windows.shell.rundialog"
                | "microsoft.windows.remotedesktop"
        )
        || SYSTEM_FOLDERS.iter().any(|folder| id.starts_with(folder))
}

/// The pinned apps, kept as one target per line.
pub struct Pins {
    path: PathBuf,
    /// `None` until the user pins or unpins something.
    chosen: Option<Vec<String>>,
}

impl Pins {
    pub fn load(path: PathBuf) -> Self {
        let chosen = std::fs::read_to_string(&path)
            .ok()
            .map(|text| text.lines().map(str::to_string).collect());
        Self { path, chosen }
    }

    /// The pinned apps among `apps`. Before the user has chosen any, they are
    /// those named by `suggested`, which holds app ids or paths, or the names
    /// Start shows for shortcuts without an id.
    pub fn entries(&self, apps: &[Entry], suggested: &[String]) -> Vec<Entry> {
        let wanted = self.chosen.as_deref().unwrap_or(suggested);
        let mut found: Vec<Entry> = wanted
            .iter()
            .filter_map(|pin| {
                let by = |same: &dyn Fn(&Entry) -> bool| apps.iter().find(|app| same(app));
                by(&|app| {
                    let id = app.target.strip_prefix("shell:AppsFolder\\");
                    app.target.eq_ignore_ascii_case(pin)
                        || id.is_some_and(|id| id.eq_ignore_ascii_case(pin))
                })
                .or_else(|| by(&|app| app.name.to_lowercase() == pin.to_lowercase()))
            })
            .cloned()
            .collect();
        let mut seen = std::collections::HashSet::new();
        found.retain(|app| seen.insert(app.target.to_lowercase()));
        found
    }

    /// Pins or unpins `target`, starting from what is on screen.
    pub fn set(&mut self, shown: &[Entry], target: &str, pinned: bool) {
        let mut chosen = self
            .chosen
            .take()
            .unwrap_or_else(|| shown.iter().map(|e| e.target.clone()).collect());
        chosen.retain(|t| !t.eq_ignore_ascii_case(target));
        if pinned {
            // First, so that a newly pinned app is always in view.
            chosen.insert(0, target.to_string());
        }
        // Losing the pins is harmless, so a failed write is ignored.
        let _ = std::fs::write(&self.path, chosen.join("\n"));
        self.chosen = Some(chosen);
    }
}

/// The apps left out of the launcher, kept as one target per line.
pub struct Hidden {
    path: PathBuf,
    targets: Vec<String>,
}

impl Hidden {
    pub fn load(path: PathBuf) -> Self {
        let targets = std::fs::read_to_string(&path)
            .map(|text| text.lines().map(str::to_string).collect())
            .unwrap_or_default();
        Self { path, targets }
    }

    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }

    pub fn contains(&self, target: &str) -> bool {
        self.targets.iter().any(|t| t.eq_ignore_ascii_case(target))
    }

    pub fn set(&mut self, target: &str, hidden: bool) {
        self.targets.retain(|t| !t.eq_ignore_ascii_case(target));
        if hidden {
            self.targets.push(target.to_string());
        }
        // Losing this only brings the app back.
        let _ = std::fs::write(&self.path, self.targets.join("\n"));
    }
}

/// The files opened lately, newest first, from Windows' own Recent folder.
/// Resolves shortcuts, so it runs on a thread with COM initialized.
pub fn recent_files(limit: usize) -> Vec<Entry> {
    let Some(folder) = std::env::var_os("APPDATA") else {
        return Vec::new();
    };
    let folder = Path::new(&folder).join(r"Microsoft\Windows\Recent");
    let Ok(listing) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut links: Vec<_> = listing
        .filter_map(|item| {
            let item = item.ok()?;
            let path = item.path();
            let name = path.file_name()?.to_str()?.strip_suffix(".lnk")?;
            // Shortcuts to folders and pages have no file extension.
            Path::new(name).extension()?;
            let changed = item.metadata().ok()?.modified().ok()?;
            Some((
                changed,
                name.to_string(),
                path.to_string_lossy().into_owned(),
            ))
        })
        .collect();
    links.sort_by_key(|link| std::cmp::Reverse(link.0));
    links
        .into_iter()
        // As Start, only files still there: programs also leave shortcuts
        // to pages and to their own links here.
        .filter(|(_, _, path)| crate::shell::file_behind(path).is_some())
        .take(limit)
        .map(|(_, name, path)| Entry::new(Kind::File, name, path))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twelve_pins_take_two_rows_and_the_footer_stays_above_the_dock() {
        let overlap = |a: &Area, b: &Area| {
            a.left < b.left + b.width
                && b.left < a.left + a.width
                && a.top < b.top + b.height
                && b.top < a.top + a.height
        };
        for (width, height) in [(1920.0, 1080.0), (1280.0, 720.0), (800.0, 600.0)] {
            let laid = screen(width, height, 12, 6, 137, 0);
            let pins: Vec<&Area> = laid
                .cells
                .iter()
                .filter(|(slot, _)| matches!(slot, Slot::Pinned(_)))
                .map(|(_, area)| area)
                .collect();
            if height >= 860.0 {
                assert_eq!(pins.len(), 12);
                assert!(pins[11].top > pins[0].top, "a second row");
            } else {
                assert!(pins.iter().all(|pin| pin.top == pins[0].top), "one row");
            }
            let place = |wanted: Slot| {
                laid.cells
                    .iter()
                    .find(|(slot, _)| *slot == wanted)
                    .map(|(_, area)| *area)
            };
            let (Some(user), Some(power)) = (place(Slot::User), place(Slot::Power)) else {
                panic!("no footer");
            };
            for footer in [user, power] {
                // The dock takes the bottom of the screen, below the dots.
                assert!(
                    footer.top + footer.height <= height - BOTTOM + 44.0,
                    "{width}x{height}"
                );
                for (slot, area) in &laid.cells {
                    if !matches!(slot, Slot::User | Slot::Power) {
                        assert!(!overlap(&footer, area), "{slot:?} at {width}x{height}");
                    }
                }
            }
        }
    }

    #[test]
    fn tools_come_after_apps_and_uninstallers_not_at_all() {
        let app = |name: &str, id: &str| {
            Entry::new(Kind::App, name, format!("shell:AppsFolder\\{id}"))
        };
        let entries = [
            app("Character Map", r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\charmap.exe"),
            app("Git CMD", "Microsoft.AutoGenerated.{29591C0F-7C09-B655-C0EB-8544FCA7D1DE}"),
            app("Spotify", r"C:\Spotify\Spotify.exe"),
            app("Revo Uninstaller", r"C:\Revo\RevoUnin.exe"),
            app("Uninstall MuseScore", "Microsoft.AutoGenerated.{B2639688}"),
            app("Revo Uninstaller Kaldır", r"C:\Revo\unins000.exe"),
        ];
        let names: Vec<String> = all_apps(&entries).into_iter().map(|e| e.name).collect();
        assert_eq!(
            names,
            ["Revo Uninstaller", "Spotify", "Character Map", "Git CMD"]
        );
    }

    #[test]
    fn every_app_gets_a_place_on_exactly_one_page() {
        for (width, height) in [(1920.0, 1080.0), (1280.0, 720.0), (800.0, 600.0)] {
            let pages = screen(width, height, 8, 6, 137, 0).pages;
            let mut seen = Vec::new();
            for page in 0..pages {
                let laid = screen(width, height, 8, 6, 137, page);
                for (slot, area) in laid.cells {
                    assert!(area.left >= 0.0 && area.left + area.width <= width);
                    if let Slot::App(i) = slot {
                        seen.push(i);
                    }
                }
            }
            assert_eq!(seen, (0..137).collect::<Vec<_>>(), "{width}x{height}");
        }
    }

    #[test]
    fn a_watch_page_staggers_its_rows_and_drops_no_app() {
        for (width, height) in [(1920.0, 1080.0), (1280.0, 720.0), (800.0, 600.0)] {
            for apps in [1, 5, 74, 137] {
                let laid = honeycomb(width, height, apps);
                let round: Vec<(usize, Area)> = laid
                    .cells
                    .iter()
                    .filter_map(|&(slot, area)| match slot {
                        Slot::App(i) => Some((i, area)),
                        _ => None,
                    })
                    .collect();
                for (at, &(i, a)) in round.iter().enumerate() {
                    assert_eq!(at, i, "{width}x{height}");
                    assert!(a.left >= 0.0 && a.left + a.width <= width);
                    // No icon reaches into another.
                    for &(_, b) in &round[at + 1..] {
                        let (dx, dy) = (a.left - b.left, a.top - b.top);
                        assert!(dx.hypot(dy) >= WATCH_ICON, "{width}x{height}");
                        // Rows next to each other are half an icon apart.
                        if (dy.abs() - WATCH_ROW).abs() < 0.5 {
                            let half = (dx / WATCH_PITCH).abs().fract();
                            assert!((half - 0.5).abs() < 0.01, "{apps} apps");
                        }
                    }
                }
                assert_eq!(round.len(), apps, "{width}x{height}");
            }
        }
    }

    #[test]
    fn the_lens_shows_every_app_in_turn_without_crowding() {
        for (width, height) in [(1920.0, 1080.0), (1280.0, 720.0)] {
            let laid = honeycomb(width, height, 137);
            let lens = Lens::new(width, height);
            let end = lens.end(&laid.cells);
            assert!(end > 0.0);
            assert_eq!(lens.end(&honeycomb(width, height, 5).cells), 0.0);
            let mut seen = std::collections::HashSet::new();
            let mut scroll = 0.0;
            while scroll <= end {
                let shown: Vec<(Slot, Area)> = laid
                    .cells
                    .iter()
                    .filter(|(slot, _)| matches!(slot, Slot::App(_)))
                    .filter_map(|&(slot, area)| Some((slot, lens.through(area, scroll)?)))
                    .collect();
                for (at, &(slot, a)) in shown.iter().enumerate() {
                    if a.width > 0.8 * WATCH_PITCH {
                        seen.insert(format!("{slot:?}"));
                    }
                    let middle = |a: Area| (a.left + a.width / 2.0, a.top + a.height / 2.0);
                    for &(_, b) in &shown[at + 1..] {
                        let (p, q) = (middle(a), middle(b));
                        let apart = (p.0 - q.0).hypot(p.1 - q.1);
                        let icons = icon_in(a, true).width / 2.0 + icon_in(b, true).width / 2.0;
                        assert!(apart >= icons - 1.0, "{width}x{height} at {scroll}");
                    }
                }
                scroll += 25.0;
            }
            // Each comes near its full size at some point of the way.
            assert_eq!(seen.len(), 137, "{width}x{height}");
        }
    }

    #[test]
    fn the_glass_holds_every_app_and_stays_clear_of_the_dock() {
        for (width, height) in [(1920.0, 1079.0), (1280.0, 720.0), (800.0, 600.0)] {
            let glass = Glass::new(width, height, true);
            assert!(glass.panel.top + glass.panel.height <= height - BOTTOM + 1.0 || height < 700.0);
            assert_eq!(glass.bar.width, glass.panel.width);
            let laid = glass.screen(12, 137, 7);
            let apps = |slot: &Slot| matches!(slot, Slot::Pinned(_) | Slot::App(_));
            let cells: Vec<Area> = laid.cells.iter().filter(|(s, _)| apps(s)).map(|c| c.1).collect();
            assert_eq!(cells.len(), 137 + glass.columns.min(12));
            for (at, a) in cells.iter().enumerate() {
                assert!(a.left >= glass.view.left - 0.5);
                assert!(a.left + a.width <= glass.view.left + glass.view.width + 0.5);
                for b in &cells[at + 1..] {
                    let apart = (a.left - b.left).abs() >= a.width - 0.5
                        || (a.top - b.top).abs() >= a.height - 0.5;
                    assert!(apart, "{width}x{height}");
                }
            }
            // The last app can be brought into view, and none is before.
            let end = glass.end(&laid.cells);
            let last = cells[cells.len() - 1];
            assert!(glass.through(last, 0.0).is_none());
            let shown = glass.through(last, end).map(|area| area.top + area.height);
            assert!(shown.is_some_and(|low| low <= glass.view.top + glass.view.height));
            // The power button is found before the bar beneath it.
            let power = laid.cells[0].1;
            assert_eq!(laid.at(power.left + 5.0, power.top + 5.0), Some(Slot::Power));
        }
    }

    #[test]
    fn arrows_move_between_neighbours() {
        let laid = screen(1920.0, 1080.0, 8, 6, 40, 0);
        let first = laid.neighbour(None, 1, 0);
        assert_eq!(first, Some(Slot::Pinned(0)));
        assert_eq!(laid.neighbour(first, 1, 0), Some(Slot::Pinned(1)));
        assert_eq!(laid.neighbour(first, -1, 0), first);
        assert_eq!(laid.neighbour(first, 0, 1), Some(Slot::Recommended(0)));
    }

    #[test]
    fn pins_follow_the_suggestions_until_chosen() {
        let apps = [
            Entry::new(Kind::App, "A", "shell:AppsFolder\\a"),
            Entry::new(Kind::App, "B", "shell:AppsFolder\\b"),
        ];
        let path = std::env::temp_dir().join(format!("camdok-pins-{}", std::process::id()));
        let mut pins = Pins::load(path.clone());
        let shown = pins.entries(&apps, &["B".into(), "missing".into()]);
        assert_eq!(shown.len(), 1);
        pins.set(&shown, &apps[0].target, true);
        let names: Vec<String> = Pins::load(path.clone())
            .entries(&apps, &[])
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["A", "B"]);
        let _ = std::fs::remove_file(path);
    }
}
