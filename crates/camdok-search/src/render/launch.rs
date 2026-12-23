//! Draws the full-screen launcher.

use camdok_shell::tiles;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_EXTEND_MODE_CLAMP,
    D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
    ID2D1LinearGradientBrush,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::core::Result;
use windows_numerics::{Matrix3x2, Vector2};

use super::{Layout, Painter, View, color, glyph, rect};
use crate::launchpad::{self, Area, Choice, GLASS_CORNER, Glass, Heading, Screen, Slot};
use crate::search::{Entry, Kind};
use crate::state::Launch;
use crate::surface::Face;
use crate::strings::Strings;

/// Radius of the results panel and the menus.
const PANEL_CORNER: f32 = 22.0;
/// Space around a held icon on its own layer.
pub(super) const LIFT_ROOM: f32 = 8.0;

fn of(area: Area) -> D2D_RECT_F {
    rect(
        area.left,
        area.top,
        area.left + area.width,
        area.top + area.height,
    )
}

fn label(choice: &Choice, strings: &Strings) -> &'static str {
    match choice {
        Choice::Lock => strings.lock,
        Choice::Sleep => strings.sleep,
        Choice::SignOut => strings.sign_out,
        Choice::Restart => strings.restart,
        Choice::ShutDown => strings.shut_down,
        Choice::Pin(_) => strings.pin,
        Choice::Unpin(_) => strings.unpin,
        Choice::Open(_) => strings.open,
        Choice::RunAsAdmin(_) => strings.run_as_admin,
        Choice::Reveal(_) => strings.open_location,
        Choice::CopyPath(_) => strings.copy_path,
        Choice::Uninstall(_) => strings.uninstall,
        Choice::Hide(_) => strings.hide_app,
        Choice::Unhide(_) => strings.unhide_app,
        Choice::ShowHidden(true) => strings.show_hidden,
        Choice::ShowHidden(false) => strings.hide_hidden,
        Choice::AccountSettings => strings.account_settings,
    }
}

impl Painter<'_> {
    pub(super) fn draw_launchpad(
        &mut self,
        view: &View,
        launch: &Launch,
        chip_areas: &[D2D_RECT_F],
    ) -> Result<()> {
        if let Some(plan) = launch.plan() {
            return self.draw_glass(view, launch, &plan, chip_areas);
        }
        let alpha = if self.look.glass.is_translucent() {
            0.72
        } else {
            1.0
        };
        // The wallpaper keeps its colours, only darker or paler. Without it,
        // a colour of our own hides what is behind.
        let shade = match (self.look.mirrored, self.look.dark) {
            (true, true) => color(0, 0, 0, self.look.dim),
            (true, false) => color(255, 255, 255, self.look.dim),
            (false, true) => color(24, 20, 86, alpha),
            (false, false) => color(226, 232, 246, alpha),
        };
        // SAFETY: Drawing on the surface of the frame in progress.
        unsafe { self.target.surface.Clear(Some(&shade)) };
        if !view.field.is_empty() {
            self.draw_results(view, launch, chip_areas)?;
            self.draw_popup(view, launch);
            return Ok(());
        }

        // What stays put while the pages slide past.
        for &(slot, area) in &launch.screen().cells {
            match slot {
                Slot::Search => self.draw_pill(view, area),
                Slot::Page(i) => {
                    let (x, y) = (area.left + 7.0, area.top + 7.0);
                    let dot = if i == launch.page {
                        self.palette.text
                    } else {
                        self.palette.faint
                    };
                    self.fill(rect(x, y, x + 8.0, y + 8.0), 4.0, dot);
                }
                Slot::User => {
                    let (x, y) = (area.left, area.top + 4.0);
                    self.fill(rect(x, y, x + 36.0, y + 36.0), 18.0, self.palette.chip);
                    let initial: String = launch.user.chars().take(1).collect();
                    self.text(
                        &initial.to_uppercase(),
                        &self.formats.label,
                        rect(x, y, x + 36.0, y + 36.0),
                        self.palette.text,
                    );
                    self.text(
                        &launch.user,
                        &self.formats.name,
                        rect(x + 48.0, y, area.left + area.width, y + 36.0),
                        self.palette.text,
                    );
                }
                Slot::Power => {
                    self.fill(of(area), area.height / 2.0, self.palette.chip);
                    self.text("\u{E7E8}", &self.formats.glyph, of(area), self.palette.text);
                }
                Slot::Pinned(_) | Slot::Recommended(_) | Slot::App(_) | Slot::Chip(_) => {}
            }
        }
        Ok(())
    }

    /// The glass launcher's panes and what stays put on them. The desktop shows
    /// everywhere else.
    fn draw_glass(
        &mut self,
        view: &View,
        launch: &Launch,
        plan: &Glass,
        chip_areas: &[D2D_RECT_F],
    ) -> Result<()> {
        // SAFETY: As in `draw_launchpad`.
        unsafe { self.target.surface.Clear(Some(&color(0, 0, 0, 0.0))) };
        if !view.field.is_empty() {
            let chips = !view.chips.is_empty();
            let rows = Layout::new(view.rows, view.panel_height, chips, &self.look);
            let area = Area {
                height: rows.height,
                ..plan.bar
            };
            self.draw_pane(view, plan, area)?;
            self.shifted(plan.bar.left, plan.bar.top, |painter| {
                painter.draw_contents(view, chip_areas)
            })?;
            self.draw_popup(view, launch);
            return Ok(());
        }
        self.draw_pane(view, plan, plan.bar)?;
        self.draw_pane(view, plan, plan.panel)?;
        self.shifted(plan.bar.left, plan.bar.top, |painter| {
            painter.draw_search_bar(view)
        })?;
        for &(slot, area) in &launch.screen().cells {
            match slot {
                Slot::Power => {
                    self.fill(of(area), area.height / 2.0, color(255, 255, 255, 0.1));
                    self.text("\u{E712}", &self.formats.glyph, of(area), self.palette.text);
                }
                Slot::Chip(i) => {
                    let Some(&kind) = launch.categories.get(i) else {
                        continue;
                    };
                    let (back, ink) = if launch.category == Some(kind) {
                        (color(255, 255, 255, 0.92), color(12, 12, 14, 1.0))
                    } else {
                        (color(255, 255, 255, 0.1), self.palette.text)
                    };
                    self.fill(of(area), area.height / 2.0, back);
                    let inside = rect(
                        area.left + 8.0,
                        area.top,
                        area.left + area.width - 8.0,
                        area.top + area.height,
                    );
                    let name = view.strings.categories[kind];
                    self.text(name, &self.formats.label, inside, ink);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Draws with `paint` as if its corner were at `(x, y)`.
    fn shifted(
        &mut self,
        x: f32,
        y: f32,
        paint: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        let mut before = Matrix3x2::default();
        // SAFETY: As in `draw_launchpad`; the transform is put back after.
        unsafe {
            self.target.surface.GetTransform(&mut before);
            let mut moved = before;
            moved.M31 += x;
            moved.M32 += y;
            self.target.surface.SetTransform(&moved);
        }
        let drawn = paint(self);
        // SAFETY: As above.
        unsafe { self.target.surface.SetTransform(&before) };
        drawn
    }

    fn gradient(
        &self,
        from: (f32, f32),
        to: (f32, f32),
        colours: &[(f32, D2D1_COLOR_F)],
    ) -> Result<ID2D1LinearGradientBrush> {
        let stops: Vec<D2D1_GRADIENT_STOP> = colours
            .iter()
            .map(|&(position, color)| D2D1_GRADIENT_STOP { position, color })
            .collect();
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2::new(from.0, from.1),
            endPoint: Vector2::new(to.0, to.1),
        };
        // SAFETY: Brushes of the surface being drawn on, from values that
        // outlive the calls.
        unsafe {
            let stops = self.target.surface.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            self.target
                .surface
                .CreateLinearGradientBrush(&line, None, &stops)
        }
    }

    /// A pane of dark glass, paler towards the bottom, with light on its edge.
    fn draw_pane(&self, view: &View, plan: &Glass, area: Area) -> Result<()> {
        // Without the blur, text needs more to stand on.
        let cover = if view.behind.is_some() { 0.42 } else { 0.66 };
        let (right, bottom) = (area.left + area.width, area.top + area.height);
        let glass = self.gradient(
            (area.left, area.top),
            (area.left, bottom),
            &[
                (0.0, color(8, 8, 10, cover + 0.12)),
                (1.0, color(52, 52, 58, cover)),
            ],
        )?;
        let edge = self.gradient(
            (area.left, area.top),
            (right, bottom),
            &[
                (0.0, color(255, 255, 255, 0.5)),
                (0.35, color(255, 255, 255, 0.12)),
                (0.65, color(255, 255, 255, 0.1)),
                (1.0, color(255, 255, 255, 0.36)),
            ],
        )?;
        let round = |inset: f32| D2D1_ROUNDED_RECT {
            rect: rect(
                area.left + inset,
                area.top + inset,
                right - inset,
                bottom - inset,
            ),
            radiusX: GLASS_CORNER - inset,
            radiusY: GLASS_CORNER - inset,
        };
        // SAFETY: Drawing on the surface of the frame in progress; the pixels
        // are `height` rows of `width` of 4 bytes, copied by the call.
        unsafe {
            if let Some(behind) = view.behind {
                let (width, height) = (behind.width as u32, behind.height as u32);
                let properties = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                let bitmap = self.target.surface.CreateBitmap(
                    D2D_SIZE_U { width, height },
                    Some(behind.pixels.as_ptr().cast()),
                    width * 4,
                    &properties,
                )?;
                let brush = self.target.surface.CreateBitmapBrush(&bitmap, None, None)?;
                brush.SetInterpolationMode(D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
                brush.SetTransform(&Matrix3x2 {
                    M11: plan.bar.width / width as f32,
                    M12: 0.0,
                    M21: 0.0,
                    M22: plan.room() / height as f32,
                    M31: plan.bar.left,
                    M32: plan.bar.top,
                });
                self.target
                    .surface
                    .FillRoundedRectangle(&round(0.0), &brush);
            }
            self.target.surface.FillRoundedRectangle(&round(0.0), &glass);
            self.target
                .surface
                .DrawRoundedRectangle(&round(0.5), &edge, 1.0, None);
        }
        Ok(())
    }

    /// Every app of the glass launcher, on the sheet that scrolls in it.
    pub(super) fn draw_sheet(
        &mut self,
        view: &View,
        launch: &Launch,
        screen: &Screen,
        inside: impl Fn(Area) -> Area,
    ) -> Result<()> {
        // SAFETY: As in `draw_launchpad`.
        unsafe { self.target.surface.Clear(Some(&color(0, 0, 0, 0.0))) };
        let held = launch.hold.map(|(slot, _)| slot);
        for &(slot, area) in &screen.cells {
            let Some(app) = launch.entry(slot) else {
                continue;
            };
            let area = inside(area);
            let faded = launch.show_hidden && view.hidden.contains(&app.target);
            self.draw_app(app, area, Glass::icon_in(area), false, held == Some(slot), faded)?;
        }
        if let (Some(rule), Some(plan)) = (screen.rule, launch.plan()) {
            let top = rule - plan.view.top;
            let line = rect(6.0, top, plan.view.width - 6.0, top + 1.0);
            self.fill(line, 0.0, color(255, 255, 255, 0.16));
        }
        Ok(())
    }

    /// Around the app pointed at in the glass launcher. `area` is its cell.
    pub(super) fn draw_ring(&mut self, app: &Entry, area: Area) -> Result<()> {
        // SAFETY: As in `draw_launchpad`.
        unsafe { self.target.surface.Clear(Some(&color(0, 0, 0, 0.0))) };
        let around = rect(3.0, 1.0, area.width - 3.0, area.height - 3.0);
        self.fill(around, 16.0, color(255, 255, 255, 0.13));
        if !self.look.names {
            let icon = Glass::icon_in(Area {
                left: 0.0,
                top: 0.0,
                ..area
            });
            let top = icon.top + icon.height + 6.0;
            let name = rect(8.0, top, area.width - 8.0, top + 22.0);
            self.text(&app.name, &self.formats.label, name, self.palette.text);
        }
        Ok(())
    }

    /// The apps and files of one page, and any menu open over them, on a layer
    /// of their own.
    pub(super) fn draw_page(&mut self, view: &View, launch: &Launch) -> Result<()> {
        // SAFETY: Drawing on the surface of the frame in progress.
        unsafe { self.target.surface.Clear(Some(&color(0, 0, 0, 0.0))) };
        // The watch's icons are not on this layer, and their rows leave no room
        // for names: the one pointed at says its own at the top.
        if launch.scrolls() {
            if launch.watch
                && let Some(app) = launch.selected.and_then(|slot| launch.entry(slot)) {
                let (top, bottom) = launchpad::WATCH_NAME;
                let name = rect(0.0, top, launch.width, bottom);
                self.text(&app.name, &self.formats.label, name, self.palette.text);
            }
            self.draw_popup(view, launch);
            return Ok(());
        }
        let screen = launch.screen();
        for &(heading, area) in &screen.headings {
            let title = match heading {
                Heading::Pinned => view.strings.pinned,
                Heading::Recommended => view.strings.recommended,
                Heading::AllApps => view.strings.all_apps,
            };
            self.text(title, &self.formats.section, of(area), self.palette.text);
        }
        let lifted = launch.hold.map(|(slot, _)| slot);
        for &(slot, area) in &screen.cells {
            let selected = launch.selected == Some(slot);
            // A held app's icon is drawn on a layer of its own.
            let held = lifted == Some(slot);
            match slot {
                Slot::Pinned(_) | Slot::App(_) => {
                    if let Some(app) = launch.entry(slot) {
                        let faded = launch.show_hidden && view.hidden.contains(&app.target);
                        let icon = launchpad::icon_in(area, false);
                        self.draw_app(app, area, icon, selected, held, faded)?;
                    }
                }
                Slot::Recommended(i) => {
                    if let Some((file, when)) = launch.recommended.get(i) {
                        self.draw_recent(file, when, area, selected)?;
                    }
                }
                _ => {}
            }
        }
        self.draw_popup(view, launch);
        Ok(())
    }

    /// The empty search field.
    fn draw_pill(&self, view: &View, area: Area) {
        self.fill(of(area), area.height / 2.0, self.palette.chip);
        self.outline(of(area), area.height / 2.0);
        let (left, top, bottom) = (area.left, area.top, area.top + area.height);
        self.text(
            "\u{E721}",
            &self.formats.glyph,
            rect(left + 8.0, top, left + 40.0, bottom),
            self.palette.muted,
        );
        self.text(
            view.strings.search_apps,
            &self.formats.name,
            rect(left + 48.0, top, left + area.width - 12.0, bottom),
            self.palette.muted,
        );
        if view.caret_visible {
            self.fill(
                rect(left + 45.0, top + 11.0, left + 46.5, bottom - 11.0),
                0.0,
                self.palette.text,
            );
        }
    }

    /// The icon of an app being held.
    pub(super) fn draw_held(&mut self, app: &Entry, (x, y): (f32, f32), side: f32) -> Result<()> {
        // SAFETY: Drawing on the surface of the frame in progress.
        unsafe { self.target.surface.Clear(Some(&color(0, 0, 0, 0.0))) };
        let (left, top) = (LIFT_ROOM + x, LIFT_ROOM + y);
        let icon = rect(left, top, left + side, top + side);
        self.draw_tile(&launchpad::large(&app.target), icon)?;
        Ok(())
    }

    fn draw_app(
        &mut self,
        app: &Entry,
        area: Area,
        icon: Area,
        selected: bool,
        held: bool,
        faded: bool,
    ) -> Result<()> {
        let icon = of(icon);
        // The ring around the app pointed at.
        if selected && !held {
            let around = rect(
                icon.left - 8.0,
                icon.top - 8.0,
                icon.right + 8.0,
                icon.bottom + 8.0,
            );
            self.fill(around, 18.0, self.palette.chip);
            self.outline(around, 18.0);
        }
        if !held && !self.draw_tile(&launchpad::large(&app.target), icon)? {
            self.draw_unread(icon, 16.0);
        }
        if !selected && !self.look.names {
            return Ok(());
        }
        let name = rect(
            area.left + 6.0,
            icon.bottom + 6.0,
            area.left + area.width - 6.0,
            icon.bottom + 28.0,
        );
        let ink = if faded {
            self.palette.faint
        } else {
            self.palette.text
        };
        self.text(&app.name, &self.formats.label, name, ink);
        Ok(())
    }

    /// One of the watch's round icons, `room` in from the corner of its own
    /// small surface.
    pub(super) fn draw_bubble(&mut self, app: &Entry, face: &Face, room: f32) -> Result<()> {
        // SAFETY: Drawing on the surface of the frame in progress.
        unsafe { self.target.surface.Clear(Some(&color(0, 0, 0, 0.0))) };
        let side = launchpad::WATCH_ICON;
        let icon = rect(room, room, room + side, room + side);
        if face.selected {
            let around = rect(2.0, 2.0, 2.0 * room + side - 2.0, 2.0 * room + side - 2.0);
            self.fill(around, side / 2.0 + room - 2.0, self.palette.chip);
            self.outline(around, side / 2.0 + room - 2.0);
        }
        if !self.draw_tile(&launchpad::large(&app.target), icon)? {
            self.draw_unread(icon, side / 2.0);
        }
        if face.faded {
            self.fill(icon, side / 2.0, color(0, 0, 0, 0.6));
        }
        Ok(())
    }

    /// Stands for an icon until it has been read.
    fn draw_unread(&self, icon: D2D_RECT_F, corner: f32) {
        self.fill(icon, corner, self.palette.chip);
        self.text(
            glyph(Kind::App),
            &self.formats.glyph,
            icon,
            self.palette.text,
        );
    }

    /// An app's icon as the dock shows it: on the tile the settings choose,
    /// or as it is. `false` until the icon has been read.
    fn draw_tile(&mut self, key: &str, area: D2D_RECT_F) -> Result<bool> {
        let (mut dpi, mut unused) = (96.0, 96.0);
        // SAFETY: Reading our own surface's density.
        unsafe { self.target.surface.GetDpi(&mut dpi, &mut unused) };
        let side = ((area.right - area.left) * dpi / 96.0).round() as u32;
        let tile = self.look.tiles.map(|style| {
            // A watch's icons are bright on black, never dark ones.
            let bright = self.look.watch && style == tiles::Style::Dark;
            (if bright { tiles::Style::Light } else { style }, side)
        });
        let Some(bitmap) = self.kept(key, tile)? else {
            return Ok(false);
        };
        self.draw_bitmap(&bitmap, area, None)?;
        Ok(true)
    }

    fn draw_recent(&mut self, file: &Entry, when: &str, area: Area, selected: bool) -> Result<()> {
        let (left, top) = (area.left + 8.0, area.top);
        let right = area.left + area.width - 8.0;
        if selected {
            self.fill(
                rect(left, top, right, top + area.height - 2.0),
                10.0,
                self.palette.chip,
            );
        }
        let icon = rect(left + 10.0, top + 10.0, left + 42.0, top + 42.0);
        if !self.draw_icon(&launchpad::large(&file.target), icon)? {
            self.text(
                glyph(Kind::File),
                &self.formats.glyph,
                icon,
                self.palette.text,
            );
        }
        self.text(
            &file.name,
            &self.formats.name,
            rect(left + 54.0, top + 5.0, right - 8.0, top + 28.0),
            self.palette.text,
        );
        self.text(
            when,
            &self.formats.detail,
            rect(left + 54.0, top + 27.0, right - 8.0, top + 45.0),
            self.palette.muted,
        );
        Ok(())
    }

    fn outline(&self, area: D2D_RECT_F, radius: f32) {
        // SAFETY: As in `draw_launchpad`.
        unsafe {
            self.target.brush.SetColor(&self.palette.line);
            let rounded = D2D1_ROUNDED_RECT {
                rect: area,
                radiusX: radius,
                radiusY: radius,
            };
            self.target
                .surface
                .DrawRoundedRectangle(&rounded, &self.target.brush, 1.0, None);
        }
    }

    /// The results of a search, in the shape of the search window.
    fn draw_results(
        &mut self,
        view: &View,
        launch: &Launch,
        chip_areas: &[D2D_RECT_F],
    ) -> Result<()> {
        let layout = Layout::new(
            view.rows,
            view.panel_height,
            !view.chips.is_empty(),
            &self.look,
        );
        let (x, y) = launch.panel_origin(self.look.width);
        self.shifted(x, y, |painter| {
            let panel = rect(0.0, 0.0, painter.look.width, layout.height);
            let mut behind = painter.palette.background;
            behind.a = behind.a.max(0.9);
            painter.fill(panel, PANEL_CORNER, behind);
            painter.outline(panel, PANEL_CORNER);
            painter.draw_contents(view, chip_areas)
        })
    }

    fn draw_popup(&self, view: &View, launch: &Launch) {
        let Some(popup) = &launch.popup else {
            return;
        };
        let (width, height) = (launch.width, launch.height);
        let area = of(popup.area(width, height));
        let mut behind = self.palette.background;
        behind.a = 0.97;
        self.fill(area, 14.0, behind);
        self.outline(area, 14.0);
        for (index, choice) in popup.items.iter().enumerate() {
            let row = popup.row(index, width, height);
            let hovered = popup.hovered == Some(index);
            if hovered {
                self.fill(of(row), 9.0, self.palette.accent);
            }
            let ink = if hovered {
                self.palette.on_accent
            } else {
                self.palette.text
            };
            let text = match choice {
                // Asked by name, so the wrong thing is not removed.
                Choice::Uninstall(removal) if launch.confirming == Some(index) => {
                    let verb = view.strings.uninstall.trim_end_matches('…');
                    format!("{verb} {}?", removal.name().unwrap_or_default())
                }
                _ if launch.confirming == Some(index) => view.strings.confirm.to_string(),
                _ => label(choice, view.strings).to_string(),
            };
            let inside = rect(
                row.left + 12.0,
                row.top,
                row.left + row.width,
                row.top + row.height,
            );
            self.text(&text, &self.formats.name, inside, ink);
        }
    }
}
