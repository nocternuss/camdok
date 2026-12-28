//! The glass launcher's sheet of apps, which scrolls inside its panel. It is
//! one picture, which Windows moves by itself, so scrolling redraws nothing.

use windows::UI::Composition::{
    CompositionGraphicsDevice, Compositor, ContainerVisual, SpriteVisual,
};
use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;
use windows::core::{Result, h};
use windows_numerics::{Vector2, Vector3};

use super::{Layer, Surface, bubbles::Bubbles};
use crate::launchpad::Area;

/// A page of plain rows is quicker to follow than the watch's.
const GLIDE_MS: i64 = 220;

pub(super) struct Glass {
    /// What of the sheet shows.
    opening: ContainerVisual,
    /// Around the app pointed at, beneath the picture.
    ring: (SpriteVisual, Layer),
    picture: (SpriteVisual, Layer),
}

impl Glass {
    pub(super) fn new(
        compositor: &Compositor,
        graphics: &CompositionGraphicsDevice,
        bubbles: &Bubbles,
    ) -> Result<Self> {
        let opening = compositor.CreateContainerVisual()?;
        opening.SetClip(&compositor.CreateInsetClip()?)?;
        opening.SetIsVisible(false)?;
        let sheet = compositor.CreateContainerVisual()?;
        opening.Children()?.InsertAtTop(&sheet)?;
        let follow =
            compositor.CreateExpressionAnimationWithExpression(h!("Vector3(0.0, -view.y, 0.0)"))?;
        follow.SetReferenceParameter(h!("view"), bubbles.view())?;
        sheet.StartAnimation(h!("Offset"), &follow)?;
        let sprite = || -> Result<(SpriteVisual, Layer)> {
            let layer = Layer::new(graphics)?;
            let visual = compositor.CreateSpriteVisual()?;
            visual.SetBrush(&compositor.CreateSurfaceBrushWithSurface(&layer.drawing)?)?;
            sheet.Children()?.InsertAtTop(&visual)?;
            Ok((visual, layer))
        };
        let ring = sprite()?;
        let picture = sprite()?;
        Ok(Self {
            opening,
            ring,
            picture,
        })
    }

    pub(super) fn opening(&self) -> &ContainerVisual {
        &self.opening
    }
}

fn place(visual: &SpriteVisual, area: Area, scale: f32) -> Result<Vector2> {
    let size = Vector2::new((area.width * scale).round(), (area.height * scale).round());
    visual.SetOffset(Vector3::new(
        (area.left * scale).round(),
        (area.top * scale).round(),
        0.0,
    ))?;
    visual.SetSize(size)?;
    Ok(size)
}

impl Surface {
    /// Keeps the light on the edges of the panes, wherever they are.
    pub fn place_panes(&self, areas: &[Area], scale: f32) -> Result<()> {
        self.light.frame(areas, scale)
    }

    /// Shows the sheet, `tall` in all, through `view`. `paint` draws it again.
    pub fn draw_sheet(
        &mut self,
        view: Area,
        tall: f32,
        scale: f32,
        paint: Option<impl FnOnce(&ID2D1RenderTarget) -> Result<()>>,
    ) -> Result<()> {
        self.bubbles.set_scale(scale, GLIDE_MS);
        let size = (
            (view.width * scale).ceil() as i32,
            ((tall.max(1.0) * scale).ceil() as i32).min(16_000),
        );
        let opening = &self.glass.opening;
        opening.SetOffset(Vector3::new(
            (view.left * scale).round(),
            (view.top * scale).round(),
            0.0,
        ))?;
        opening.SetSize(Vector2::new(size.0 as f32, (view.height * scale).round()))?;
        if let Some(paint) = paint {
            let (visual, layer) = &self.glass.picture;
            layer.draw(size, scale, paint)?;
            visual.SetSize(Vector2::new(size.0 as f32, size.1 as f32))?;
        }
        opening.SetIsVisible(true)
    }

    /// Draws the ring of the app pointed at, at `area` of the sheet.
    pub fn draw_ring(
        &self,
        area: Area,
        scale: f32,
        paint: impl FnOnce(&ID2D1RenderTarget) -> Result<()>,
    ) -> Result<()> {
        let (visual, layer) = &self.glass.ring;
        let size = place(visual, area, scale)?;
        layer.draw((size.X as i32, size.Y as i32), scale, paint)?;
        visual.SetIsVisible(true)
    }

    pub fn hide_ring(&self) -> Result<()> {
        self.glass.ring.0.SetIsVisible(false)
    }

    pub fn hide_sheet(&self) -> Result<()> {
        self.glass.opening.SetIsVisible(false)?;
        self.glass.picture.1.empty()?;
        self.glass.ring.1.empty()
    }
}
