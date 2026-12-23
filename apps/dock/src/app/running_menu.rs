//! The list behind the dock's arrow: every app that is running, those that
//! only live by the clock included. A click opens the app; the buttons at the
//! end of its row pin it to the dock and stop it.

use std::cmp::Reverse;

use anyhow::Result;
use camdok_shell::{
    background,
    end_task::PreparedEndTask,
    icons::IconImage,
    launcher,
    tracker::TrackedWindow,
};
use windows::Win32::Foundation::{HWND, POINT};

use crate::{
    appearance,
    gfx::Gfx,
    menu::{self, Detail, MenuItem, Placement, RowButton},
    strings::{own, text},
    tray,
};

use super::{
    App, Outside, Stage,
    preferences::explorer_id,
    system_menu::{Act, describe, label, running},
};

const TASK_MANAGER: u32 = 1;
const TRAY: u32 = 2;
/// Each app takes three numbers from here: open, pin and stop.
const FIRST_APP: u32 = 100;
const PIN: u32 = 1;
const STOP: u32 = 2;
/// More rows than this would not fit on a small screen.
const MOST: usize = 18;

const PIN_GLYPH: char = '\u{E718}';
const UNPIN_GLYPH: char = '\u{E77A}';
const STOP_GLYPH: char = '\u{E7E8}';

pub(crate) struct Request {
    gfx: Gfx,
    anchor: POINT,
    placement: Placement,
    look: appearance::Look,
    windows: Vec<TrackedWindow>,
    shown: Vec<TrackedWindow>,
    pinned: Vec<String>,
}

pub(crate) enum Chosen {
    Do(Outside),
    /// Brought to the front as a click on its icon would, animation included.
    Bring(Vec<isize>),
    Pin(String),
}

struct Listed {
    id: String,
    name: String,
    icon: Option<IconImage>,
    windows: Vec<isize>,
    /// `None` for what only an administrator may stop.
    target: Option<PreparedEndTask>,
}

fn listed(windows: &[TrackedWindow], shown: &[TrackedWindow]) -> Vec<Listed> {
    let (apps, peers) = running(windows, shown, &explorer_id());
    let theirs: Vec<isize> = apps.iter().flat_map(|app| app.windows.clone()).collect();
    let hidden = background::running(&tray::programs(), &theirs);
    let mut all: Vec<Listed> = Vec::with_capacity(apps.len() + hidden.len());
    for program in hidden {
        if apps.iter().any(|app| app.id == program.id) {
            continue;
        }
        let (name, icon) = describe(&program.id);
        all.push(Listed {
            name: if name.is_empty() {
                background::file_name(&program.image)
            } else {
                name
            },
            icon,
            windows: Vec::new(),
            target: PreparedEndTask::capture_program(&program.image, &program.pids),
            id: program.id,
        });
    }
    for app in apps {
        let (name, icon) = describe(&app.id);
        all.push(Listed {
            name,
            icon,
            target: PreparedEndTask::capture(&app.id, &app.windows, &peers),
            windows: app.windows,
            id: app.id,
        });
    }
    // Apps with a window first, then by name.
    all.sort_by_key(|app| (Reverse(!app.windows.is_empty()), app.name.to_lowercase()));
    all
}

fn rows(apps: &mut [Listed], pinned: &[String]) -> Vec<MenuItem> {
    let text = text();
    let title = own("Çalışan uygulamalar", "Running apps");
    let mut items = vec![MenuItem::Header(format!("{title} · {}", apps.len()))];
    for (index, app) in apps.iter_mut().take(MOST).enumerate() {
        let first = FIRST_APP + index as u32 * 3;
        let pin = RowButton {
            glyph: if pinned.contains(&app.id) {
                UNPIN_GLYPH
            } else {
                PIN_GLYPH
            },
            command: first + PIN,
            danger: false,
        };
        let stop = app.target.is_some().then_some(RowButton {
            glyph: STOP_GLYPH,
            command: first + STOP,
            danger: true,
        });
        items.push(MenuItem::Action {
            command: first,
            label: label(&app.name),
            checked: false,
            enabled: true,
            icon: app.icon.take(),
            detail: Detail {
                buttons: [Some(pin), stop],
                ..Detail::default()
            },
        });
    }
    items.push(MenuItem::Separator);
    items.push(MenuItem::with_glyph('\u{E9D9}', TASK_MANAGER, text.task_manager));
    items.push(MenuItem::with_glyph(
        '\u{E712}',
        TRAY,
        own("Sistem tepsisi", "Notification area"),
    ));
    items
}

/// Runs the menu; the app state must be free meanwhile.
pub(crate) fn show(request: Request, owner: HWND) -> Option<Chosen> {
    let Request {
        gfx,
        anchor,
        placement,
        look,
        windows,
        shown,
        pinned,
    } = request;
    let mut apps = listed(&windows, &shown);
    let items = rows(&mut apps, &pinned);
    let command = menu::show(&gfx, owner, &items, anchor, look, placement)?;
    match command {
        TASK_MANAGER => return Some(Chosen::Do(Outside::Open("taskmgr.exe".into()))),
        TRAY => {
            launcher::toggle_hidden_icons((anchor.x, anchor.y));
            return None;
        }
        _ => {}
    }
    let picked = command.checked_sub(FIRST_APP)?;
    let app = apps.into_iter().nth(picked as usize / 3)?;
    match picked % 3 {
        PIN => Some(Chosen::Pin(app.id)),
        STOP => {
            let target = app.target?;
            // Only what has a window may hold unsaved work: that asks first.
            if app.windows.is_empty() {
                Some(Chosen::Do(Outside::EndTask(target)))
            } else {
                Act::ForceQuit(app.name, target).perform();
                None
            }
        }
        _ if app.windows.is_empty() => Some(Chosen::Do(Outside::Open(app.id))),
        _ => Some(Chosen::Bring(app.windows)),
    }
}

impl App {
    /// The arrow under the pointer was clicked.
    pub(super) fn running_menu(&mut self) -> Result<Option<Outside>> {
        let Some(anchor) = self.hovered.and_then(|index| self.anchor_beside(index)) else {
            return Ok(None);
        };
        let placement = self
            .stage
            .as_ref()
            .map_or(Placement::Above, Stage::menu_placement);
        self.running_menu_at(anchor, placement)
    }

    pub(super) fn running_menu_at(
        &mut self,
        anchor: POINT,
        placement: Placement,
    ) -> Result<Option<Outside>> {
        if self.menu_open {
            return Ok(None);
        }
        self.close_preview();
        self.close_group_view();
        self.close_folder_stack();
        self.menu_open = true;
        self.render()?;
        Ok(Some(Outside::RunningMenu(Request {
            gfx: self.gfx.clone(),
            anchor,
            placement,
            look: appearance::current(),
            // Other desktops too: an app is stopped with all of its windows.
            windows: self.tracker.list_with_workspaces(true),
            shown: self.windows.clone(),
            pinned: self.roster.pinned_apps(),
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_app_gets_its_buttons_and_the_list_ends_with_the_tools() {
        let app = |id: &str| Listed {
            id: id.into(),
            name: id.into(),
            icon: None,
            windows: Vec::new(),
            target: None,
        };
        let mut apps = vec![app("a"), app("b")];
        let items = rows(&mut apps, &["b".to_owned()]);
        let buttons: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action {
                    command, detail, ..
                } if *command >= FIRST_APP => Some((*command, detail.buttons)),
                _ => None,
            })
            .collect();
        assert_eq!(buttons.len(), 2);
        assert_eq!(buttons[0].1[0].unwrap().glyph, PIN_GLYPH);
        assert_eq!(buttons[1].1[0].unwrap().glyph, UNPIN_GLYPH);
        assert_eq!(buttons[1].1[0].unwrap().command, buttons[1].0 + PIN);
        // Nothing to stop it with: no button that would do nothing.
        assert!(buttons[0].1[1].is_none());
        assert!(matches!(
            items.last(),
            Some(MenuItem::Action { command: TRAY, .. })
        ));
    }
}
