//! The black notch and its tabbed panel.
//!
//! Player, AI usage and shelf reuse the island's drawing code. The other tabs
//! only live here.

use anyhow::Result;
use camdok_config::NotchTab;
use camdok_shell::system;
use windows::{
    UI::{
        Color,
        Composition::{CompositionSurfaceBrush, VisualCollection},
    },
    core::{Interface, w},
};
use windows_numerics::{Vector2, Vector3};

use crate::{
    gfx::{Gfx, Ink, TransportGlyph},
    media::{self, Control as MediaControl, Track},
    strings::own as say,
};

use super::{
    Island, IslandAction, IslandHit, Look, MenuBar, Span, glyph,
    island::{
        IslandGeometry, draw_compact_player, draw_compact_usage, island_providers, track_title,
    },
    merged::{Reveal, content_span, merged_span, merged_surface},
    paint::{add_panel_text, add_panel_text_right, add_rounded_box, add_visual, rgba},
};

/// Closed notch sticks out this much below the bar (logical px).
pub(super) const HUB_DROP: f32 = 8.0;
/// Tabs + page + bottom padding.
pub(super) const HUB_BODY: f32 = 276.0;
const OPEN_WIDTH: f32 = 600.0;
/// Rounded corners at both ends, keep content out of them.
const SHOULDER: f32 = 12.0;
const USAGE_WIDTH: f32 = 145.0;
const TABS: f32 = 48.0;
const INSET: f32 = 24.0;
const GAP: f32 = 10.0;
/// Notifications that fit on their page, and rows of copied texts.
pub(super) const ROWS: usize = 3;
const ROW: f32 = 52.0;
const FOOTER: f32 = 36.0;

const CARD: Color = rgba(21, 22, 25, 255);
const PILL: Color = rgba(29, 30, 34, 255);
const SELECTED: Color = rgba(36, 37, 42, 255);
const MUSIC_NOTE: char = '\u{EC4F}';
const TRACK: Color = rgba(52, 53, 59, 255);

/// (glyph, label, what it opens)
type Pill = (char, &'static str, &'static str);

impl Island {
    pub(super) fn is_tab(self) -> bool {
        !matches!(self, Island::Volume | Island::Notice)
    }
}

/// Tabs in order, without the ones turned off.
fn tabs(look: &Look) -> Vec<(Island, char)> {
    let shows = |tab| look.widgets.shows(tab);
    [
        (true, Island::Music, '\u{E8D6}'),
        (look.usage_enabled, Island::Usage, '\u{E99A}'),
        (shows(NotchTab::Sites), Island::Sites, '\u{E774}'),
        (
            shows(NotchTab::Notifications),
            Island::Notifications,
            glyph::NOTIFICATIONS,
        ),
        (look.widgets.shelf, Island::Shelf, '\u{E8B7}'),
        (shows(NotchTab::Clipboard), Island::Clipboard, '\u{E77F}'),
        (shows(NotchTab::Tools), Island::Tools, glyph::WIDGETS),
        (shows(NotchTab::Controls), Island::Controls, '\u{E9E9}'),
        (shows(NotchTab::Shortcuts), Island::Shortcuts, '\u{E71D}'),
        (shows(NotchTab::Devices), Island::Devices, '\u{E7F6}'),
    ]
    .into_iter()
    .filter(|(on, ..)| *on)
    .map(|(_, tab, symbol)| (tab, symbol))
    .collect()
}

fn sites() -> [Pill; 6] {
    [
        ('\u{E714}', "YouTube", "https://www.youtube.com"),
        ('\u{E8D6}', "Spotify", "https://open.spotify.com"),
        ('\u{E721}', "Google", "https://www.google.com"),
        ('\u{E8BD}', "Discord", "https://discord.com/app"),
        ('\u{E99A}', "Claude", "https://claude.ai"),
        ('\u{E943}', "GitHub", "https://github.com"),
    ]
}

fn controls() -> [Pill; 6] {
    [
        ('\u{E701}', say("Ağ", "Network"), "ms-settings:network"),
        (glyph::BLUETOOTH, "Bluetooth", "ms-settings:bluetooth"),
        (
            '\u{E708}',
            say("Gece ışığı", "Night light"),
            "ms-settings:nightlight",
        ),
        (
            glyph::NOTIFICATIONS,
            say("Bildirimler", "Notifications"),
            "ms-settings:notifications",
        ),
        ('\u{E7F4}', say("Ekran", "Display"), "ms-settings:display"),
        ('\u{E7E8}', say("Güç", "Power"), "ms-settings:powersleep"),
    ]
}

fn shortcuts() -> [Pill; 9] {
    [
        (
            '\u{E8C6}',
            say("Ekran alıntısı", "Screen snip"),
            "ms-screenclip:",
        ),
        (
            '\u{E9D9}',
            say("Görev Yöneticisi", "Task Manager"),
            "taskmgr.exe",
        ),
        ('\u{E8EF}', say("Hesap makinesi", "Calculator"), "calc.exe"),
        ('\u{E70B}', say("Not Defteri", "Notepad"), "notepad.exe"),
        (
            '\u{E896}',
            say("İndirilenler", "Downloads"),
            "shell:Downloads",
        ),
        ('\u{EB9F}', say("Resimler", "Pictures"), "shell:My Pictures"),
        ('\u{E790}', "Paint", "mspaint.exe"),
        (
            '\u{E74D}',
            say("Geri Dönüşüm Kutusu", "Recycle Bin"),
            "shell:RecycleBinFolder",
        ),
        (
            '\u{E713}',
            say("Windows Ayarları", "Windows Settings"),
            "ms-settings:",
        ),
    ]
}

fn devices() -> [Pill; 6] {
    [
        (
            '\u{E7F6}',
            say("Ses çıkışı", "Sound output"),
            "ms-settings:sound",
        ),
        (
            '\u{E9E9}',
            say("Ses karıştırıcı", "Volume mixer"),
            "ms-settings:apps-volume",
        ),
        (glyph::BLUETOOTH, "Bluetooth", "ms-settings:bluetooth"),
        (
            glyph::MICROPHONE,
            say("Mikrofon izni", "Microphone access"),
            "ms-settings:privacy-microphone",
        ),
        (
            glyph::CAMERA,
            say("Kamera izni", "Camera access"),
            "ms-settings:privacy-webcam",
        ),
        (
            glyph::MOUSE,
            say("Aygıtlar", "Devices"),
            "ms-settings:connecteddevices",
        ),
    ]
}

/// One entry of a list: a title, a fainter second line and a note at the end.
#[expect(clippy::too_many_arguments, reason = "plain drawing helper")]
fn draw_entry(
    gfx: &Gfx,
    layers: &VisualCollection,
    geometry: IslandGeometry,
    (x, y, wide, high): (f32, f32, f32, f32),
    title: &str,
    detail: Option<&str>,
    note: &str,
    action: IslandAction,
) -> Result<IslandHit> {
    let px = |v| geometry.px(v);
    let c = &gfx.compositor;
    let (scale, ink, pad) = (geometry.scale, Ink::Light, px(14.0));
    add_rounded_box(c, layers, x, y, wide, high, px(12.0), PILL, None)?;
    let mut room = wide - 2.0 * pad;
    if !note.is_empty() {
        let label = gfx.text_brush_sized(note, scale, 11.0, false, ink)?;
        add_visual(
            c,
            layers,
            &label.brush.cast()?,
            x + wide - pad - label.width,
            y + px(9.0),
            label.width,
            label.height,
        )?
        .SetOpacity(0.5)?;
        room -= label.width + px(10.0);
    }
    let top = gfx.text_brush_fitted(title, scale, 13.0, true, ink, room.max(px(1.0)))?;
    let title_y = match detail {
        Some(_) => px(8.0),
        None => (high - top.height) / 2.0,
    };
    add_visual(
        c,
        layers,
        &top.brush.cast()?,
        x + pad,
        y + title_y,
        top.width,
        top.height,
    )?;
    if let Some(detail) = detail {
        let room = (wide - 2.0 * pad).max(px(1.0));
        let label = gfx.text_brush_fitted(detail, scale, 12.0, false, ink, room)?;
        add_visual(
            c,
            layers,
            &label.brush.cast()?,
            x + pad,
            y + px(28.0),
            label.width,
            label.height,
        )?
        .SetOpacity(0.6)?;
    }
    Ok(geometry.hit(x, y, wide, high, action))
}

fn draw_empty(
    gfx: &Gfx,
    layers: &VisualCollection,
    geometry: IslandGeometry,
    text: &str,
) -> Result<()> {
    let label = gfx.text_brush_sized(text, geometry.scale, 14.0, false, Ink::Light)?;
    add_visual(
        &gfx.compositor,
        layers,
        &label.brush.cast()?,
        (geometry.width - label.width) / 2.0,
        geometry.px(78.0),
        label.width,
        label.height,
    )?
    .SetOpacity(0.6)?;
    Ok(())
}

fn age(minutes: u32) -> String {
    match minutes {
        0 => say("şimdi", "now").to_owned(),
        1..60 => format!("{minutes} {}", say("dk", "min")),
        60..1440 => format!("{} {}", minutes / 60, say("sa", "h")),
        _ => format!("{} {}", minutes / 1440, say("gün", "d")),
    }
}

/// Start of a text without its line breaks. The rest would not fit anyway.
fn one_line(text: &str) -> String {
    let words = text.split_whitespace().take(24).collect::<Vec<_>>();
    words.join(" ").chars().take(120).collect()
}

/// Centred on the bar, pushed aside if the icons need the space.
/// `None` when it doesn't fit at all.
/// The song to show. The built-in player also reports itself while it has
/// nothing to play; that is no song.
fn song(look: &Look) -> Option<&Track> {
    look.track.as_ref().filter(|track| {
        track.playing || track.timeline.is_some() || !track.title.trim().is_empty()
    })
}

fn closed_span(room: Span, width: f32, scale: f32, closed: f32) -> Option<Span> {
    let wide = (closed * scale).round().min(room.width());
    if wide < 120.0 * scale {
        return None;
    }
    let left = ((width - wide) / 2.0)
        .clamp(room.left, (room.right - wide).max(room.left))
        .round();
    Some(Span {
        left,
        right: left + wide,
    })
}

impl MenuBar {
    #[expect(
        clippy::too_many_arguments,
        reason = "The notch is laid out between the measured bar items"
    )]
    pub(super) fn draw_hub(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        width: f32,
        bar_height: f32,
        room: Span,
        cover: Option<&CompositionSurfaceBrush>,
    ) -> Result<()> {
        let px = |logical: f32| (logical * look.scale).round();
        let c = &gfx.compositor;
        let Some(span) = closed_span(
            room,
            width,
            look.scale,
            f32::from(look.widgets.notch_width),
        ) else {
            return Ok(());
        };
        let closed_height = bar_height + px(HUB_DROP);
        self.triggers_span = span;
        self.closed_island = span;

        // Always black, whatever the theme.
        let mask = gfx.island_mask(span.width(), closed_height, look.scale)?;
        let black = c.CreateMaskBrush()?;
        black.SetSource(&c.CreateColorBrushWithColor(rgba(0, 0, 0, 255))?)?;
        black.SetMask(&mask)?;
        add_visual(
            c,
            layers,
            &black.cast()?,
            span.left,
            0.0,
            span.width(),
            closed_height,
        )?;

        if look.panel == Some(Island::Notice) {
            self.draw_notice(gfx, look, layers, width, bar_height, span)?;
            self.triggers_span = self.panel_span;
            return Ok(());
        }
        match look.panel.filter(|panel| panel.is_tab()) {
            Some(tab) => {
                let closed = Reveal {
                    left: span.left,
                    width: span.width(),
                    height: closed_height,
                };
                self.draw_hub_panel(gfx, look, layers, width, bar_height, closed, tab)
            }
            None => self.draw_hub_closed(gfx, look, layers, span, closed_height, cover),
        }
    }

    /// Song on the left, AI usage on the right.
    fn draw_hub_closed(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        span: Span,
        height: f32,
        cover: Option<&CompositionSurfaceBrush>,
    ) -> Result<()> {
        let px = |logical: f32| (logical * look.scale).round();
        let c = &gfx.compositor;
        let inner = Span {
            left: span.left + px(SHOULDER),
            right: span.right - px(SHOULDER),
        };
        let providers = island_providers(look);
        let usage = if providers.is_empty() {
            0.0
        } else {
            px(USAGE_WIDTH * providers.len() as f32).min(inner.width() / 2.0)
        };
        let middle = inner.right - usage;
        let segment = |part: Span| -> Result<(VisualCollection, IslandGeometry)> {
            let geometry = IslandGeometry {
                light: false,
                ..IslandGeometry::new(part, 0.0, look)
            };
            let visual = c.CreateContainerVisual()?;
            visual.SetSize(Vector2::new(part.width(), height))?;
            visual.SetOffset(Vector3::new(part.left, 0.0, 0.0))?;
            layers.InsertAtTop(&visual)?;
            Ok((visual.Children()?, geometry))
        };
        if song(look).is_none() {
            let label = gfx.glyph_brush(&[(MUSIC_NOTE, 1.0)], look.scale, Ink::Light)?;
            add_visual(
                c,
                layers,
                &label.brush.cast()?,
                inner.left + px(18.0),
                ((height - label.height) / 2.0).round(),
                label.width,
                label.height,
            )?
            .SetOpacity(0.5)?;
        }
        if let Some(track) = song(look) {
            let (content, geometry) = segment(Span {
                left: inner.left,
                right: middle,
            })?;
            self.music_bars =
                draw_compact_player(gfx, &content, geometry, height, track, cover, look)?;
        }
        if usage > 0.0 {
            let (content, geometry) = segment(Span {
                left: middle,
                right: inner.right,
            })?;
            let anchors = draw_compact_usage(gfx, &content, geometry, height, &providers)?;
            self.usage_anchors = anchors
                .into_iter()
                .map(|(provider, x)| (provider, look.screen.left + (middle + x) as i32))
                .collect();
        }
        self.island_hits.push(IslandHit {
            bounds: (span.left, 0.0, span.right, height),
            action: IslandAction::Toggle(Island::Music),
        });
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "The panel grows from the closed notch under the bar"
    )]
    fn draw_hub_panel(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        width: f32,
        bar_height: f32,
        closed: Reveal,
        tab: Island,
    ) -> Result<()> {
        let px = |logical: f32| (logical * look.scale).round();
        let c = &gfx.compositor;
        let height = px(look.panel_height());
        // Everything inside is laid out at the size chosen for the panel.
        let zoomed = Look {
            scale: look.scale * f32::from(look.widgets.panel_size) / 100.0,
            ..look.clone()
        };
        let look = &zoomed;
        let px = |logical: f32| (logical * look.scale).round();
        self.panel_span = merged_span(self.closed_island, px(OPEN_WIDTH), width, look.scale);
        let group = c.CreateContainerVisual()?;
        let (content, shape, clip) = merged_surface(
            gfx,
            look,
            look.island_popup_theme(),
            &group.Children()?,
            self.panel_span,
            bar_height,
            height,
            Some([0, 0, 0]),
        )?;
        let inner = content_span(self.panel_span, look.scale);
        let geometry = IslandGeometry {
            light: false,
            ..IslandGeometry::new(inner, bar_height, look)
        };
        self.draw_hub_tabs(gfx, look, &content, geometry, tab)?;

        let page = c.CreateContainerVisual()?;
        let page_height = height - px(TABS);
        page.SetSize(Vector2::new(inner.width(), page_height))?;
        page.SetOffset(Vector3::new(0.0, px(TABS), 0.0))?;
        content.InsertAtTop(&page)?;
        let page = page.Children()?;
        let geometry = IslandGeometry {
            top: bar_height + px(TABS),
            ..geometry
        };
        match tab {
            Island::Music => self.draw_hub_music(gfx, look, &page, geometry)?,
            Island::Usage => {
                let providers = island_providers(look);
                self.draw_usage_panel(gfx, &page, geometry, page_height, look, &providers)?;
            }
            Island::Shelf => self.draw_shelf_content(gfx, &page, geometry, look)?,
            Island::Sites => self.draw_pills(gfx, &page, geometry, 0.0, &sites())?,
            Island::Notifications => self.draw_hub_toasts(gfx, look, &page, geometry)?,
            Island::Clipboard => self.draw_hub_clips(gfx, look, &page, geometry)?,
            Island::Tools => self.draw_hub_tools(gfx, look, &page, geometry)?,
            Island::Controls => {
                self.draw_hub_volume(gfx, &page, geometry)?;
                self.draw_pills(gfx, &page, geometry, 66.0, &controls())?;
            }
            Island::Shortcuts => self.draw_pills(gfx, &page, geometry, 0.0, &shortcuts())?,
            Island::Devices => {
                self.draw_hub_volume(gfx, &page, geometry)?;
                self.draw_pills(gfx, &page, geometry, 66.0, &devices())?;
            }
            Island::Volume | Island::Notice => {}
        }
        layers.InsertAtTop(&group)?;
        self.animate_merged(gfx, look, &shape, &clip, closed)?;
        self.merged_clip = Some(clip);
        self.panel_visual = Some(group);
        // Hovering anywhere on the open panel keeps it open.
        self.triggers_span = self.panel_span;
        Ok(())
    }

    fn draw_hub_tabs(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        selected: Island,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let buttons: Vec<(char, bool, IslandAction)> = tabs(look)
            .into_iter()
            .map(|(tab, symbol)| (symbol, tab == selected, IslandAction::Show(tab)))
            .chain([('\u{E713}', false, IslandAction::Settings)])
            .collect();
        let (wide, high, gap, top) = (px(34.0), px(28.0), px(4.0), px(8.0));
        let total = buttons.len() as f32 * (wide + gap) - gap;
        let mut x = ((geometry.width - total) / 2.0).round();
        for (symbol, lit, action) in buttons {
            if lit {
                add_rounded_box(c, layers, x, top, wide, high, px(9.0), SELECTED, None)?;
            }
            let label = gfx.glyph_brush(&[(symbol, 1.0)], geometry.scale, Ink::Light)?;
            add_visual(
                c,
                layers,
                &label.brush.cast()?,
                x + (wide - label.width) / 2.0,
                top + (high - label.height) / 2.0,
                label.width,
                label.height,
            )?
            .SetOpacity(if lit { 1.0 } else { 0.6 })?;
            self.island_hits
                .push(geometry.hit(x, top, wide, high, action));
            x += wide + gap;
        }
        Ok(())
    }

    fn draw_hub_music(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        geometry: IslandGeometry,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let ink = Ink::Light;
        let volume_width = px(220.0);
        let volume_left = (geometry.width - volume_width) / 2.0;
        self.draw_card_volume(gfx, layers, geometry, volume_left, volume_width, px(188.0))?;
        let art = px(104.0);
        let text_left = px(INSET) + art + px(18.0);
        let Some(track) = song(look) else {
            add_rounded_box(
                c,
                layers,
                px(INSET),
                px(4.0),
                art,
                art,
                px(16.0),
                SELECTED,
                None,
            )?;
            let note = gfx.glyph_brush(&[(MUSIC_NOTE, 1.0)], geometry.scale * 2.2, ink)?;
            add_visual(
                c,
                layers,
                &note.brush.cast()?,
                px(INSET) + (art - note.width) / 2.0,
                px(4.0) + (art - note.height) / 2.0,
                note.width,
                note.height,
            )?
            .SetOpacity(0.45)?;
            for (text, size, bold, top, opacity) in [
                (
                    say("Şu an bir şey çalmıyor", "Nothing is playing"),
                    18.0,
                    true,
                    30.0,
                    1.0,
                ),
                (
                    say(
                        "Bir oynatıcıda şarkı açınca burada görünür",
                        "Songs from any player show up here",
                    ),
                    13.0,
                    false,
                    58.0,
                    0.6,
                ),
            ] {
                let label = gfx.text_brush_sized(text, geometry.scale, size, bold, ink)?;
                add_visual(
                    c,
                    layers,
                    &label.brush.cast()?,
                    text_left,
                    px(top),
                    label.width,
                    label.height,
                )?
                .SetOpacity(opacity)?;
            }
            return Ok(());
        };
        if let Some((_, cover)) = &self.popup_cover {
            let image = add_visual(c, layers, &cover.cast()?, px(INSET), px(4.0), art, art)?;
            let corners = c.CreateRoundedRectangleGeometry()?;
            corners.SetSize(Vector2::new(art, art))?;
            corners.SetCornerRadius(Vector2::new(px(16.0), px(16.0)))?;
            image.SetClip(&c.CreateGeometricClipWithGeometry(&corners)?)?;
        }
        let room = (geometry.width - text_left - px(INSET)).max(px(1.0));
        let title =
            gfx.text_brush_fitted(track_title(track), geometry.scale, 18.0, true, ink, room)?;
        add_visual(
            c,
            layers,
            &title.brush.cast()?,
            text_left,
            px(8.0),
            title.width,
            title.height,
        )?;
        let artist = gfx.text_brush_fitted(&track.artist, geometry.scale, 13.0, false, ink, room)?;
        add_visual(
            c,
            layers,
            &artist.brush.cast()?,
            text_left,
            px(34.0),
            artist.width,
            artist.height,
        )?
        .SetOpacity(0.6)?;
        self.draw_hub_transport(gfx, layers, geometry, track, text_left)?;
        self.draw_progress(gfx, layers, geometry, track, true)
    }

    fn draw_hub_transport(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        track: &Track,
        left: f32,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let (scale, ink) = (geometry.scale, Ink::Light);
        let icon = scale * 1.2;
        let lit = |enabled: bool| if enabled { 1.0 } else { 0.45 };
        let play = if track.playing {
            TransportGlyph::Pause
        } else {
            TransportGlyph::Play
        };
        let buttons = [
            (
                MediaControl::Previous,
                gfx.transport_brush(TransportGlyph::Previous, icon, ink)?,
                track.previous,
                lit(track.previous),
            ),
            (
                MediaControl::PlayPause,
                gfx.transport_brush(play, icon, ink)?,
                track.toggle,
                lit(track.toggle),
            ),
            (
                MediaControl::Next,
                gfx.transport_brush(TransportGlyph::Next, icon, ink)?,
                track.next,
                lit(track.next),
            ),
        ];
        let (size, y) = (px(44.0), px(62.0));
        let mut x = left - px(6.0);
        for (control, symbol, enabled, opacity) in buttons {
            if matches!(control, MediaControl::PlayPause) {
                add_rounded_box(c, layers, x, y, size, size, size / 2.0, SELECTED, None)?;
            }
            add_visual(
                c,
                layers,
                &symbol.brush.cast()?,
                x + (size - symbol.width) / 2.0,
                y + (size - symbol.height) / 2.0,
                symbol.width,
                symbol.height,
            )?
            .SetOpacity(opacity)?;
            if enabled {
                self.island_hits
                    .push(geometry.hit(x, y, size, size, IslandAction::Media(control)));
            }
            x += size + px(6.0);
        }
        // Arrows to switch players, only if more than one has something to
        // play: the built-in player is always listed.
        let others = track
            .players
            .iter()
            .filter(|player| player.id != media::LOCAL_PLAYER_ID || player.playing)
            .count();
        for (direction, symbol) in [(-1, '\u{E76B}'), (1, '\u{E76C}')] {
            if others < 2 {
                break;
            }
            if let Some(id) = track.adjacent_player(direction) {
                let label = gfx.glyph_brush(&[(symbol, 0.75)], scale, ink)?;
                add_visual(
                    c,
                    layers,
                    &label.brush.cast()?,
                    x + (size - label.width) / 2.0,
                    y + (size - label.height) / 2.0,
                    label.width,
                    label.height,
                )?;
                self.island_hits
                    .push(geometry.hit(x, y, size, size, IslandAction::Player(id)));
                x += size;
            }
        }
        Ok(())
    }

    fn draw_hub_volume(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let wide = geometry.width - 2.0 * px(INSET);
        add_rounded_box(
            &gfx.compositor,
            layers,
            px(INSET),
            0.0,
            wide,
            px(54.0),
            px(16.0),
            CARD,
            None,
        )?;
        self.draw_card_volume(
            gfx,
            layers,
            geometry,
            px(INSET + 18.0),
            wide - px(36.0),
            px(27.0),
        )
    }

    /// Clock, AI usage, CPU and RAM.
    fn draw_hub_tools(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        geometry: IslandGeometry,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let (scale, ink) = (geometry.scale, Ink::Light);
        let wide = geometry.width - 2.0 * px(INSET);
        let half = ((wide - px(GAP)) / 2.0).round();
        let high = px(94.0);
        let second = px(INSET) + half + px(GAP);
        for x in [px(INSET), second] {
            add_rounded_box(c, layers, x, 0.0, half, high, px(16.0), CARD, None)?;
        }
        let lines = system::clock_lines(w!("d MMMM dddd"));
        let pad = px(16.0);
        let write = |text: &str, x: f32, y: f32, size: f32, bold: bool, opacity: f32| {
            add_panel_text(gfx, layers, text, x, y, scale, size, bold, ink, opacity).map(|_| ())
        };
        write(&lines.time, px(INSET) + pad, px(14.0), 26.0, true, 1.0)?;
        write(&lines.date, px(INSET) + pad, px(56.0), 13.0, false, 0.6)?;
        let providers = island_providers(look);
        match providers.first() {
            Some((provider, usage, _)) => {
                let percent = usage.compact_text();
                write(&percent, second + pad, px(14.0), 26.0, true, 1.0)?;
                let name = format!("{} {}", provider.name(), say("kullanımı", "usage"));
                write(&name, second + pad, px(56.0), 13.0, false, 0.6)?;
            }
            None => write(
                say("Yapay zekâ verisi yok", "No AI usage"),
                second + pad,
                px(38.0),
                13.0,
                false,
                0.6,
            )?,
        }

        let top = high + px(GAP);
        add_rounded_box(c, layers, px(INSET), top, wide, high, px(16.0), CARD, None)?;
        let (cpu, memory) = look.hub_load.unwrap_or_default();
        for (row, name, value, colour) in [
            (0.0, "CPU", cpu, rgba(224, 123, 83, 255)),
            (1.0, "RAM", memory, rgba(240, 166, 58, 255)),
        ] {
            let y = top + px(18.0) + row * px(32.0);
            let left = px(INSET) + pad;
            add_panel_text(gfx, layers, name, left, y, scale, 13.0, false, ink, 0.6)?;
            let right = px(INSET) + wide - pad;
            let text = value.map_or_else(|| "—".to_owned(), |value| format!("{value}%"));
            add_panel_text_right(gfx, layers, &text, right, y, scale, 13.0, true, ink, 1.0)?;
            let (start, end) = (left + px(48.0), right - px(52.0));
            let line = px(6.0);
            let bar = y + px(7.0);
            let full = (end - start).max(line);
            add_rounded_box(c, layers, start, bar, full, line, line / 2.0, TRACK, None)?;
            if let Some(value) = value {
                let part = (full * f32::from(value.min(100)) / 100.0).max(line);
                add_rounded_box(c, layers, start, bar, part, line, line / 2.0, colour, None)?;
            }
        }
        Ok(())
    }

    /// The latest notifications Windows still keeps.
    fn draw_hub_toasts(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        geometry: IslandGeometry,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let wide = geometry.width - 2.0 * px(INSET);
        if look.toasts.is_empty() {
            draw_empty(
                gfx,
                layers,
                geometry,
                say("Yeni bildirim yok", "No new notifications"),
            )?;
        }
        for (index, toast) in look.toasts.iter().take(ROWS).enumerate() {
            let y = index as f32 * px(ROW + 8.0);
            let detail = if toast.body.is_empty() {
                toast.name.clone()
            } else {
                format!("{} · {}", toast.name, toast.body)
            };
            let bounds = (px(INSET), y, wide, px(ROW));
            let hit = draw_entry(
                gfx,
                layers,
                geometry,
                bounds,
                &toast.title,
                Some(&detail),
                &age(toast.minutes),
                IslandAction::Toast(index),
            )?;
            self.island_hits.push(hit);
        }
        let label = say("Bildirim merkezini aç", "Open notification centre");
        self.draw_footer(
            gfx,
            layers,
            geometry,
            label,
            IslandAction::Launch("ms-actioncenter:"),
        )
    }

    /// Copied texts, a click copies one again.
    fn draw_hub_clips(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        geometry: IslandGeometry,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        if look.clips.is_empty() {
            return draw_empty(
                gfx,
                layers,
                geometry,
                say(
                    "Kopyaladığın metinler burada görünür",
                    "Texts you copy show up here",
                ),
            );
        }
        let wide = ((geometry.width - 2.0 * px(INSET) - px(GAP)) / 2.0).floor();
        for (index, text) in look.clips.iter().enumerate() {
            let x = px(INSET) + (index % 2) as f32 * (wide + px(GAP));
            let y = (index / 2) as f32 * px(ROW + 8.0);
            let hit = draw_entry(
                gfx,
                layers,
                geometry,
                (x, y, wide, px(ROW)),
                &one_line(text),
                None,
                "",
                IslandAction::Clip(index),
            )?;
            self.island_hits.push(hit);
        }
        let label = say("Temizle", "Clear");
        self.draw_footer(gfx, layers, geometry, label, IslandAction::ClipsClear)
    }

    /// The wide button under a list.
    fn draw_footer(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        text: &str,
        action: IslandAction,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let label = gfx.text_brush_sized(text, geometry.scale, 12.0, true, Ink::Light)?;
        let wide = label.width + px(32.0);
        let x = ((geometry.width - wide) / 2.0).round();
        let (y, high) = (ROWS as f32 * px(ROW + 8.0), px(FOOTER));
        add_rounded_box(c, layers, x, y, wide, high, high / 2.0, PILL, None)?;
        add_visual(
            c,
            layers,
            &label.brush.cast()?,
            x + px(16.0),
            y + (high - label.height) / 2.0,
            label.width,
            label.height,
        )?;
        self.island_hits.push(geometry.hit(x, y, wide, high, action));
        Ok(())
    }

    /// Three-column button grid.
    fn draw_pills(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        top: f32,
        pills: &[Pill],
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let gap = px(GAP);
        let wide = ((geometry.width - 2.0 * px(INSET) - 2.0 * gap) / 3.0).floor();
        let high = px(54.0);
        for (index, &(symbol, name, target)) in pills.iter().enumerate() {
            let x = px(INSET) + (index % 3) as f32 * (wide + gap);
            let y = px(top) + (index / 3) as f32 * (high + gap);
            add_rounded_box(c, layers, x, y, wide, high, px(12.0), PILL, None)?;
            let icon = gfx.glyph_brush(&[(symbol, 1.0)], geometry.scale, Ink::Light)?;
            add_visual(
                c,
                layers,
                &icon.brush.cast()?,
                x + px(12.0),
                y + (high - icon.height) / 2.0,
                icon.width,
                icon.height,
            )?;
            let left = px(12.0) + icon.width + px(9.0);
            let room = (wide - left - px(10.0)).max(px(1.0));
            let label =
                gfx.text_brush_fitted(name, geometry.scale, 13.0, true, Ink::Light, room)?;
            add_visual(
                c,
                layers,
                &label.brush.cast()?,
                x + left,
                y + (high - label.height) / 2.0,
                label.width,
                label.height,
            )?;
            self.island_hits
                .push(geometry.hit(x, y, wide, high, IslandAction::Launch(target)));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hub_stays_in_the_middle_until_the_bar_is_crowded() {
        let room = Span {
            left: 200.0,
            right: 1700.0,
        };
        let middle = closed_span(room, 1920.0, 1.0, 360.0).unwrap_or_default();
        assert_eq!((middle.left, middle.right), (780.0, 1140.0));
        let crowded = Span {
            left: 900.0,
            right: 1700.0,
        };
        let moved = closed_span(crowded, 1920.0, 1.0, 360.0).unwrap_or_default();
        assert_eq!((moved.left, moved.right), (900.0, 1260.0));
        let full = Span {
            left: 900.0,
            right: 1000.0,
        };
        assert!(closed_span(full, 1920.0, 1.0, 360.0).is_none());
    }

    #[test]
    fn every_hub_page_of_buttons_fits_under_the_tabs() {
        let page = HUB_BODY - TABS;
        let bottom = |top: f32, count: usize| {
            let rows = count.div_ceil(3) as f32;
            top + rows * 54.0 + (rows - 1.0) * GAP
        };
        assert!(bottom(0.0, sites().len()) <= page);
        assert!(bottom(0.0, shortcuts().len()) <= page);
        assert!(bottom(66.0, controls().len()) <= page);
        assert!(bottom(66.0, devices().len()) <= page);
        assert!(ROWS as f32 * (ROW + 8.0) + FOOTER <= page);
        assert!(crate::clips::KEPT.div_ceil(2) <= ROWS);
    }

    #[test]
    fn list_labels_stay_short() {
        assert_eq!(one_line("  a\n\tb  c "), "a b c");
        assert_eq!(one_line(&"x".repeat(500)).len(), 120);
        assert!(age(59).starts_with("59"));
        assert!(age(125).starts_with('2'));
        assert!(age(3000).starts_with('2'));
    }
}
