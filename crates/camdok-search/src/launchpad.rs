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
const WATCH_ICON: f32 = 104.0;
const WATCH_PITCH: f32 = 122.0;
const WATCH_ROW: f32 = 106.0;
const WATCH_COLUMNS: usize = 11;
/// Below the search field and the name of the app pointed at.
const WATCH_TOP: f32 = 138.0;
/// Where that name goes.
pub const WATCH_NAME: (f32, f32) = (100.0, 128.0);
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

/// Lays out page `page` as a watch does: round icons in staggered rows, one
/// more in every other row, each resting between two of the row above.
pub fn honeycomb(width: f32, height: f32, apps: usize, page: usize) -> Screen {
    let bottom = height - BOTTOM;
    let wide = (((width - 2.0 * SIDE) / WATCH_PITCH) as usize).clamp(2, WATCH_COLUMNS);
    let room = bottom - WATCH_TOP;
    let rows = (((room - WATCH_ICON) / WATCH_ROW).max(0.0) as usize) + 1;
    let in_row = |row: usize| if row % 2 == 0 { wide - 1 } else { wide };
    let on_page: usize = (0..rows).map(in_row).sum();

    let mut screen = Screen {
        pages: apps.div_ceil(on_page).max(1),
        ..Screen::default()
    };
    let page = page.min(screen.pages - 1);
    screen.cells.push(search_cell(width));

    let start = page * on_page;
    let shown = apps.saturating_sub(start).min(on_page);
    let mut placed = 0;
    let mut row = 0;
    while placed < shown {
        let (holds, count) = (in_row(row), in_row(row).min(shown - placed));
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
            (Slot::App(start + placed + i), area)
        }));
        placed += count;
        row += 1;
    }
    // A page that is not full sits in the middle.
    let spare = ((room - row as f32 * WATCH_ROW) / 2.0).max(0.0);
    for (slot, area) in &mut screen.cells {
        if matches!(slot, Slot::App(_)) {
            area.top += spare;
        }
    }
    add_footer(&mut screen, width, bottom);
    screen
}

/// Where the icon is in an app's cell.
pub fn icon_in(area: Area, watch: bool) -> Area {
    let (side, top) = if watch {
        (WATCH_ICON, (area.height - WATCH_ICON) / 2.0)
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
fn is_tool(target: &str) -> bool {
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
                let pages = honeycomb(width, height, apps, 0).pages;
                let mut seen = Vec::new();
                for page in 0..pages {
                    let laid = honeycomb(width, height, apps, page);
                    let round: Vec<(usize, Area)> = laid
                        .cells
                        .iter()
                        .filter_map(|&(slot, area)| match slot {
                            Slot::App(i) => Some((i, area)),
                            _ => None,
                        })
                        .collect();
                    for (at, &(i, a)) in round.iter().enumerate() {
                        assert!(a.left >= 0.0 && a.left + a.width <= width);
                        assert!(a.top + a.height <= height - BOTTOM + 10.0);
                        seen.push(i);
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
                }
                assert_eq!(seen, (0..apps).collect::<Vec<_>>(), "{width}x{height}");
            }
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
