//! The see-through panes of the glass launcher and the sheet of apps that
//! scrolls inside the larger one. The sheet is one picture, which Windows
//! moves by itself, so scrolling redraws nothing.

use windows::UI::Composition::{
    CompositionGraphicsDevice, CompositionRoundedRectangleGeometry, Compositor, ContainerVisual, SpriteVisual,
};
use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;
use windows::core::{Result, h};
use windows_numerics::{Vector2, Vector3};

use super::{Layer, Surface, bubbles::Bubbles};
use crate::launchpad::Area;

pub(super) struct Glass {
    /// The blurred desktop, only where a pane is.
    behind: ContainerVisual,
    panes: Vec<(SpriteVisual, CompositionRoundedRectangleGeometry)>,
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
        let behind = compositor.CreateContainerVisual()?;
        let mut panes = Vec::new();
        for _ in 0..2 {
            let pane = compositor.CreateSpriteVisual()?;
            pane.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
            let shape = compositor.CreateRoundedRectangleGeometry()?;
            pane.SetClip(&compositor.CreateGeometricClipWithGeometry(&shape)?)?;
            pane.SetIsVisible(false)?;
            behind.Children()?.InsertAtTop(&pane)?;
            panes.push((pane, shape));
        }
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
            behind,
            panes,
            opening,
            ring,
            picture,
        })
    }

    pub(super) fn behind(&self) -> &ContainerVisual {
        &self.behind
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
    /// Puts the panes at `areas`, the desktop blurred in them if `blurred`,
    /// and none where there is no area.
    pub fn place_panes(
        &mut self,
        areas: &[Area],
        radius: f32,
        scale: f32,
        blurred: bool,
    ) -> Result<()> {
        for (index, (pane, shape)) in self.glass.panes.iter().enumerate() {
            let area = areas.get(index);
            if let Some(&area) = area {
                shape.SetSize(place(pane, area, scale)?)?;
                shape.SetCornerRadius(Vector2::new(radius * scale, radius * scale))?;
            }
            pane.SetIsVisible(blurred && area.is_some())?;
        }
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
        self.bubbles.set_scale(scale);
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
        self.glass.opening.SetIsVisible(false)
    }
}
