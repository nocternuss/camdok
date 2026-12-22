//! The movement of an app opening and closing: a dark card with the app's
//! icon grows from the dock into the window's place and fades to show it; on
//! closing, a paler one shrinks back into the dock.
//!
//! Windows cannot move another app's window like this, and copying its picture
//! would take time and memory at the worst moment. The card is a few shapes on
//! a transparent overlay. The compositor runs the movement by itself, and the
//! overlay goes away with the card.

use std::time::{Duration, Instant};

use anyhow::Result;
use camdok_shell::icons::IconImage;
use windows::{
    Foundation::TimeSpan,
    UI::{
        Color,
        Composition::{
            CompositionEasingFunction, CompositionRoundedRectangleGeometry, ContainerVisual,
            Desktop::DesktopWindowTarget, SpriteVisual,
        },
    },
    Win32::{
        Foundation::{HWND, RECT},
        UI::WindowsAndMessaging::DestroyWindow,
    },
    core::{HSTRING, Interface, h},
};
use windows_numerics::{Vector2, Vector3};

use crate::{
    flight::{create_overlay, show_overlay},
    gfx::Gfx,
};

const GROW: Duration = Duration::from_millis(300);
const REVEAL: Duration = Duration::from_millis(170);
const SHRINK: Duration = Duration::from_millis(230);
/// Composition starts a frame or two after it is told to.
const SPARE: Duration = Duration::from_millis(80);

const FILL: Color = Color {
    A: 255,
    R: 16,
    G: 16,
    B: 18,
};
const EDGE: Color = Color {
    A: 40,
    R: 255,
    G: 255,
    B: 255,
};
/// Side of the icon in the middle of the full card, in DIPs.
const ICON: f32 = 88.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    Open,
    Close,
}

/// Where a card goes, in screen pixels.
pub struct Trip {
    pub way: Way,
    pub screen: RECT,
    /// The dock window it passes behind.
    pub behind: Option<HWND>,
    pub slot: RECT,
    pub window: RECT,
    pub scale: f32,
    /// Maximized windows have square corners.
    pub maximized: bool,
}

pub struct Card {
    pub hwnd: isize,
    pub way: Way,
    overlay: HWND,
    _target: DesktopWindowTarget,
    ends: Instant,
}

/// A rectangle as its middle and size, inside the overlay.
#[derive(Clone, Copy)]
struct Place {
    center: Vector2,
    size: Vector2,
}

impl Place {
    fn new(rect: RECT, screen: RECT) -> Self {
        let size = Vector2::new(
            (rect.right - rect.left).max(1) as f32,
            (rect.bottom - rect.top).max(1) as f32,
        );
        Self {
            center: Vector2::new(
                (rect.left - screen.left) as f32 + size.X / 2.0,
                (rect.top - screen.top) as f32 + size.Y / 2.0,
            ),
            size,
        }
    }

    fn corner(self) -> Vector2 {
        Vector2::new(
            self.center.X - self.size.X / 2.0,
            self.center.Y - self.size.Y / 2.0,
        )
    }
}

/// Side of the icon on a card over `window`: smaller on small windows.
fn icon_side(window: Vector2, scale: f32) -> f32 {
    (ICON * scale)
        .min(window.X.min(window.Y) * 0.4)
        .max(16.0)
        .round()
}

fn span(time: Duration) -> TimeSpan {
    TimeSpan {
        Duration: (time.as_nanos() / 100) as i64,
    }
}

impl Card {
    pub fn start(gfx: &Gfx, hwnd: isize, icon: Option<&IconImage>, trip: &Trip) -> Option<Self> {
        let (overlay, target, root) = create_overlay(gfx, trip.screen)?;
        let time = match trip.way {
            Way::Open => GROW + REVEAL,
            Way::Close => SHRINK,
        };
        // From here `Drop` closes the overlay, whatever happens.
        let card = Self {
            hwnd,
            way: trip.way,
            overlay,
            _target: target,
            ends: Instant::now() + time + SPARE,
        };
        draw(gfx, &root, icon, trip).ok()?;
        show_overlay(overlay, trip.behind).ok()?;
        Some(card)
    }

    pub fn done(&self, now: Instant) -> bool {
        now >= self.ends
    }

    pub fn time_left(&self, now: Instant) -> Duration {
        self.ends.saturating_duration_since(now)
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        // SAFETY: Our own overlay, destroyed once.
        unsafe {
            let _ = DestroyWindow(self.overlay);
        }
    }
}

fn draw(gfx: &Gfx, root: &ContainerVisual, icon: Option<&IconImage>, trip: &Trip) -> Result<()> {
    let c = &gfx.compositor;
    let slot = Place::new(trip.slot, trip.screen);
    let window = Place::new(trip.window, trip.screen);
    let open = trip.way == Way::Open;
    let (from, to) = if open { (slot, window) } else { (window, slot) };
    let slot_radius = slot.size.X.min(slot.size.Y) * 0.24;
    let window_radius = if trip.maximized { 0.0 } else { 8.0 * trip.scale };
    let (from_radius, to_radius) = if open {
        (slot_radius, window_radius)
    } else {
        (window_radius, slot_radius)
    };
    let time = if open { GROW } else { SHRINK };
    let ease: CompositionEasingFunction = if open {
        // Quick off the dock, soft into place.
        c.CreateCubicBezierEasingFunction(Vector2::new(0.2, 0.8), Vector2::new(0.2, 1.0))?
            .cast()?
    } else {
        c.CreateCubicBezierEasingFunction(Vector2::new(0.4, 0.0), Vector2::new(0.6, 1.0))?
            .cast()?
    };

    let shape = c.CreateRoundedRectangleGeometry()?;
    shape.SetSize(from.size)?;
    shape.SetOffset(from.corner())?;
    shape.SetCornerRadius(Vector2::new(from_radius, from_radius))?;
    let body = c.CreateSpriteShapeWithGeometry(&shape)?;
    body.SetFillBrush(&c.CreateColorBrushWithColor(FILL)?)?;
    body.SetStrokeBrush(&c.CreateColorBrushWithColor(EDGE)?)?;
    body.SetStrokeThickness(1.0)?;
    let plate = c.CreateShapeVisual()?;
    plate.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
    plate.Shapes()?.Append(&body)?;
    let card = c.CreateContainerVisual()?;
    card.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
    let layers = card.Children()?;
    layers.InsertAtTop(&plate)?;

    let moves = |name: &HSTRING, to: Vector2, shape: &CompositionRoundedRectangleGeometry| {
        let animation = c.CreateVector2KeyFrameAnimation()?;
        animation.SetDuration(span(time))?;
        animation.InsertKeyFrameWithEasingFunction(1.0, to, &ease)?;
        shape.StartAnimation(name, &animation)
    };
    moves(h!("Size"), to.size, &shape)?;
    moves(h!("Offset"), to.corner(), &shape)?;
    moves(
        h!("CornerRadius"),
        Vector2::new(to_radius, to_radius),
        &shape,
    )?;

    if let Some(icon) = icon {
        let side = icon_side(window.size, trip.scale);
        let small = slot.size.X.min(slot.size.Y) / side;
        let (start, end) = if open { (small, 1.0) } else { (1.0, small) };
        let sign: SpriteVisual = c.CreateSpriteVisual()?;
        sign.SetSize(Vector2::new(side, side))?;
        sign.SetAnchorPoint(Vector2::new(0.5, 0.5))?;
        sign.SetBrush(&gfx.icon_brush(icon, side as u32)?)?;
        sign.SetOffset(Vector3::new(from.center.X, from.center.Y, 0.0))?;
        sign.SetScale(Vector3::new(start, start, 1.0))?;
        layers.InsertAtTop(&sign)?;
        for (name, end) in [
            (h!("Offset"), Vector3::new(to.center.X, to.center.Y, 0.0)),
            (h!("Scale"), Vector3::new(end, end, 1.0)),
        ] {
            let animation = c.CreateVector3KeyFrameAnimation()?;
            animation.SetDuration(span(time))?;
            animation.InsertKeyFrameWithEasingFunction(1.0, end, &ease)?;
            sign.StartAnimation(name, &animation)?;
        }
    }

    // Over the window the card is solid and then lets it through; the window
    // that closed is already gone, so its card starts half seen.
    let whole = if open { GROW + REVEAL } else { SHRINK };
    let fade = c.CreateScalarKeyFrameAnimation()?;
    fade.SetDuration(span(whole))?;
    if open {
        let hold = GROW.as_secs_f32() / whole.as_secs_f32();
        fade.InsertKeyFrame(0.0, 0.0)?;
        fade.InsertKeyFrame(0.08, 1.0)?;
        fade.InsertKeyFrame(hold, 1.0)?;
        fade.InsertKeyFrame(1.0, 0.0)?;
    } else {
        fade.InsertKeyFrame(0.0, 0.75)?;
        fade.InsertKeyFrame(0.6, 0.6)?;
        fade.InsertKeyFrame(1.0, 0.0)?;
    }
    card.SetOpacity(if open { 0.0 } else { 0.75 })?;
    card.StartAnimation(h!("Opacity"), &fade)?;
    root.Children()?.InsertAtTop(&card)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_measured_from_its_own_screen() {
        let screen = RECT {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1080,
        };
        let place = Place::new(
            RECT {
                left: 2020,
                top: 100,
                right: 2420,
                bottom: 400,
            },
            screen,
        );
        assert_eq!((place.center.X, place.center.Y), (300.0, 250.0));
        assert_eq!((place.corner().X, place.corner().Y), (100.0, 100.0));
    }

    #[test]
    fn the_icon_fits_small_windows() {
        assert_eq!(icon_side(Vector2::new(1200.0, 800.0), 1.0), 88.0);
        assert_eq!(icon_side(Vector2::new(300.0, 100.0), 1.0), 40.0);
        assert_eq!(icon_side(Vector2::new(10.0, 10.0), 1.0), 16.0);
    }
}
