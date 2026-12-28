//! The black notch and its tabbed panel.
//!
//! Player, AI usage and shelf reuse the island's drawing code. The other tabs
//! only live here.

use anyhow::Result;
use camdok_config::NotchTab;
use camdok_shell::{power_mode::PowerMode, system};
use windows::{
    Win32::System::SystemInformation::GetLocalTime,
    UI::{
        Color,
        Composition::{CompositionSurfaceBrush, ShapeVisual, SpriteVisual, VisualCollection},
    },
    core::{Interface, w},
};
use windows_numerics::{Vector2, Vector3};

use camdok_shell::boost::{Booster, Source};
use crate::{
    gfx::{Gfx, Ink, TransportGlyph},
    media::{self, Control as MediaControl, Track},
    strings::own as say,
    switches::{State, Switch},
};

use super::{
    Island, IslandAction, IslandHit, Look, MenuBar, ProgressControls, Span, glyph,
    island::{
        IslandGeometry, draw_compact_player, draw_compact_usage, draw_music_visualizer,
        island_providers, track_title,
    },
    VolumeControls, VolumeTrack, Wave,
    merged::{Reveal, content_span, merged_span, merged_surface},
    paint::{
        add_panel_text, add_panel_text_right, add_rounded_box, add_visual, retained_rounded_box,
        rgba,
    },
    render::track_cover_tint,
    shelf_panel,
};

/// Closed notch sticks out this much below the bar (logical px).
pub(super) const HUB_DROP: f32 = 8.0;
/// Tabs + page + bottom padding.
const HUB_BODY: f32 = 172.0;
/// Height of the controls page.
const CONTROLS: f32 = 160.0;
const OPEN_WIDTH: f32 = 384.0;
/// Rounded corners at both ends, keep content out of them.
const SHOULDER: f32 = 12.0;
const USAGE_WIDTH: f32 = 145.0;
/// The small notch: empty, and what a song and each AI add to it.
const SMALL_WIDTH: f32 = 112.0;
const SMALL_HEIGHT: f32 = 18.0;
const SMALL_SONG: f32 = 92.0;
const SMALL_USAGE: f32 = 52.0;
const TABS: f32 = 28.0;
const INSET: f32 = 16.0;
const GAP: f32 = 6.0;
/// Notifications that fit on their page, and rows of copied texts.
pub(super) const ROWS: usize = 3;
const ROW: f32 = 34.0;
const HEAD: f32 = 22.0;
/// Middle of the song's line and top of the times under it.
const LINE: f32 = 88.0;
const TIMES: f32 = 101.0;

const CARD: Color = rgba(21, 22, 25, 255);
const PILL: Color = rgba(29, 30, 34, 255);
const TILE: Color = rgba(44, 45, 50, 255);
/// The filled part of a slider and whatever is on.
const LIT: Color = rgba(240, 240, 236, 255);
const AMBER: Color = rgba(255, 159, 10, 255);
const MUSIC_NOTE: char = '\u{EC4F}';
const TRACK: Color = rgba(52, 53, 59, 255);

/// (glyph, label, what it opens)
type Pill = (char, &'static str, &'static str);

/// How tall the open panel is. The AI usage and the shelf bring their own
/// content, which may need more.
pub(super) fn body(look: &Look) -> f32 {
    match look.panel {
        Some(Island::Usage) => TABS + look.usage_content_height().min(300.0),
        Some(Island::Shelf) => TABS + shelf_panel::height(&look.shelf),
        Some(Island::Controls) => TABS + CONTROLS + 10.0,
        _ => 0.0,
    }
    .max(HUB_BODY)
}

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

/// Picks a crisp monochrome Segoe Fluent glyph for a notch site or tool.
fn site_glyph(icon: &str, target: &str) -> char {
    match icon.trim().to_ascii_lowercase().as_str() {
        "video" => '\u{E714}',
        "music" => '\u{E8D6}',
        "search" => '\u{E721}',
        "chat" => '\u{E8F2}',
        "ai" | "spark" => '\u{E945}',
        "code" => '\u{E943}',
        "terminal" => '\u{E756}',
        "folder" => '\u{E8B7}',
        "mail" => '\u{E715}',
        "tool" => '\u{E90F}',
        "web" | "globe" => '\u{E774}',
        _ => {
            let lower = target.to_ascii_lowercase();
            if lower.contains("youtube") || lower.contains("twitch") || lower.contains("vimeo") {
                '\u{E714}'
            } else if lower.contains("spotify")
                || lower.contains("music")
                || lower.contains("soundcloud")
            {
                '\u{E8D6}'
            } else if lower.contains("google")
                || lower.contains("bing")
                || lower.contains("duckduckgo")
            {
                '\u{E721}'
            } else if lower.contains("discord")
                || lower.contains("whatsapp")
                || lower.contains("telegram")
            {
                '\u{E8F2}'
            } else if lower.contains("claude")
                || lower.contains("chatgpt")
                || lower.contains("gemini")
                || lower.contains("openai")
            {
                '\u{E945}'
            } else if lower.contains("github")
                || lower.contains("gitlab")
                || lower.contains("stackoverflow")
            {
                '\u{E943}'
            } else if lower.ends_with(".exe")
                || lower.ends_with(".bat")
                || lower.ends_with(".cmd")
            {
                '\u{E756}'
            } else if lower.starts_with("http://") || lower.starts_with("https://") {
                '\u{E774}'
            } else {
                '\u{E90F}'
            }
        }
    }
}

/// Compact host or filename shown under a notch site/tool title.
fn site_subtitle(target: &str) -> String {
    let trimmed = target.trim();
    if let Some(rest) = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
    {
        let host = rest.split('/').next().unwrap_or(rest);
        return host.strip_prefix("www.").unwrap_or(host).to_owned();
    }
    std::path::Path::new(trimmed)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(trimmed)
        .to_owned()
}

/// A switch of the controls tab.
struct Tile {
    symbol: char,
    name: &'static str,
    state: String,
    on: bool,
    action: IslandAction,
}

/// What cannot be read or changed from here opens its page in Settings.
fn tiles(state: &State, muted: Option<bool>) -> [Tile; 6] {
    let switch = |known: Option<bool>, action, page| match known {
        Some(_) => IslandAction::Switch(action),
        None => IslandAction::Launch(page),
    };
    let on_off = |known: Option<bool>| {
        match known {
            Some(true) => say("Açık", "On"),
            Some(false) => say("Kapalı", "Off"),
            None => say("Ayarlar", "Settings"),
        }
        .to_owned()
    };
    let missing = || say("Yok", "None").to_owned();
    let microphone = state.microphone_muted.map(|muted| !muted);
    [
        Tile {
            symbol: '\u{E708}',
            name: say("Gece ışığı", "Night light"),
            state: on_off(state.night_light),
            on: state.night_light == Some(true),
            action: switch(state.night_light, Switch::NightLight, "ms-settings:nightlight"),
        },
        Tile {
            symbol: '\u{E7ED}',
            name: say("Odaklan", "Focus"),
            state: on_off(state.do_not_disturb),
            on: state.do_not_disturb == Some(true),
            action: switch(
                state.do_not_disturb,
                Switch::DoNotDisturb,
                "ms-settings:notifications",
            ),
        },
        Tile {
            symbol: if muted == Some(true) { glyph::MUTE } else { glyph::VOLUME[3] },
            name: say("Sustur", "Mute"),
            state: match muted {
                Some(true) => say("Sessiz", "Muted"),
                Some(false) => say("Ses açık", "Sound on"),
                None => say("Yok", "None"),
            }
            .to_owned(),
            on: muted == Some(true),
            action: if muted.is_some() {
                IslandAction::Mute
            } else {
                IslandAction::Launch("ms-settings:sound")
            },
        },
        Tile {
            symbol: '\u{E7F6}',
            name: say("Ses çıkışı", "Output"),
            state: state.output.clone().unwrap_or_else(missing),
            on: false,
            action: match &state.output {
                Some(_) => IslandAction::Switch(Switch::NextOutput),
                None => IslandAction::Launch("ms-settings:sound"),
            },
        },
        Tile {
            symbol: glyph::MICROPHONE,
            name: say("Mikrofon", "Microphone"),
            state: match microphone {
                Some(_) => on_off(microphone),
                None => missing(),
            },
            on: microphone == Some(true),
            action: switch(microphone, Switch::Microphone, "ms-settings:sound"),
        },
        Tile {
            symbol: '\u{E9E9}',
            name: say("Ses girişi", "Input"),
            state: state.input.clone().unwrap_or_else(missing),
            on: false,
            action: match &state.input {
                Some(_) => IslandAction::Switch(Switch::NextInput),
                None => IslandAction::Launch("ms-settings:sound"),
            },
        },
    ]
}

/// The wide buttons above the shortcuts.
fn quick() -> [Pill; 3] {
    [
        ('\u{E8C6}', say("Alıntı", "Snip"), "ms-screenclip:"),
        (
            '\u{E9D9}',
            say("Görevler", "Tasks"),
            "taskmgr.exe",
        ),
        (
            '\u{E713}',
            say("Ayarlar", "Settings"),
            "ms-settings:",
        ),
    ]
}

fn shortcuts() -> [Pill; 6] {
    [
        ('\u{E8EF}', say("Hesap", "Calculator"), "calc.exe"),
        ('\u{E70B}', say("Not", "Notepad"), "notepad.exe"),
        ('\u{E790}', "Paint", "mspaint.exe"),
        ('\u{E896}', say("İndirilen", "Downloads"), "shell:Downloads"),
        ('\u{EB9F}', say("Resimler", "Pictures"), "shell:My Pictures"),
        ('\u{E74D}', say("Çöp", "Bin"), "shell:RecycleBinFolder"),
    ]
}

fn devices() -> [Pill; 3] {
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
        (
            glyph::CAMERA,
            say("Kamera izni", "Camera access"),
            "ms-settings:privacy-webcam",
        ),
    ]
}

/// Days of the week `day` falls in, Monday first. `weekday` counts from
/// Sunday, as Windows does.
fn week_of(year: u16, month: u16, day: u16, weekday: u16) -> [u16; 7] {
    let length = |year: u16, month: u16| match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let before = length(year, if month == 1 { 12 } else { month - 1 });
    let this = length(year, month);
    let monday = i32::from(day) - i32::from((weekday + 6) % 7);
    std::array::from_fn(|index| match monday + index as i32 {
        date if date < 1 => (date + before) as u16,
        date if date > this => (date - this) as u16,
        date => date as u16,
    })
}

/// Breaks a copied text into lines for a small card.
fn wrap(text: &str, room: usize, lines: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let full = out.len() == lines;
        match out.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= room => {
                line.push(' ');
                line.push_str(word);
            }
            _ if full => break,
            _ => out.push(word.chars().take(80).collect()),
        }
    }
    out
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
    let (scale, ink, pad) = (geometry.scale, Ink::Light, px(11.0));
    add_rounded_box(c, layers, x, y, wide, high, px(10.0), PILL, None)?;
    let mut room = wide - 2.0 * pad;
    if !note.is_empty() {
        let label = gfx.text_brush_sized(note, scale, 10.0, false, ink)?;
        add_visual(
            c,
            layers,
            &label.brush.cast()?,
            x + wide - pad - label.width,
            y + px(4.0),
            label.width,
            label.height,
        )?
        .SetOpacity(0.5)?;
        room -= label.width + px(10.0);
    }
    let top = gfx.text_brush_fitted(title, scale, 11.5, true, ink, room.max(px(1.0)))?;
    let title_y = match detail {
        Some(_) => px(2.0),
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
        let label = gfx.text_brush_fitted(detail, scale, 10.5, false, ink, room)?;
        add_visual(
            c,
            layers,
            &label.brush.cast()?,
            x + pad,
            y + px(17.0),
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
    let label = gfx.text_brush_sized(text, geometry.scale, 12.0, false, Ink::Light)?;
    add_visual(
        &gfx.compositor,
        layers,
        &label.brush.cast()?,
        (geometry.width - label.width) / 2.0,
        geometry.px(56.0),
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

/// Centred on the bar, pushed aside if the icons need the space.
/// `None` when it doesn't fit at all.
/// The song to show. The built-in player also reports itself while it has
/// nothing to play; that is no song.
pub(super) fn song(look: &Look) -> Option<&Track> {
    look.track.as_ref().filter(|track| {
        track.playing || track.timeline.is_some() || !track.title.trim().is_empty()
    })
}

pub(super) fn player_name(track: &Track) -> Option<&str> {
    track
        .players
        .iter()
        .find(|player| player.id == track.player)
        .map(|player| player.name.as_str())
        .filter(|name| !name.is_empty())
}

/// In percent; `None` is the app as it is.
fn next_boost(now: Option<u32>) -> Option<u32> {
    match now {
        None => Some(150),
        Some(150) => Some(200),
        Some(200) => Some(300),
        Some(_) => None,
    }
}

/// Width and, where it is lower than the bar, height of the small notch.
fn small_size(song: bool, providers: usize) -> (f32, Option<f32>) {
    if !song && providers == 0 {
        return (SMALL_WIDTH, Some(SMALL_HEIGHT));
    }
    let song = if song { SMALL_SONG } else { 0.0 };
    let wide = 2.0 * SHOULDER + song + SMALL_USAGE * providers as f32;
    (wide.max(SMALL_WIDTH), None)
}

fn closed_span(room: Span, width: f32, scale: f32, closed: f32) -> Option<Span> {
    let wide = (closed * scale).round().min(room.width());
    if wide < closed.min(120.0) * scale {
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

/// Only the cover at one end and the moving bars at the other.
fn draw_small_player(
    gfx: &Gfx,
    layers: &VisualCollection,
    geometry: IslandGeometry,
    height: f32,
    track: &Track,
    cover: Option<&CompositionSurfaceBrush>,
    look: &Look,
) -> Result<Vec<ShapeVisual>> {
    let px = |v| geometry.px(v);
    let side = px(18.0).min(height);
    if let Some(cover) = cover {
        add_visual(
            &gfx.compositor,
            layers,
            &cover.cast()?,
            px(8.0),
            ((height - side) / 2.0).round(),
            side,
            side,
        )?
        .SetOpacity(if track.playing { 1.0 } else { 0.7 })?;
    }
    if !look.widgets.music_visualizer {
        return Ok(Vec::new());
    }
    let left = geometry.width - px(8.0) - px(14.0);
    draw_music_visualizer(gfx, layers, geometry, left, height, track.playing)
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
        let (closed, low) = if look.widgets.notch_compact {
            small_size(song(look).is_some(), island_providers(look).len())
        } else {
            (f32::from(look.widgets.notch_width), None)
        };
        let Some(span) = closed_span(
            room,
            width,
            look.scale,
            closed,
        ) else {
            return Ok(());
        };
        let closed_height = low.map_or(bar_height + px(look.widgets.drop()), |low| {
            px(low).min(bar_height)
        });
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
        if self.over_game {
            self.draw_rim(gfx, look, layers, span, closed_height)?;
        }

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
                let top = look.panel_top(bar_height);
                self.draw_hub_panel(gfx, look, layers, width, top, closed, tab)
            }
            None => self.draw_hub_closed(gfx, look, layers, span, closed_height, cover),
        }
    }

    /// Light along the notch's edge, brightest in the middle, which tells it
    /// from a game that is just as black.
    fn draw_rim(
        &self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        span: Span,
        height: f32,
    ) -> Result<()> {
        let c = &gfx.compositor;
        let light = c.CreateLinearGradientBrush()?;
        light.SetStartPoint(Vector2::new(0.0, 0.0))?;
        light.SetEndPoint(Vector2::new(1.0, 0.0))?;
        for (at, shine) in [(0.0, 18), (0.5, 150), (1.0, 18)] {
            let stop = c.CreateColorGradientStopWithOffsetAndColor(
                at,
                rgba(255, 255, 255, shine),
            )?;
            light.ColorStops()?.Append(&stop)?;
        }
        let line = look.scale.round().max(1.0);
        let rim = c.CreateMaskBrush()?;
        rim.SetSource(&light)?;
        rim.SetMask(&gfx.island_outline(span.width(), height, look.scale, line)?)?;
        add_visual(c, layers, &rim.cast()?, span.left, 0.0, span.width(), height)?;
        Ok(())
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
        let small = look.widgets.notch_compact;
        let providers = island_providers(look);
        let usage = if providers.is_empty() {
            0.0
        } else {
            let (each, most) = match (small, song(look)) {
                (false, _) => (USAGE_WIDTH, inner.width() / 2.0),
                (true, None) => (SMALL_USAGE, inner.width()),
                (true, Some(_)) => (SMALL_USAGE, inner.width() - px(SMALL_SONG)),
            };
            px(each * providers.len() as f32).min(most.max(0.0))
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
        if let Some(track) = song(look) {
            let (content, geometry) = segment(Span {
                left: inner.left,
                right: middle,
            })?;
            self.music_bars = if small {
                draw_small_player(gfx, &content, geometry, height, track, cover, look)?
            } else {
                draw_compact_player(gfx, &content, geometry, height, track, cover, look)?
            };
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
        let (content, _shape, clip) = merged_surface(
            gfx,
            look,
            look.island_popup_theme(),
            &group.Children()?,
            self.panel_span,
            bar_height,
            height,
            None,
            Some(match (tab, song(look)) {
                (Island::Music, Some(track)) => track_cover_tint(Some(track), false),
                _ => [0, 0, 0],
            }),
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
            Island::Sites => self.draw_hub_sites(gfx, look, &page, geometry)?,
            Island::Notifications => self.draw_hub_toasts(gfx, look, &page, geometry)?,
            Island::Clipboard => self.draw_hub_clips(gfx, look, &page, geometry)?,
            Island::Tools => self.draw_hub_tools(gfx, look, &page, geometry)?,
            Island::Controls => self.draw_hub_controls(gfx, look, &page, geometry)?,
            Island::Shortcuts => self.draw_hub_shortcuts(gfx, &page, geometry)?,
            Island::Devices => self.draw_hub_devices(gfx, look, &page, geometry)?,
            Island::Volume | Island::Notice => {}
        }
        layers.InsertAtTop(&group)?;
        self.animate_merged(gfx, look, &clip, closed)?;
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
        // Something is listening right now.
        if look.status.privacy.microphone {
            let dot = px(6.0);
            add_rounded_box(c, layers, px(18.0), px(11.0), dot, dot, dot / 2.0, AMBER, None)?;
        }
        let (wide, high, top) = (px(21.0), px(22.0), px(3.0));
        // The gear stands apart, behind a hairline.
        let apart = px(9.0);
        let total = buttons.len() as f32 * wide + apart;
        let last = buttons.len() - 1;
        let mut x = ((geometry.width - total) / 2.0).round();
        for (index, (symbol, lit, action)) in buttons.into_iter().enumerate() {
            if index == last {
                let line = px(1.0).max(1.0);
                add_rounded_box(
                    c,
                    layers,
                    x + (apart - line) / 2.0,
                    top + px(5.0),
                    line,
                    px(12.0),
                    0.0,
                    TRACK,
                    None,
                )?;
                x += apart;
            }
            let label = gfx.glyph_brush(&[(symbol, 1.0)], geometry.scale * 0.8, Ink::Light)?;
            add_visual(
                c,
                layers,
                &label.brush.cast()?,
                x + (wide - label.width) / 2.0,
                top + (high - label.height) / 2.0,
                label.width,
                label.height,
            )?
            .SetOpacity(if lit { 1.0 } else { 0.55 })?;
            if lit {
                let dot = px(3.0);
                let white = rgba(255, 255, 255, 255);
                let left = x + (wide - dot) / 2.0;
                add_rounded_box(c, layers, left, top + high, dot, dot, dot / 2.0, white, None)?;
            }
            self.island_hits
                .push(geometry.hit(x, top, wide, high, action));
            x += wide;
        }
        Ok(())
    }

    /// How loud the player, or everything, is made, beside its volume. A click
    /// goes on to the next step.
    fn draw_boost(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        (left, center_y): (f32, f32),
        all: bool,
    ) -> Result<()> {
        // Another player now: that one was not asked to be loud.
        let name = song(look).and_then(player_name);
        if !all
            && let Some(Source::App(source)) = self.booster.as_ref().map(Booster::source)
            && name != Some(source.as_str())
        {
            self.booster = None;
        }
        // From the look, which is what decides whether to draw again.
        let percent = look
            .boost
            .filter(|(of_all, _)| self.booster.is_some() && *of_all == all)
            .map(|(_, percent)| percent);
        if (name.is_none() && !all) || self.status.volume.is_none() {
            return Ok(());
        }
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let (wide, high) = (px(if all { 48.0 } else { 42.0 }), px(18.0));
        let top = (center_y - high / 2.0).round();
        let (fill, ink) = if percent.is_some() {
            (rgba(255, 255, 255, 235), Ink::Dark)
        } else {
            (TILE, Ink::Light)
        };
        add_rounded_box(c, layers, left.round(), top, wide, high, high / 2.0, fill, None)?;
        let text = format!("%{}", percent.unwrap_or(100));
        let label = gfx.text_brush_sized(&text, geometry.scale, 10.5, true, ink)?;
        add_visual(
            c,
            layers,
            &label.brush.cast()?,
            (left + (wide - label.width) / 2.0).round(),
            (center_y - label.height / 2.0).round(),
            label.width,
            label.height,
        )?;
        self.island_hits
            .push(geometry.hit(left, top - px(4.0), wide, high + px(8.0), IslandAction::Boost(all)));
        Ok(())
    }

    /// Off, half as loud again, twice, three times, off.
    pub(super) fn boost_next(&mut self, all: bool) {
        let source = if all {
            Source::All
        } else {
            let Some(name) = self.look.as_ref().and_then(song).and_then(player_name) else {
                return;
            };
            Source::App(name.to_owned())
        };
        let same = self.booster.as_ref().filter(|booster| *booster.source() == source);
        match next_boost(same.map(Booster::percent)) {
            None => self.booster = None,
            Some(percent) => match same {
                Some(booster) => booster.set_percent(percent),
                None => {
                    // Only one at a time, and the old one first puts back what it
                    // turned down.
                    self.booster = None;
                    self.booster = Some(Booster::start(source, percent));
                }
            },
        }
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
        let (scale, ink) = (geometry.scale, Ink::Light);
        let wide = px(120.0);
        let left = (geometry.width - wide) / 2.0;
        self.draw_card_volume(gfx, layers, geometry, left, wide, px(TIMES + 9.0))?;
        let beside = (left + wide + px(12.0), px(TIMES + 9.0));
        self.draw_boost(gfx, look, layers, geometry, beside, false)?;
        let (x, y, art) = (px(INSET + 4.0), px(6.0), px(64.0));
        let text_left = x + art + px(16.0);
        let Some(track) = song(look) else {
            add_rounded_box(c, layers, x, y, art, art, px(10.0), TILE, None)?;
            draw_glyph(gfx, layers, MUSIC_NOTE, scale * 1.5, (x, y, art, art), 0.45)?;
            let title = say("Şu an bir şey çalmıyor", "Nothing is playing");
            let hint = say("Şarkı açınca burada görünür", "Songs show up here");
            let (first, second) = (px(20.0), px(41.0));
            add_panel_text(gfx, layers, title, text_left, first, scale, 14.0, true, ink, 1.0)?;
            add_panel_text(gfx, layers, hint, text_left, second, scale, 11.5, false, ink, 0.6)?;
            return Ok(());
        };
        if let Some((_, cover)) = &self.popup_cover {
            let image = add_visual(c, layers, &cover.cast()?, x, y, art, art)?;
            round_corners(gfx, &image, art, px(10.0))?;
        }
        // Which player it comes from, on the corner of the cover.
        let player = track.players.iter().find(|player| player.id == track.player);
        let spotify = player.is_some_and(|player| player.name.to_lowercase().contains("spotify"));
        let (side, black) = (px(22.0), rgba(0, 0, 0, 255));
        let (left, top) = (x + art - px(14.0), y + art - px(14.0));
        add_rounded_box(c, layers, left, top, side, side, px(7.0), black, None)?;
        let edge = px(3.0);
        let inside = side - 2.0 * edge;
        let colour = if spotify { rgba(30, 215, 96, 255) } else { TILE };
        add_rounded_box(
            c,
            layers,
            left + edge,
            top + edge,
            inside,
            inside,
            inside / 2.0,
            colour,
            None,
        )?;
        let note = gfx.glyph_brush(
            &[(MUSIC_NOTE, 1.0)],
            scale * 0.6,
            if spotify { Ink::Dark } else { Ink::Light },
        )?;
        add_visual(
            c,
            layers,
            &note.brush.cast()?,
            left + (side - note.width) / 2.0,
            top + (side - note.height) / 2.0,
            note.width,
            note.height,
        )?;

        let buttons = self.draw_hub_transport(gfx, layers, geometry, track)?;
        let room = (buttons - text_left - px(8.0)).max(px(1.0));
        for (text, size, bold, y, opacity) in [
            (track_title(track), 14.5, true, 18.0, 1.0),
            (track.artist.as_str(), 12.0, false, 39.0, 0.65),
        ] {
            let label = gfx.text_brush_fitted(text, scale, size, bold, ink, room)?;
            add_visual(
                c,
                layers,
                &label.brush.cast()?,
                text_left,
                px(y),
                label.width,
                label.height,
            )?
            .SetOpacity(opacity)?;
        }
        self.draw_hub_line(gfx, layers, geometry, track)
    }

    /// The song's line: a wave for what has played, straight for the rest.
    fn draw_hub_line(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        track: &Track,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let Some(timeline) = track.timeline else {
            return Ok(());
        };
        let left = px(INSET + 4.0);
        let width = (geometry.width - 2.0 * left).max(px(1.0));
        if track.seekable() {
            self.island_hits.push(geometry.hit(
                left,
                px(LINE - 9.0),
                width,
                px(18.0),
                IslandAction::Seek(Span {
                    left: geometry.left + left,
                    right: geometry.left + left + width,
                }),
            ));
        }
        let (_, fill) = retained_rounded_box(
            c,
            layers,
            left,
            px(LINE - 1.0),
            width,
            px(2.0),
            px(1.0),
            rgba(255, 255, 255, 70),
            None,
        )?;
        let high = px(9.0);
        let wave = gfx.wave_brush(width, high, geometry.scale)?;
        let played = add_visual(
            c,
            layers,
            &wave.cast()?,
            left,
            px(LINE) - high / 2.0,
            width,
            high,
        )?;
        played.SetOpacity(0.75)?;
        let cover = c.CreateInsetClip()?;
        played.SetClip(&cover)?;
        let (mark, _) = retained_rounded_box(
            c,
            layers,
            left,
            px(LINE - 6.0),
            px(3.0),
            px(12.0),
            px(1.5),
            rgba(255, 255, 255, 255),
            None,
        )?;
        let label = gfx.text_brush_sized("0:00", geometry.scale, 11.0, false, Ink::Light)?;
        let time = || -> Result<SpriteVisual> {
            let visual = add_visual(
                c,
                layers,
                &label.brush.cast()?,
                left,
                px(TIMES),
                label.width,
                label.height,
            )?;
            visual.SetOpacity(0.7)?;
            Ok(visual)
        };
        let mut controls = ProgressControls {
            fill,
            elapsed: time()?,
            total: time()?,
            geometry,
            left,
            width,
            wave: Some(Wave {
                cover,
                mark,
                middle: LINE,
                times: TIMES,
            }),
            elapsed_seconds: None,
            total_seconds: None,
        };
        controls.paint(gfx, timeline, std::time::Instant::now())?;
        self.progress_controls = Some(controls);
        Ok(())
    }

    /// Previous, play and next at the right end. Returns where they start.
    fn draw_hub_transport(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        track: &Track,
    ) -> Result<f32> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let play = if track.playing {
            TransportGlyph::Pause
        } else {
            TransportGlyph::Play
        };
        let buttons = [
            (MediaControl::Previous, TransportGlyph::Previous, 1.0, track.previous),
            (MediaControl::PlayPause, play, 1.5, track.toggle),
            (MediaControl::Next, TransportGlyph::Next, 1.0, track.next),
        ];
        let (size, y) = (px(38.0), px(19.0));
        // Another player's song is one more step to the right.
        let others = track
            .players
            .iter()
            .filter(|player| player.id != media::LOCAL_PLAYER_ID || player.playing)
            .count();
        let switch = track.adjacent_player(1).filter(|_| others > 1);
        let extra = if switch.is_some() { px(18.0) } else { 0.0 };
        let start = geometry.width - px(INSET) - 3.0 * size - extra;
        let mut x = start;
        for (control, symbol, large, enabled) in buttons {
            let symbol = gfx.transport_brush(symbol, geometry.scale * large, Ink::Light)?;
            add_visual(
                c,
                layers,
                &symbol.brush.cast()?,
                x + (size - symbol.width) / 2.0,
                y + (size - symbol.height) / 2.0,
                symbol.width,
                symbol.height,
            )?
            .SetOpacity(if enabled { 1.0 } else { 0.45 })?;
            if enabled {
                self.island_hits
                    .push(geometry.hit(x, y, size, size, IslandAction::Media(control)));
            }
            x += size;
        }
        if let Some(id) = switch {
            draw_glyph(gfx, layers, '\u{E76C}', geometry.scale * 0.6, (x, y, extra, size), 0.6)?;
            self.island_hits
                .push(geometry.hit(x, y, extra, size, IslandAction::Player(id)));
        }
        Ok(start)
    }

    fn draw_hub_sites(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        geometry: IslandGeometry,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let (scale, ink) = (geometry.scale, Ink::Light);
        let (wide, high) = (third(geometry), px(44.0));
        let glass_fill = rgba(255, 255, 255, 16);
        let glass_border = Some(rgba(255, 255, 255, 30));
        let badge_fill = rgba(255, 255, 255, 24);
        let badge_border = Some(rgba(255, 255, 255, 42));

        let shown = look.notch_sites.len().min(5);
        for (index, site) in look.notch_sites.iter().take(shown).enumerate() {
            let x = px(INSET) + (index % 3) as f32 * (wide + px(GAP));
            let y = px(12.0) + (index / 3) as f32 * (high + px(GAP));
            add_rounded_box(c, layers, x, y, wide, high, px(12.0), glass_fill, glass_border)?;
            let side = px(26.0);
            let (left, top) = (x + px(8.0), y + (high - side) / 2.0);
            add_rounded_box(
                c,
                layers,
                left,
                top,
                side,
                side,
                px(8.0),
                badge_fill,
                badge_border,
            )?;
            let glyph = site_glyph(&site.icon, &site.target);
            draw_glyph(gfx, layers, glyph, scale * 0.85, (left, top, side, side), 0.94)?;
            let text = left + side + px(8.0);
            let arrow_room = px(14.0);
            let room = (x + wide - text - arrow_room).max(px(1.0));
            let subtitle = site_subtitle(&site.target);
            for (value, size, bold, down, opacity) in [
                (site.name.as_str(), 11.5, true, 6.0, 0.96),
                (subtitle.as_str(), 9.5, false, 22.0, 0.56),
            ] {
                let label = gfx.text_brush_fitted(value, scale, size, bold, ink, room)?;
                add_visual(
                    c,
                    layers,
                    &label.brush.cast()?,
                    text,
                    y + px(down),
                    label.width,
                    label.height,
                )?
                .SetOpacity(opacity)?;
            }
            draw_glyph(
                gfx,
                layers,
                '\u{E8A7}',
                scale * 0.58,
                (x + wide - px(16.0), y + px(6.0), px(11.0), px(11.0)),
                0.34,
            )?;
            self.island_hits
                .push(geometry.hit(x, y, wide, high, IslandAction::Site(index)));
        }

        // Sleek monochrome "+ Add" glass tile right inside the grid so users
        // can add custom websites or local tools in one click.
        let add_x = px(INSET) + (shown % 3) as f32 * (wide + px(GAP));
        let add_y = px(12.0) + (shown / 3) as f32 * (high + px(GAP));
        add_rounded_box(
            c,
            layers,
            add_x,
            add_y,
            wide,
            high,
            px(12.0),
            rgba(255, 255, 255, 9),
            Some(rgba(255, 255, 255, 48)),
        )?;
        let side = px(26.0);
        let (left, top) = (add_x + px(8.0), add_y + (high - side) / 2.0);
        add_rounded_box(
            c,
            layers,
            left,
            top,
            side,
            side,
            px(8.0),
            rgba(255, 255, 255, 22),
            Some(rgba(255, 255, 255, 56)),
        )?;
        draw_glyph(gfx, layers, '\u{E710}', scale * 0.82, (left, top, side, side), 0.96)?;
        let text = left + side + px(8.0);
        let room = (add_x + wide - text - px(6.0)).max(px(1.0));
        for (value, size, bold, down, opacity) in [
            (say("Ekle", "Add"), 11.5, true, 6.0, 0.92),
            (say("Site veya araç", "Site or tool"), 9.5, false, 22.0, 0.56),
        ] {
            let label = gfx.text_brush_fitted(value, scale, size, bold, ink, room)?;
            add_visual(
                c,
                layers,
                &label.brush.cast()?,
                text,
                add_y + px(down),
                label.width,
                label.height,
            )?
            .SetOpacity(opacity)?;
        }
        self.island_hits
            .push(geometry.hit(add_x, add_y, wide, high, IslandAction::EditSites));
        Ok(())
    }

    /// Brightness and volume, six switches and the power modes.
    fn draw_hub_controls(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        geometry: IslandGeometry,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let state = look.switches.clone().unwrap_or_default();
        let gap = px(GAP);
        let bar = px(26.0);
        let has_power = state.power.is_some();
        let high = px(CONTROLS) - if has_power { bar + gap } else { 0.0 };
        let wide = px(48.0);
        let mut left = px(INSET);
        if let Some(percent) = self.light_target.or(state.brightness) {
            let slider = (left, wide, high);
            let controls = self.draw_tall(gfx, layers, geometry, slider, percent, '\u{E706}', true)?;
            self.light_controls = Some(controls);
            left += wide + gap;
        }
        if let Some(volume) = self.status.volume {
            let symbol = if volume.muted { glyph::MUTE } else { glyph::VOLUME[3] };
            let percent = self.volume_target.unwrap_or(volume.percent);
            // How loud everything is made has its place under it.
            let below = px(24.0);
            let high = high - below;
            let slider = (left, wide, high);
            let boost = (left, high + below - px(9.0));
            self.draw_boost(gfx, look, layers, geometry, boost, true)?;
            // Before the slider's own area, so that it is the one clicked.
            let button = px(26.0);
            self.island_hits.push(geometry.hit(
                left + (wide - button) / 2.0,
                high - button - px(3.0),
                button,
                button,
                IslandAction::Mute,
            ));
            let controls = self.draw_tall(gfx, layers, geometry, slider, percent, symbol, false)?;
            self.volume_controls = Some(controls);
            left += wide + gap;
        }
        let tiles = tiles(&state, self.status.volume.map(|volume| volume.muted));
        let tile = ((geometry.width - px(INSET) - left - 2.0 * gap) / 3.0).floor();
        let tall = ((high - gap) / 2.0).floor();
        for (index, item) in tiles.iter().enumerate() {
            let x = left + (index % 3) as f32 * (tile + gap);
            let y = (index / 3) as f32 * (tall + gap);
            self.draw_tile(gfx, layers, geometry, (x, y, tile, tall), item)?;
        }
        if let Some(mode) = state.power {
            self.draw_power(gfx, layers, geometry, (high + gap, bar), mode)?;
        }
        Ok(())
    }

    /// Battery, balanced or performance, side by side.
    fn draw_power(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        (top, high): (f32, f32),
        chosen: Option<PowerMode>,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let (left, inset) = (px(INSET), px(2.0));
        let wide = geometry.width - 2.0 * left;
        add_rounded_box(c, layers, left, top, wide, high, px(10.0), PILL, None)?;
        let part = ((wide - 2.0 * inset) / 3.0).floor();
        for (index, (mode, name)) in [
            (PowerMode::Efficiency, say("Pil", "Battery")),
            (PowerMode::Balanced, say("Dengeli", "Balanced")),
            (PowerMode::Performance, say("Performans", "Performance")),
        ]
        .into_iter()
        .enumerate()
        {
            let x = left + inset + index as f32 * part;
            let lit = chosen == Some(mode);
            if lit {
                let (y, tall) = (top + inset, high - 2.0 * inset);
                add_rounded_box(c, layers, x, y, part, tall, px(8.0), LIT, None)?;
            }
            let ink = if lit { Ink::Dark } else { Ink::Light };
            let label = gfx.text_brush_sized(name, geometry.scale, 11.0, true, ink)?;
            add_visual(
                c,
                layers,
                &label.brush.cast()?,
                x + (part - label.width) / 2.0,
                top + (high - label.height) / 2.0,
                label.width,
                label.height,
            )?
            .SetOpacity(if lit { 1.0 } else { 0.7 })?;
            self.island_hits.push(geometry.hit(
                x,
                top,
                part,
                high,
                IslandAction::Switch(Switch::Power(mode)),
            ));
        }
        Ok(())
    }

    /// A slider filled from below, its figure on top and `symbol` at the
    /// bottom.
    #[expect(clippy::too_many_arguments, reason = "plain drawing helper")]
    fn draw_tall(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        (left, wide, high): (f32, f32, f32),
        percent: u8,
        symbol: char,
        light: bool,
    ) -> Result<VolumeControls> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let radius = px(14.0);
        add_rounded_box(c, layers, left, 0.0, wide, high, radius, PILL, None)?;
        let (_, fill) =
            retained_rounded_box(c, layers, left, 0.0, wide, high, radius, LIT, None)?;
        let (ink, below) = VolumeControls::tall_inks(percent);
        let sign = gfx.glyph_brush(&[(symbol, 1.0)], geometry.scale * 0.9, below)?;
        let sign = add_visual(
            c,
            layers,
            &sign.brush.cast()?,
            (left + (wide - sign.width) / 2.0).round(),
            (high - px(8.0) - sign.height).round(),
            sign.width,
            sign.height,
        )?;
        let label =
            gfx.text_brush_sized(&format!("{percent}%"), geometry.scale, 10.5, true, ink)?;
        let value = add_visual(
            c,
            layers,
            &label.brush.cast()?,
            (left + (wide - label.width) / 2.0).round(),
            px(7.0),
            label.width,
            label.height,
        )?;
        let mut controls = VolumeControls {
            fill,
            value: Some(value),
            geometry,
            length: high,
            thick: wide,
            radius,
            horizontal: false,
            tall: Some((left, sign, symbol)),
            position_percent: None,
            label_percent: percent,
        };
        controls.move_to(percent)?;
        self.island_hits.push(geometry.hit(
            left,
            0.0,
            wide,
            high,
            IslandAction::Volume(VolumeTrack {
                start: geometry.top + high,
                end: geometry.top,
                across: geometry.left + left + wide / 2.0,
                horizontal: false,
                light,
            }),
        ));
        Ok(controls)
    }

    /// Icon on a disc, lit while on, with the name and state under it.
    fn draw_tile(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        (x, y, wide, high): (f32, f32, f32, f32),
        tile: &Tile,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        add_rounded_box(c, layers, x, y, wide, high, px(12.0), PILL, None)?;
        let side = px(22.0);
        let (left, top) = (x + px(7.0), y + px(6.0));
        let (disc, ink) = if tile.on { (LIT, Ink::Dark) } else { (TILE, Ink::Light) };
        add_rounded_box(c, layers, left, top, side, side, side / 2.0, disc, None)?;
        let sign = gfx.glyph_brush(&[(tile.symbol, 1.0)], geometry.scale * 0.72, ink)?;
        add_visual(
            c,
            layers,
            &sign.brush.cast()?,
            (left + (side - sign.width) / 2.0).round(),
            (top + (side - sign.height) / 2.0).round(),
            sign.width,
            sign.height,
        )?;
        let room = (wide - px(12.0)).max(px(1.0));
        let name =
            gfx.text_brush_fitted(tile.name, geometry.scale, 10.5, true, Ink::Light, room)?;
        let state =
            gfx.text_brush_fitted(&tile.state, geometry.scale, 9.5, false, Ink::Light, room)?;
        let last = y + high - px(5.0) - state.height;
        for (label, down, opacity) in [(&name, last - name.height, 1.0), (&state, last, 0.55)] {
            add_visual(
                c,
                layers,
                &label.brush.cast()?,
                left,
                down.round(),
                label.width,
                label.height,
            )?
            .SetOpacity(opacity)?;
        }
        self.island_hits
            .push(geometry.hit(x, y, wide, high, tile.action));
        Ok(())
    }

    /// Three wide buttons over a row of six.
    fn draw_hub_shortcuts(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let (wide, high) = (third(geometry), px(34.0));
        for (index, (symbol, name, target)) in quick().into_iter().enumerate() {
            let x = px(INSET) + index as f32 * (wide + px(GAP));
            let bounds = (x, px(4.0), wide, high);
            self.draw_button(gfx, layers, geometry, bounds, symbol, name, target)?;
        }
        let column = (geometry.width - 2.0 * px(INSET)) / shortcuts().len() as f32;
        for (index, (symbol, name, target)) in shortcuts().into_iter().enumerate() {
            let (side, top) = (px(42.0), px(54.0));
            let start = px(INSET) + index as f32 * column;
            let x = start + (column - side) / 2.0;
            add_rounded_box(c, layers, x, top, side, side, px(13.0), PILL, None)?;
            draw_glyph(gfx, layers, symbol, geometry.scale, (x, top, side, side), 1.0)?;
            let room = (column - px(2.0)).max(px(1.0));
            let label =
                gfx.text_brush_fitted(name, geometry.scale, 10.5, false, Ink::Light, room)?;
            add_visual(
                c,
                layers,
                &label.brush.cast()?,
                start + (column - label.width) / 2.0,
                top + side + px(5.0),
                label.width,
                label.height,
            )?
            .SetOpacity(0.7)?;
            self.island_hits.push(geometry.hit(
                start,
                top,
                column,
                side + px(22.0),
                IslandAction::Launch(target),
            ));
        }
        Ok(())
    }

    /// The microphone on the left, sound and camera pages on the right.
    fn draw_hub_devices(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        geometry: IslandGeometry,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        let (scale, ink) = (geometry.scale, Ink::Light);
        let (column, side) = (px(128.0), px(58.0));
        let x = px(INSET) + (column - side) / 2.0;
        let used = look.status.privacy.microphone;
        let disc = if used { AMBER } else { TILE };
        add_rounded_box(c, layers, x, px(8.0), side, side, side / 2.0, disc, None)?;
        draw_glyph(gfx, layers, glyph::MICROPHONE, scale * 1.3, (x, px(8.0), side, side), 1.0)?;
        let state = if used {
            say("Mikrofon kullanımda", "Microphone in use")
        } else {
            say("Mikrofon boşta", "Microphone idle")
        };
        let hint = say("İzinler için tıkla", "Click for access");
        for (text, size, bold, y, opacity) in
            [(state, 11.5, true, 76.0, 1.0), (hint, 10.5, false, 94.0, 0.55)]
        {
            let label = gfx.text_brush_fitted(text, scale, size, bold, ink, column)?;
            add_visual(
                c,
                layers,
                &label.brush.cast()?,
                px(INSET) + (column - label.width) / 2.0,
                px(y),
                label.width,
                label.height,
            )?
            .SetOpacity(opacity)?;
        }
        self.island_hits.push(geometry.hit(
            px(INSET),
            px(8.0),
            column,
            px(102.0),
            IslandAction::Launch("ms-settings:privacy-microphone"),
        ));
        let left = px(INSET) + column + px(12.0);
        let wide = geometry.width - px(INSET) - left;
        for (index, (symbol, name, target)) in devices().into_iter().enumerate() {
            let y = px(8.0) + index as f32 * px(38.0);
            let bounds = (left, y, wide, px(32.0));
            self.draw_button(gfx, layers, geometry, bounds, symbol, name, target)?;
        }
        Ok(())
    }

    /// A low button: icon and name side by side.
    #[expect(clippy::too_many_arguments, reason = "plain drawing helper")]
    fn draw_button(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        (x, y, wide, high): (f32, f32, f32, f32),
        symbol: char,
        name: &str,
        target: &'static str,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let c = &gfx.compositor;
        add_rounded_box(c, layers, x, y, wide, high, px(12.0), PILL, None)?;
        let icon = px(18.0);
        let bounds = (x + px(10.0), y, icon, high);
        draw_glyph(gfx, layers, symbol, geometry.scale * 0.8, bounds, 1.0)?;
        let left = px(10.0) + icon + px(6.0);
        let room = (wide - left - px(8.0)).max(px(1.0));
        let label = gfx.text_brush_fitted(name, geometry.scale, 11.5, true, Ink::Light, room)?;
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
        Ok(())
    }

    /// This week, the time, AI usage and the load.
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
        let wide = ((geometry.width - 2.0 * px(INSET) - px(GAP)) / 2.0).floor();
        let high = px(62.0);
        let (first, second) = (px(INSET), px(INSET) + wide + px(GAP));
        let below = high + px(GAP);
        for (x, y) in [(first, 0.0), (second, 0.0), (first, below), (second, below)] {
            add_rounded_box(c, layers, x, y, wide, high, px(14.0), CARD, None)?;
        }
        let pad = px(12.0);
        let write = |text: &str, x: f32, y: f32, size: f32, bold: bool, opacity: f32| {
            add_panel_text(gfx, layers, text, x, y, scale, size, bold, ink, opacity)
        };

        // SAFETY: Returns the local time by value.
        let now = unsafe { GetLocalTime() };
        let month = system::clock_lines(w!("MMMM yyyy")).date;
        write(&month, first + pad, px(5.0), 11.5, true, 1.0)?;
        let names = if say("tr", "en") == "tr" {
            ["P", "S", "Ç", "P", "C", "C", "P"]
        } else {
            ["M", "T", "W", "T", "F", "S", "S"]
        };
        let column = (wide - 2.0 * px(8.0)) / 7.0;
        let days = week_of(now.wYear, now.wMonth, now.wDay, now.wDayOfWeek);
        for (index, (name, day)) in names.into_iter().zip(days).enumerate() {
            let x = first + px(8.0) + index as f32 * column;
            let today = day == now.wDay;
            if today {
                add_rounded_box(
                    c,
                    layers,
                    x,
                    px(23.0),
                    column,
                    px(35.0),
                    px(7.0),
                    TILE,
                    None,
                )?;
            }
            let day = day.to_string();
            for (text, y, bold, opacity) in
                [(name, 25.0, false, 0.5), (day.as_str(), 40.0, true, 0.85)]
            {
                let label = gfx.text_brush_sized(text, scale, 10.5, bold, ink)?;
                add_visual(
                    c,
                    layers,
                    &label.brush.cast()?,
                    x + (column - label.width) / 2.0,
                    px(y),
                    label.width,
                    label.height,
                )?
                .SetOpacity(if today { 1.0 } else { opacity })?;
            }
        }

        let lines = system::clock_lines(w!("d MMMM dddd"));
        write(&lines.time, second + pad, px(6.0), 22.0, true, 1.0)?;
        write(&lines.date, second + pad, px(38.0), 11.0, false, 0.6)?;

        let providers = island_providers(look);
        if let Some((provider, usage, _)) = providers.first() {
            let name = format!("{} {}", provider.name(), say("kullanımı", "usage"));
            write(&usage.compact_text(), first + pad, below + px(6.0), 22.0, true, 1.0)?;
            write(&name, first + pad, below + px(38.0), 11.0, false, 0.6)?;
        } else {
            let text = say("Yapay zekâ verisi yok", "No AI usage");
            write(text, first + pad, below + px(23.0), 11.0, false, 0.6)?;
        }

        let (cpu, memory) = look.hub_load.unwrap_or_default();
        for (row, name, value, colour) in [
            (0.0, "CPU", cpu, rgba(170, 170, 178, 255)),
            (1.0, "RAM", memory, rgba(240, 146, 58, 255)),
        ] {
            let y = below + px(12.0) + row * px(21.0);
            write(name, second + pad, y, 10.5, false, 0.7)?;
            let right = second + wide - pad;
            let text = value.map_or_else(|| "—".to_owned(), |value| format!("{value}%"));
            add_panel_text_right(gfx, layers, &text, right, y, scale, 10.5, true, ink, 1.0)?;
            let (start, end) = (second + pad + px(34.0), right - px(36.0));
            let line = px(3.0);
            let bar = y + px(6.0);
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
            return draw_empty(
                gfx,
                layers,
                geometry,
                say("Yeni bildirim yok", "No new notifications"),
            );
        }
        for (index, toast) in look.toasts.iter().take(ROWS).enumerate() {
            let y = px(HEAD) + index as f32 * px(ROW + 3.0);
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
        self.draw_head(
            gfx,
            layers,
            geometry,
            say("Bildirimler", "Notifications"),
            say("Temizle", "Clear"),
            IslandAction::ToastsClear,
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
        let (wide, high) = (third(geometry), px(51.0));
        for (index, text) in look.clips.iter().enumerate() {
            let x = px(INSET) + (index % 3) as f32 * (wide + px(GAP));
            let y = px(HEAD) + (index / 3) as f32 * (high + px(4.0));
            add_rounded_box(
                &gfx.compositor,
                layers,
                x,
                y,
                wide,
                high,
                px(11.0),
                PILL,
                None,
            )?;
            let room = wide - px(18.0);
            for (line, text) in wrap(text, 17, 3).iter().enumerate() {
                let label =
                    gfx.text_brush_fitted(text, geometry.scale, 10.5, false, Ink::Light, room)?;
                add_visual(
                    &gfx.compositor,
                    layers,
                    &label.brush.cast()?,
                    x + px(9.0),
                    y + px(4.0) + line as f32 * px(14.0),
                    label.width,
                    label.height,
                )?
                .SetOpacity(0.9)?;
            }
            self.island_hits
                .push(geometry.hit(x, y, wide, high, IslandAction::Clip(index)));
        }
        self.draw_head(
            gfx,
            layers,
            geometry,
            say("Pano", "Clipboard"),
            say("Temizle", "Clear"),
            IslandAction::ClipsClear,
        )
    }

    /// Title of a list with its button on the right.
    fn draw_head(
        &mut self,
        gfx: &Gfx,
        layers: &VisualCollection,
        geometry: IslandGeometry,
        title: &str,
        button: &str,
        action: IslandAction,
    ) -> Result<()> {
        let px = |v| geometry.px(v);
        let (scale, ink) = (geometry.scale, Ink::Light);
        let left = px(INSET + 4.0);
        add_panel_text(gfx, layers, title, left, px(2.0), scale, 11.5, true, ink, 1.0)?;
        let right = geometry.width - left;
        let label =
            add_panel_text_right(gfx, layers, button, right, px(2.0), scale, 11.0, false, ink, 0.7)?;
        let wide = label.width + px(12.0);
        self.island_hits
            .push(geometry.hit(right - wide + px(6.0), 0.0, wide, px(HEAD - 2.0), action));
        Ok(())
    }
}

/// Width of one of three columns.
fn third(geometry: IslandGeometry) -> f32 {
    ((geometry.width - 2.0 * geometry.px(INSET) - 2.0 * geometry.px(GAP)) / 3.0).floor()
}

/// An icon in the middle of `bounds`.
fn draw_glyph(
    gfx: &Gfx,
    layers: &VisualCollection,
    symbol: char,
    scale: f32,
    (x, y, wide, high): (f32, f32, f32, f32),
    opacity: f32,
) -> Result<()> {
    let label = gfx.glyph_brush(&[(symbol, 1.0)], scale, Ink::Light)?;
    add_visual(
        &gfx.compositor,
        layers,
        &label.brush.cast()?,
        x + (wide - label.width) / 2.0,
        y + (high - label.height) / 2.0,
        label.width,
        label.height,
    )?
    .SetOpacity(opacity)?;
    Ok(())
}

fn round_corners(gfx: &Gfx, image: &SpriteVisual, side: f32, radius: f32) -> Result<()> {
    let c = &gfx.compositor;
    let corners = c.CreateRoundedRectangleGeometry()?;
    corners.SetSize(Vector2::new(side, side))?;
    corners.SetCornerRadius(Vector2::new(radius, radius))?;
    image.SetClip(&c.CreateGeometricClipWithGeometry(&corners)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_go_round_the_steps_of_the_booster() {
        let mut now = None;
        let steps: Vec<_> = (0..4)
            .map(|_| {
                now = next_boost(now);
                now
            })
            .collect();
        assert_eq!(steps, [Some(150), Some(200), Some(300), None]);
    }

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
    fn the_small_notch_grows_only_with_what_it_holds() {
        let (empty, low) = small_size(false, 0);
        assert!(low.is_some());
        let (song, high) = small_size(true, 0);
        assert!(high.is_none() && song >= empty);
        assert!(small_size(true, 1).0 > song);
        let room = Span {
            left: 0.0,
            right: 1920.0,
        };
        let span = closed_span(room, 1920.0, 1.0, empty).unwrap_or_default();
        assert_eq!(span.width(), empty);
    }

    #[test]
    fn every_hub_page_fits_under_the_tabs() {
        let page = HUB_BODY - TABS;
        assert!(12.0 + 2.0 * 44.0 + GAP <= page);
        assert!(HEAD + ROWS as f32 * (ROW + 3.0) <= page);
        let clips = crate::clips::KEPT.div_ceil(3) as f32;
        assert!(HEAD + clips * (51.0 + 4.0) <= page);
        assert!(TIMES + 20.0 <= page);
        assert!(camdok_config::default_notch_sites().len() <= 5);
    }

    #[test]
    fn a_week_runs_over_the_ends_of_a_month() {
        assert_eq!(week_of(2026, 12, 22, 2), [21, 22, 23, 24, 25, 26, 27]);
        assert_eq!(week_of(2027, 1, 1, 5), [28, 29, 30, 31, 1, 2, 3]);
        assert_eq!(week_of(2028, 2, 29, 2), [28, 29, 1, 2, 3, 4, 5]);
        // A Sunday closes its week.
        assert_eq!(week_of(2026, 3, 1, 0), [23, 24, 25, 26, 27, 28, 1]);
    }

    #[test]
    fn copied_texts_fill_a_few_short_lines() {
        assert_eq!(wrap("  a\n\tb  c ", 17, 3), ["a b c"]);
        assert_eq!(wrap("one two three", 7, 3), ["one two", "three"]);
        assert_eq!(wrap("aaa bbb ccc", 3, 2).len(), 2);
        assert!(age(59).starts_with("59"));
        assert!(age(125).starts_with('2'));
        assert!(age(3000).starts_with('2'));
    }
}
