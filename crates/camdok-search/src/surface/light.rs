//! White and grey light that runs around the edges of the screen when the
//! launcher opens, and stays, dimmer, along the edges of its glass. Each edge
//! is a small picture of the glow, stretched, through which a gradient turns
//! once. After that nothing moves, so it costs nothing while open.

use std::f32::consts::TAU;

use windows::Foundation::TimeSpan;
use windows::UI::Color;
use windows::UI::Composition::{
    CompositionGraphicsDevice, CompositionLinearGradientBrush, CompositionStretch,
    ContainerVisual, SpriteVisual,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_BITMAP_PROPERTIES,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::core::{Result, h};
use windows_numerics::{Vector2, Vector3};

use super::{LEAVE_MS, Layer, Surface};
use crate::launchpad::{Area, GLASS_CORNER};

const RUN_MS: i64 = 1700;
const STEPS: u8 = 30;
/// How bright the glass's edges stay.
const RESTING: f32 = 0.5;
/// How far the glass's glow reaches past it.
const REACH: f32 = 44.0;

/// What the settings make of the light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shade {
    pub color: [u8; 3],
    /// Both 1 for the light as it was drawn.
    pub strength: f32,
    pub size: f32,
}

/// The glow about the edge of a rounded square of `side` pixels.
#[derive(Clone, Copy)]
struct Glow {
    side: u32,
    /// How far in from the picture's border the edge is.
    margin: f32,
    radius: f32,
    /// How fast it fades going in and going out, in pixels.
    within: f32,
    beyond: f32,
    /// How bright it is just outside the edge.
    halo: f32,
}

impl Glow {
    fn at(&self, x: f32, y: f32) -> f32 {
        let half = self.side as f32 / 2.0;
        let flat = half - self.margin - self.radius;
        let (across, down) = ((x - half).abs() - flat, (y - half).abs() - flat);
        let distance =
            across.max(0.0).hypot(down.max(0.0)) + across.max(down).min(0.0) - self.radius;
        if distance > 0.0 {
            self.halo * (-distance / self.beyond).exp()
        } else {
            (distance / self.within).exp()
        }
    }

    /// Premultiplied white.
    fn pixels(&self) -> Vec<u8> {
        let mut pixels = Vec::with_capacity((self.side * self.side * 4) as usize);
        for y in 0..self.side {
            for x in 0..self.side {
                let light = self.at(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0);
                pixels.extend([(light * 255.0).round() as u8; 4]);
            }
        }
        pixels
    }
}

struct Edge {
    visual: SpriteVisual,
    gradient: CompositionLinearGradientBrush,
    /// Keeps the picture the brushes draw from.
    _picture: Layer,
}

pub(super) struct Light {
    layer: ContainerVisual,
    screen: Option<Edge>,
    rims: Vec<Edge>,
    /// What the pictures were made for.
    made_for: Option<(f32, Shade)>,
}

impl Light {
    pub(super) fn new(layer: ContainerVisual) -> Self {
        Self {
            layer,
            screen: None,
            rims: Vec::new(),
            made_for: None,
        }
    }

    fn edge(
        &self,
        graphics: &CompositionGraphicsDevice,
        glow: Glow,
        color: [u8; 3],
    ) -> Result<Edge> {
        let compositor = self.layer.Compositor()?;
        let picture = Layer::new(graphics)?;
        let side = glow.side;
        let pixels = glow.pixels();
        picture.draw((side as i32, side as i32), 1.0, |target| {
            let properties = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let whole = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: side as f32,
                bottom: side as f32,
            };
            // SAFETY: `pixels` holds `side` rows of `side` pixels of 4 bytes.
            unsafe {
                target.Clear(None);
                let bitmap = target.CreateBitmap(
                    D2D_SIZE_U {
                        width: side,
                        height: side,
                    },
                    Some(pixels.as_ptr().cast()),
                    side * 4,
                    &properties,
                )?;
                target.DrawBitmap(
                    &bitmap,
                    Some(&whole),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    None,
                );
            }
            Ok(())
        })?;
        let stretched = compositor.CreateNineGridBrush()?;
        let glow = compositor.CreateSurfaceBrushWithSurface(&picture.drawing)?;
        // Otherwise it keeps its proportions, and the edges land inside.
        glow.SetStretch(CompositionStretch::Fill)?;
        stretched.SetSource(&glow)?;
        stretched.SetInsets((side / 2 - 1) as f32)?;
        let gradient = compositor.CreateLinearGradientBrush()?;
        for (at, shade, alpha) in [
            (0.0, 255, 255),
            (0.26, 150, 70),
            (0.5, 90, 24),
            (0.74, 210, 120),
            (1.0, 255, 230),
        ] {
            let [red, green, blue] =
                color.map(|part| (u16::from(part) * u16::from(shade) / 255) as u8);
            let colour = Color {
                A: alpha,
                R: red,
                G: green,
                B: blue,
            };
            let stop = compositor.CreateColorGradientStopWithOffsetAndColor(at, colour)?;
            gradient.ColorStops()?.Append(&stop)?;
        }
        let brush = compositor.CreateMaskBrush()?;
        brush.SetMask(&stretched)?;
        brush.SetSource(&gradient)?;
        let visual = compositor.CreateSpriteVisual()?;
        visual.SetBrush(&brush)?;
        visual.SetOpacity(0.0)?;
        self.layer.Children()?.InsertAtTop(&visual)?;
        let edge = Edge {
            visual,
            gradient,
            _picture: picture,
        };
        edge.aim(0.0)?;
        Ok(edge)
    }

    /// Keeps the light on the glass as it changes size.
    pub(super) fn frame(&self, areas: &[Area], scale: f32) -> Result<()> {
        for (index, rim) in self.rims.iter().enumerate() {
            let area = areas.get(index);
            rim.visual.SetIsVisible(area.is_some())?;
            if let Some(area) = area {
                let reach = (REACH * scale).round();
                rim.visual.SetOffset(Vector3::new(
                    (area.left * scale).round() - reach,
                    (area.top * scale).round() - reach,
                    0.0,
                ))?;
                rim.visual.SetSize(Vector2::new(
                    (area.width * scale).round() + 2.0 * reach,
                    (area.height * scale).round() + 2.0 * reach,
                ))?;
            }
        }
        Ok(())
    }

    pub(super) fn go_out(&self) -> Result<()> {
        let fade = self.layer.Compositor()?.CreateScalarKeyFrameAnimation()?;
        fade.InsertKeyFrame(1.0, 0.0)?;
        fade.SetDuration(TimeSpan {
            Duration: i64::from(LEAVE_MS) * 10_000,
        })?;
        self.layer.StartAnimation(h!("Opacity"), &fade)
    }
}

/// The two ends of a gradient turned by `turn` of a full circle.
fn ends(turn: f32) -> (Vector2, Vector2) {
    // A little past the corners, so that no colour is cut off.
    let (sin, cos) = ((turn + 0.125) * TAU).sin_cos();
    let (x, y) = (cos * 0.6, sin * 0.6);
    (
        Vector2::new(0.5 - x, 0.5 - y),
        Vector2::new(0.5 + x, 0.5 + y),
    )
}

impl Edge {
    fn aim(&self, turn: f32) -> Result<()> {
        let (from, to) = ends(turn);
        self.gradient.SetStartPoint(from)?;
        self.gradient.SetEndPoint(to)
    }

    /// Turns the light once and lets it come to rest at `rest` brightness.
    fn run(&self, strength: f32, rest: f32) -> Result<()> {
        let compositor = self.visual.Compositor()?;
        let steady = compositor.CreateLinearEasingFunction()?;
        let start = compositor.CreateVector2KeyFrameAnimation()?;
        let end = compositor.CreateVector2KeyFrameAnimation()?;
        for step in 0..=STEPS {
            let at = f32::from(step) / f32::from(STEPS);
            let left = 1.0 - at;
            let (from, to) = ends(1.0 - left * left * left);
            start.InsertKeyFrameWithEasingFunction(at, from, &steady)?;
            end.InsertKeyFrameWithEasingFunction(at, to, &steady)?;
        }
        let glow = compositor.CreateScalarKeyFrameAnimation()?;
        glow.InsertKeyFrame(0.0, 0.0)?;
        glow.InsertKeyFrame(0.2, strength)?;
        glow.InsertKeyFrame(0.45, 0.95 * strength)?;
        glow.InsertKeyFrame(1.0, rest)?;
        let duration = TimeSpan {
            Duration: RUN_MS * 10_000,
        };
        start.SetDuration(duration)?;
        end.SetDuration(duration)?;
        glow.SetDuration(duration)?;
        self.gradient.StartAnimation(h!("StartPoint"), &start)?;
        self.gradient.StartAnimation(h!("EndPoint"), &end)?;
        self.visual.StartAnimation(h!("Opacity"), &glow)
    }
}

impl Surface {
    /// Lights the edges up around `areas`. Without `moving` the glass has its
    /// light from the start and the screen gets none.
    pub fn shine(
        &mut self,
        areas: &[Area],
        shade: Shade,
        scale: f32,
        moving: bool,
    ) -> Result<()> {
        if self.light.made_for != Some((scale, shade)) {
            self.light.layer.Children()?.RemoveAll()?;
            self.light.screen = None;
            self.light.rims.clear();
            let radius = 46.0 * scale;
            let within = 22.0 * scale * shade.size;
            let screen = Glow {
                side: 2 * (radius + 5.0 * within).ceil() as u32,
                margin: 0.0,
                radius,
                within,
                beyond: 70.0 * scale,
                halo: 1.0,
            };
            let rim = Glow {
                side: 2 * ((REACH + GLASS_CORNER) * scale).ceil() as u32 + 4,
                margin: (REACH * scale).round(),
                radius: GLASS_CORNER * scale,
                within: 1.1 * scale,
                // No further than the picture's border.
                beyond: 9.0 * scale * shade.size.min(1.2),
                halo: 0.42,
            };
            self.light.screen = Some(self.light.edge(&self.graphics, screen, shade.color)?);
            for _ in 0..2 {
                let edge = self.light.edge(&self.graphics, rim, shade.color)?;
                self.light.rims.push(edge);
            }
            self.light.made_for = Some((scale, shade));
        }
        self.light.layer.StopAnimation(h!("Opacity"))?;
        self.light.layer.SetOpacity(1.0)?;
        if let Some(screen) = &self.light.screen {
            screen
                .visual
                .SetSize(Vector2::new(self.size.0 as f32, self.size.1 as f32))?;
            if moving {
                screen.run(shade.strength, 0.0)?;
            } else {
                screen.visual.StopAnimation(h!("Opacity"))?;
                screen.visual.SetOpacity(0.0)?;
            }
        }
        for rim in &self.light.rims {
            if moving {
                rim.run(shade.strength, RESTING * shade.strength)?;
            } else {
                rim.visual.SetOpacity(RESTING * shade.strength)?;
            }
        }
        self.light.frame(areas, scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_glow_is_brightest_on_the_edge_and_gone_at_the_border() {
        let glow = Glow {
            side: 148,
            margin: 44.0,
            radius: 28.0,
            within: 1.1,
            beyond: 9.0,
            halo: 0.42,
        };
        assert!(glow.at(74.0, 44.2) > 0.8);
        assert!(glow.at(74.0, 74.0) < 0.01, "clear inside the glass");
        assert!(glow.at(74.0, 0.5) < 0.01, "no line where the picture ends");
        assert!(glow.at(74.0, 40.0) > glow.at(74.0, 30.0));
        assert_eq!(glow.pixels().len(), 148 * 148 * 4);
    }
}
