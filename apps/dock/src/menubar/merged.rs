//! The notch grown into its popup: one shape from the screen edge down,
//! styled with the menu bar's chosen theme.

use std::time::Duration;

use anyhow::Result;
use camdok_shell::icons::IconImage;
use windows::{
    Foundation::TimeSpan,
    UI::{
        Color,
        Composition::{
            CompositionEasingFunction, CompositionRoundedRectangleGeometry, ContainerVisual,
            VisualCollection,
        },
    },
    core::{Interface, h},
};
use windows_numerics::{Vector2, Vector3};

use crate::{gfx::Gfx, scene::Theme};

use super::{
    Look, Span,
    island::{IslandGeometry, island_shadow},
    paint::{add_visual, rgba},
};

/// How long the notch takes to grow into its popup, its last give included.
pub(super) const OPENING: Duration = Duration::from_millis(620);
/// The growth is a spring's, worked out here in steps rather than left to
/// Windows, so that a redraw half way can carry on from the same place.
const STEPS: u8 = 30;

/// How far a spring let go at 0 has come towards 1 after `passed` of the
/// opening: slow to leave, quick on the way, a touch too far and back.
fn sprung(passed: f32) -> f32 {
    const DAMPING: f32 = 0.74;
    const SPEED: f32 = 8.8;
    let ringing = SPEED * (1.0 - DAMPING * DAMPING).sqrt();
    let (sin, cos) = (ringing * passed).sin_cos();
    1.0 - (-DAMPING * SPEED * passed).exp() * (cos + DAMPING * SPEED / ringing * sin)
}

/// The curved shoulder at each side of the notch, which content stays out of.
const SHOULDER: f32 = 12.0;
/// The cover's colour without artwork.
const NAVY: [f32; 3] = [13.0, 27.0, 52.0];

/// As wide as the island or what the popup needs, whichever is more, centred
/// on the island and kept on the screen.
pub(super) fn merged_span(island: Span, content: f32, width: f32, scale: f32) -> Span {
    let wide = (content.max(island.width()) + 2.0 * (SHOULDER * scale).round()).min(width);
    let left = ((island.left + island.right - wide) / 2.0)
        .clamp(0.0, width - wide)
        .round();
    Span {
        left,
        right: left + wide.round(),
    }
}

/// The part of the grown notch between its shoulders.
pub(super) fn content_span(merged: Span, scale: f32) -> Span {
    let shoulder = (SHOULDER * scale).round();
    Span {
        left: merged.left + shoulder,
        right: merged.right - shoulder,
    }
}

/// The artwork's predominant colour: its pixels averaged, the vivid ones
/// counting far more than the greys.
fn predominant(image: &IconImage) -> Option<[f32; 3]> {
    let mut sum = [0.0_f32; 3];
    let mut total = 0.0;
    for pixel in image.bgra.as_chunks::<4>().0 {
        if pixel[3] < 200 {
            continue;
        }
        let [blue, green, red] = [pixel[0], pixel[1], pixel[2]].map(f32::from);
        let spread = (red.max(green).max(blue) - red.min(green).min(blue)) / 255.0;
        let weight = 0.02 + spread * spread * spread;
        for (channel, value) in sum.iter_mut().zip([red, green, blue]) {
            *channel += value * weight;
        }
        total += weight;
    }
    (total > 0.0).then(|| sum.map(|channel| channel / total))
}

/// The popup's colour: the artwork's (or generated gradient cover's) colour,
/// dark enough for light text, or pale enough for dark text in the light theme.
pub(super) fn tint_of(
    artwork: Option<&IconImage>,
    fallback: Option<[f32; 3]>,
    light: bool,
) -> [u8; 3] {
    let colour = artwork.and_then(predominant).or(fallback);
    let mixed = match (colour, light) {
        (None, false) => NAVY,
        (None, true) => [244.0, 247.0, 252.0],
        (Some(colour), true) => colour.map(|channel| 255.0 - (255.0 - channel) * 0.18),
        (Some(colour), false) => {
            let brightest = colour.into_iter().fold(1.0_f32, f32::max);
            let scale = (78.0 / brightest).min(1.0);
            colour.map(|channel| channel * scale)
        }
    };
    mixed.map(|channel| channel.clamp(0.0, 255.0) as u8)
}

fn opaque([red, green, blue]: [u8; 3]) -> Color {
    rgba(red, green, blue, 250)
}

/// Covers a floating popup in `tint`, as solid as the grown notch: the same
/// colour for the popup of an island that does not grow into it.
pub(super) fn tint_panel(
    gfx: &Gfx,
    look: &Look,
    light: bool,
    content: &VisualCollection,
    size: Vector2,
    radius: f32,
    tint: [u8; 3],
) -> Result<()> {
    let c = &gfx.compositor;
    let line = look.scale.round().max(1.0);
    let edge = tint.map(|channel| {
        if light {
            channel.saturating_sub(28)
        } else {
            channel.saturating_add(28)
        }
    });
    let inner = Vector2::new(size.X - line, size.Y - line);
    let outline = c.CreateRoundedRectangleGeometry()?;
    outline.SetOffset(Vector2::new(line * 0.5, line * 0.5))?;
    outline.SetSize(inner)?;
    outline.SetCornerRadius(Vector2::new(radius, radius))?;
    let shape = c.CreateSpriteShapeWithGeometry(&outline)?;
    shape.SetFillBrush(&c.CreateColorBrushWithColor(opaque(tint))?)?;
    shape.SetStrokeBrush(&c.CreateColorBrushWithColor(opaque(edge))?)?;
    shape.SetStrokeThickness(line)?;
    let visual = c.CreateShapeVisual()?;
    visual.SetSize(size)?;
    visual.Shapes()?.Append(&shape)?;
    content.InsertAtTop(&visual)?;
    Ok(())
}

/// Draws the grown notch using Camdok's active popup `theme` and returns the
/// layer under the row of figures, `bar_height` down and between the
/// shoulders, for the popup's content. With a `tint` it is one solid shape in
/// that colour, curved shoulders and all, instead of the theme's material.
#[expect(clippy::too_many_arguments, reason = "the shape and its two looks")]
pub(super) fn merged_surface(
    gfx: &Gfx,
    look: &Look,
    theme: Theme,
    layers: &VisualCollection,
    span: Span,
    bar_height: f32,
    height: f32,
    tint: Option<[u8; 3]>,
    glow: Option<[u8; 3]>,
) -> Result<(VisualCollection, ContainerVisual, MergedClip)> {
    let c = &gfx.compositor;
    let geometry = IslandGeometry::new(span, 0.0, look);
    let (width, total) = (geometry.width, bar_height + height);
    let group = c.CreateContainerVisual()?;
    group.SetSize(Vector2::new(width, total))?;
    group.SetOffset(Vector3::new(span.left.round(), 0.0, 0.0))?;
    let content = group.Children()?;
    let scale = geometry.scale;
    let line = scale.round().max(1.0);
    let outline = match glow {
        Some(glow) => gfx.panel_shape(width, total, scale, glow)?,
        None => gfx.island_mask(width, total, scale)?,
    };
    content.InsertAtTop(&island_shadow(
        c,
        &outline.cast()?,
        Vector2::new(width, total),
        geometry,
    )?)?;

    if glow.is_some() {
        // Part of the bar, so without any edge.
        add_visual(c, &content, &outline.cast()?, 0.0, 0.0, width, total)?;
    } else if let Some(tint) = tint {
        // A hairline edge: a paler silhouette with the fill just inside it.
        let edge = tint.map(|channel| {
            if theme.light {
                channel.saturating_sub(28)
            } else {
                channel.saturating_add(28)
            }
        });
        for (colour, inset) in [(edge, 0.0), (tint, line)] {
            let size = Vector2::new(width - 2.0 * inset, total - inset);
            let masked = c.CreateMaskBrush()?;
            masked.SetSource(&c.CreateColorBrushWithColor(opaque(colour))?)?;
            masked.SetMask(&gfx.island_mask(size.X, size.Y, scale)?)?;
            add_visual(c, &content, &masked.cast()?, inset, 0.0, size.X, size.Y)?;
        }
    } else {
        let inset = (SHOULDER * scale).min(width / 5.0).min(total / 2.0);
        let glass_width = (width - inset * 2.0).max(1.0);
        let corner = (22.0 * scale)
            .min(width / 2.0 - inset)
            .min(total - inset)
            .max(1.0);

        if theme.has_backdrop() {
            // The backdrop cannot be used as a mask-brush source. Clip it cleanly
            // inside the notch walls and bottom corners, matching `island_mask`.
            let glass = c.CreateContainerVisual()?;
            glass.SetSize(Vector2::new(glass_width, total))?;
            glass.SetOffset(Vector3::new(inset, 0.0, 0.0))?;
            let clip_rect = c.CreateRoundedRectangleGeometry()?;
            clip_rect.SetSize(Vector2::new(glass_width, total + corner))?;
            clip_rect.SetOffset(Vector2::new(0.0, -corner))?;
            clip_rect.SetCornerRadius(Vector2::new(corner, corner))?;
            glass.SetClip(&c.CreateGeometricClipWithGeometry(&clip_rect)?)?;
            add_visual(
                c,
                &glass.Children()?,
                &c.CreateHostBackdropBrush()?.cast()?,
                0.0,
                0.0,
                glass_width,
                total,
            )?;
            content.InsertAtTop(&glass)?;
        }

        let fill = c.CreateMaskBrush()?;
        fill.SetSource(&c.CreateColorBrushWithColor(theme.popup_fill())?)?;
        fill.SetMask(&outline)?;
        add_visual(c, &content, &fill.cast()?, 0.0, 0.0, width, total)?;

        if let Some(coating) = theme.lens_coating(gfx)? {
            let masked = c.CreateMaskBrush()?;
            masked.SetSource(&coating)?;
            masked.SetMask(&outline)?;
            add_visual(c, &content, &masked.cast()?, 0.0, 0.0, width, total)?;
        }

        // Only a line along the edge, so translucent themes never get
        // double-tinted by a second filled silhouette.
        let rim = c.CreateMaskBrush()?;
        rim.SetSource(&c.CreateColorBrushWithColor(theme.popup_border())?)?;
        rim.SetMask(&gfx.island_outline(width, total, scale, line)?)?;
        add_visual(c, &content, &rim.cast()?, 0.0, 0.0, width, total)?;
    }

    let inner = content_span(span, scale);
    let body = c.CreateContainerVisual()?;
    body.SetSize(Vector2::new(inner.width(), height))?;
    body.SetOffset(Vector3::new(inner.left - span.left, bar_height, 0.0))?;
    content.InsertAtTop(&body)?;
    layers.InsertAtTop(&group)?;
    // The popup opens by uncovering this shape from the island's own size.
    let shape = c.CreateRoundedRectangleGeometry()?;
    group.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
    let px = |v| geometry.px(v);
    let margin = px(24.0);
    let clip = MergedClip {
        shape,
        group: group.clone(),
        body: body.clone(),
        left: span.left.round(),
        radius: px(22.0) + margin,
        open: Reveal {
            left: span.left.round() - margin,
            width: width + 2.0 * margin,
            height: total + margin,
        },
    };
    clip.set(clip.open)?;
    Ok((body.Children()?, group, clip))
}

/// The part of the grown notch in view, from the screen edge down.
#[derive(Clone, Copy)]
pub(super) struct Reveal {
    pub(super) left: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

impl Reveal {
    /// `share` of the way from this one to `other`.
    pub(super) fn towards(self, other: Reveal, share: f32) -> Reveal {
        let mix = |from: f32, to: f32| from + (to - from) * share;
        Reveal {
            left: mix(self.left, other.left),
            width: mix(self.width, other.width),
            height: mix(self.height, other.height),
        }
    }
}

pub(super) struct MergedClip {
    shape: CompositionRoundedRectangleGeometry,
    /// The whole shape, and what is on it.
    group: ContainerVisual,
    body: ContainerVisual,
    /// The shape's own left edge, which reveals are measured from.
    left: f32,
    radius: f32,
    pub(super) open: Reveal,
}

impl MergedClip {
    /// The rounded top corners stay above the screen edge.
    fn rect(&self, reveal: Reveal) -> (Vector2, Vector2) {
        (
            Vector2::new(reveal.left - self.left, -self.radius),
            Vector2::new(reveal.width, reveal.height + self.radius),
        )
    }

    fn set(&self, reveal: Reveal) -> Result<()> {
        let (offset, size) = self.rect(reveal);
        self.shape
            .SetCornerRadius(Vector2::new(self.radius, self.radius))?;
        self.shape.SetOffset(offset)?;
        self.shape.SetSize(size)?;
        Ok(())
    }

    /// Moves the edges to `to`, from `from` or from wherever they are now.
    pub(super) fn animate(
        &self,
        gfx: &Gfx,
        from: Option<Reveal>,
        to: Reveal,
        duration: TimeSpan,
        easing: &CompositionEasingFunction,
    ) -> Result<()> {
        let c = &gfx.compositor;
        let (offset, size) = self.rect(to);
        let from = from.map(|reveal| self.rect(reveal));
        for (property, start, end) in [
            (h!("Offset"), from.map(|rect| rect.0), offset),
            (h!("Size"), from.map(|rect| rect.1), size),
        ] {
            let animation = c.CreateVector2KeyFrameAnimation()?;
            animation.SetDuration(duration)?;
            match start {
                Some(start) => animation.InsertKeyFrame(0.0, start)?,
                None => animation.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?,
            }
            animation.InsertKeyFrameWithEasingFunction(1.0, end, easing)?;
            self.shape.StartAnimation(property, &animation)?;
        }
        Ok(())
    }

    /// What is left of the opening once `passed` of it is over.
    fn rest(passed: f32) -> TimeSpan {
        TimeSpan {
            Duration: (OPENING.as_secs_f32() * (1.0 - passed) * 10_000_000.0).max(10_000.0) as i64,
        }
    }

    /// Grows the shape out of `from`. Past its full size there is no more of
    /// it to uncover, so there it stretches instead.
    pub(super) fn grow(&self, gfx: &Gfx, from: Reveal, passed: f32) -> Result<()> {
        let c = &gfx.compositor;
        let width = self.group.Size()?.X;
        self.group
            .SetCenterPoint(Vector3::new(width / 2.0, 0.0, 0.0))?;
        let steady = c.CreateLinearEasingFunction()?;
        let offset = c.CreateVector2KeyFrameAnimation()?;
        let size = c.CreateVector2KeyFrameAnimation()?;
        let stretch = c.CreateVector3KeyFrameAnimation()?;
        for step in 0..=STEPS {
            let at = f32::from(step) / f32::from(STEPS);
            let share = sprung(passed + (1.0 - passed) * at);
            let (corner, extent) = self.rect(from.towards(self.open, share.min(1.0)));
            offset.InsertKeyFrameWithEasingFunction(at, corner, &steady)?;
            size.InsertKeyFrameWithEasingFunction(at, extent, &steady)?;
            let past = from.towards(self.open, share.max(1.0));
            let grown = Vector3::new(
                past.width / self.open.width,
                past.height / self.open.height,
                1.0,
            );
            stretch.InsertKeyFrameWithEasingFunction(at, grown, &steady)?;
        }
        let rest = Self::rest(passed);
        offset.SetDuration(rest)?;
        size.SetDuration(rest)?;
        stretch.SetDuration(rest)?;
        self.shape.StartAnimation(h!("Offset"), &offset)?;
        self.shape.StartAnimation(h!("Size"), &size)?;
        self.group.StartAnimation(h!("Scale"), &stretch)?;
        Ok(())
    }

    /// The content comes forward as the shape makes room for it.
    pub(super) fn bring_in(&self, gfx: &Gfx, passed: f32) -> Result<()> {
        let c = &gfx.compositor;
        let size = self.body.Size()?;
        self.body
            .SetCenterPoint(Vector3::new(size.X / 2.0, 0.0, 0.0))?;
        let steady = c.CreateLinearEasingFunction()?;
        let fade = c.CreateScalarKeyFrameAnimation()?;
        let forward = c.CreateVector3KeyFrameAnimation()?;
        for step in 0..=STEPS {
            let at = f32::from(step) / f32::from(STEPS);
            let now = passed + (1.0 - passed) * at;
            let seen = ((now - 0.1) / 0.36).clamp(0.0, 1.0);
            fade.InsertKeyFrameWithEasingFunction(at, seen * seen * (3.0 - 2.0 * seen), &steady)?;
            let near = 0.86 + 0.14 * sprung(now);
            forward.InsertKeyFrameWithEasingFunction(at, Vector3::new(near, near, 1.0), &steady)?;
        }
        let rest = Self::rest(passed);
        fade.SetDuration(rest)?;
        forward.SetDuration(rest)?;
        self.body.StartAnimation(h!("Opacity"), &fade)?;
        self.body.StartAnimation(h!("Scale"), &forward)?;
        Ok(())
    }

    /// The content goes first, or comes back if the notch opens again.
    pub(super) fn fade_body(&self, gfx: &Gfx, shown: bool, duration: TimeSpan) -> Result<()> {
        let fade = gfx.compositor.CreateScalarKeyFrameAnimation()?;
        fade.SetDuration(duration)?;
        fade.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?;
        fade.InsertKeyFrame(1.0, if shown { 1.0 } else { 0.0 })?;
        self.body.StartAnimation(h!("Opacity"), &fade)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_opening_leaves_gently_goes_a_little_too_far_and_comes_to_rest() {
        assert!(sprung(0.0).abs() < 1e-6);
        assert!(sprung(0.03) < 0.05, "no jump at the start");
        let farthest = (0..=100).map(|i| sprung(i as f32 / 100.0)).fold(0.0, f32::max);
        assert!((1.01..1.06).contains(&farthest), "{farthest}");
        assert!((sprung(1.0) - 1.0).abs() < 0.005, "{}", sprung(1.0));
    }

    #[test]
    fn the_grown_notch_covers_the_island_and_stays_on_screen() {
        let island = Span {
            left: 800.0,
            right: 1100.0,
        };
        let span = merged_span(island, 430.0, 1920.0, 1.0);
        assert_eq!((span.left, span.right), (723.0, 1177.0));
        let wide = merged_span(island, 200.0, 1920.0, 1.0);
        assert_eq!((wide.left, wide.right), (788.0, 1112.0));
        let edge = Span {
            left: 0.0,
            right: 100.0,
        };
        assert_eq!(merged_span(edge, 430.0, 1920.0, 1.0).left, 0.0);
    }

    #[test]
    fn the_colour_follows_the_vivid_part_of_the_artwork() {
        // Three grey pixels and one red one, as BGRA.
        let mut bgra = [128, 128, 128, 255].repeat(3);
        bgra.extend([0, 0, 230, 255]);
        let image = IconImage {
            width: 2,
            height: 2,
            bgra,
        };
        let fallback = Some(crate::gfx::media::cover_palette_color(0));
        let [red, green, blue] = tint_of(Some(&image), fallback, false);
        assert!(red > 60 && red > green + 30 && red > blue + 30 && red <= 78);
        assert_eq!(tint_of(None, None, false), [13, 27, 52]);
        assert_eq!(tint_of(None, None, true), [244, 247, 252]);
    }

    #[test]
    fn gradient_fallback_tints_follow_the_generated_cover_palette() {
        // Preset 0 is warm sunset terracotta -> rose -> deep plum.
        let terracotta_dark = tint_of(None, Some(crate::gfx::media::cover_palette_color(0)), false);
        assert!(
            terracotta_dark[0] > terracotta_dark[1]
                && terracotta_dark[0] > terracotta_dark[2]
                && terracotta_dark != [13, 27, 52],
            "expected warm dark tint for terracotta gradient, got {terracotta_dark:?}"
        );
        // Preset 7 is abyssal navy -> emerald teal.
        let teal_dark = tint_of(None, Some(crate::gfx::media::cover_palette_color(7)), false);
        assert!(
            teal_dark[2] > teal_dark[0] && teal_dark != terracotta_dark,
            "expected distinct cool teal dark tint, got {teal_dark:?}"
        );
        // Every preset stays legible in both dark and light popup themes.
        for palette in 0..12 {
            let colour = crate::gfx::media::cover_palette_color(palette);
            let dark = tint_of(None, Some(colour), false);
            let light = tint_of(None, Some(colour), true);
            assert!(
                dark.into_iter().max().unwrap_or(0) <= 78,
                "palette {palette} too bright for dark popup: {dark:?}"
            );
            assert!(
                light.into_iter().min().unwrap_or(0) >= 200,
                "palette {palette} too dark for light popup: {light:?}"
            );
        }
    }
}
