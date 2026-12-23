//! The watch's round icons: each a sprite of its own, which Windows moves,
//! shrinks and fades by itself as the one page scrolls past. Scrolling redraws
//! nothing, so it stays smooth however many apps there are.

use std::cell::Cell;

use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::UI::Composition::{CompositionPropertySet, ContainerVisual, SpriteVisual};
use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;
use windows::core::{Interface, Result, h};
use windows_numerics::{Vector2, Vector3};

use super::{Layer, Surface};
use crate::launchpad::{Lens, WATCH_ICON};

/// Space around each icon for the ring of the one pointed at.
pub const ROOM: f32 = 6.0;
/// The scroll settles in about this long, with a trace of give at the end.
pub(super) const GLIDE_MS: i64 = 380;
const GLIDE_DAMPING: f32 = 0.88;
/// Scrolling on past an end pushes the page this fast, and it springs back.
const PUSH: f32 = 1500.0;
const PUSH_DAMPING: f32 = 0.6;

/// What an icon's picture shows, to draw it again only when that changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub target: String,
    /// The icon has been read; until then a plain circle stands for it.
    pub read: bool,
    pub selected: bool,
    pub faded: bool,
}

/// One app: its picture and the middle of its place before any scrolling.
pub struct Spot {
    pub face: Face,
    pub middle: (f32, f32),
    /// It is being held, so it is drawn on the layer that can sink and rise.
    pub held: bool,
}

pub(super) struct Bubbles {
    layer: ContainerVisual,
    /// Holds how far the page has scrolled, as `y`, in pixels.
    view: CompositionPropertySet,
    all: Vec<Bubble>,
    /// Where the page rests or is headed. `None` until it is first placed.
    target: Cell<Option<f32>>,
    laid: Option<(Lens, f32)>,
    scale: Cell<f32>,
    glide: Cell<i64>,
}

struct Bubble {
    visual: SpriteVisual,
    picture: Layer,
    face: Option<Face>,
    middle: (f32, f32),
}

impl Bubbles {
    pub(super) fn new(layer: ContainerVisual) -> Result<Self> {
        let view = layer.Compositor()?.CreatePropertySet()?;
        view.InsertScalar(h!("y"), 0.0)?;
        Ok(Self {
            layer,
            view,
            all: Vec::new(),
            target: Cell::new(None),
            laid: None,
            scale: Cell::new(1.0),
            glide: Cell::new(GLIDE_MS),
        })
    }

    pub(super) fn view(&self) -> &CompositionPropertySet {
        &self.view
    }

    /// What a device independent pixel is worth on the page being scrolled, and
    /// how long a scroll takes on it.
    pub(super) fn set_scale(&self, scale: f32, glide: i64) {
        self.scale.set(scale);
        self.glide.set(glide);
    }

    pub(super) fn show(&self, shown: bool) -> Result<()> {
        self.layer.SetIsVisible(shown)
    }

    pub(super) fn forget_scroll(&self) {
        self.target.set(None);
    }

    /// Scrolls to `to` pixels: at once, or gliding on from its present speed.
    pub(super) fn scroll(&self, to: f32, glide: bool) -> Result<()> {
        let before = self.target.replace(Some(to));
        if before == Some(to) {
            return Ok(());
        }
        if before.is_none() || !glide {
            self.view.StopAnimation(h!("y"))?;
            return self.view.InsertScalar(h!("y"), to);
        }
        self.spring(to, GLIDE_DAMPING, None)
    }

    /// Gives a little at an end of the page, `way` being 1 at the bottom.
    pub(super) fn push(&self, way: f32, scale: f32) -> Result<()> {
        let Some(at) = self.target.get() else {
            return Ok(());
        };
        self.spring(at, PUSH_DAMPING, Some(way * PUSH * scale))
    }

    fn spring(&self, to: f32, damping: f32, speed: Option<f32>) -> Result<()> {
        let spring = self.view.Compositor()?.CreateSpringScalarAnimation()?;
        spring.SetDampingRatio(damping)?;
        spring.SetPeriod(TimeSpan {
            Duration: self.glide.get() * 10_000,
        })?;
        let to: IReference<f32> = PropertyValue::CreateSingle(to)?.cast()?;
        spring.SetFinalValue(&to)?;
        if let Some(speed) = speed {
            spring.SetInitialVelocity(speed)?;
        }
        self.view.StartAnimation(h!("y"), &spring)
    }
}

impl Bubble {
    /// Ties the sprite to the scroll: `Lens::through`, for Windows to work out.
    fn follow(&self, view: &CompositionPropertySet, lens: &Lens, scale: f32) -> Result<()> {
        let visual = &self.visual;
        let compositor = visual.Compositor()?;
        let own = visual.Properties()?;
        own.InsertScalar(h!("far"), 0.0)?;
        own.InsertScalar(h!("size"), 1.0)?;
        let (x, y) = self.middle;
        let across = (x - lens.middle.0) / lens.half.0;

        let far = compositor.CreateExpressionAnimationWithExpression(h!(
            "Sqrt(Square((middle - view.y) / half) + wide)"
        ))?;
        far.SetReferenceParameter(h!("view"), view)?;
        far.SetScalarParameter(h!("middle"), (y - lens.middle.1) * scale)?;
        far.SetScalarParameter(h!("half"), lens.half.1 * scale)?;
        far.SetScalarParameter(h!("wide"), Lens::ACROSS * across * across)?;
        own.StartAnimation(h!("far"), &far)?;

        let size = compositor.CreateExpressionAnimationWithExpression(h!(
            "1.0 - deep * Square(Clamp((own.far - from) / reach, 0.0, 1.0))"
        ))?;
        size.SetReferenceParameter(h!("own"), &own)?;
        size.SetScalarParameter(h!("deep"), Lens::DEEP)?;
        size.SetScalarParameter(h!("from"), Lens::FROM)?;
        size.SetScalarParameter(h!("reach"), Lens::REACH)?;
        own.StartAnimation(h!("size"), &size)?;

        let grow = compositor
            .CreateExpressionAnimationWithExpression(h!("Vector3(own.size, own.size, 1.0)"))?;
        grow.SetReferenceParameter(h!("own"), &own)?;
        visual.StartAnimation(h!("Scale"), &grow)?;

        let fade = compositor.CreateExpressionAnimationWithExpression(h!(
            "Clamp((end - own.far) / over, 0.0, 1.0)"
        ))?;
        fade.SetReferenceParameter(h!("own"), &own)?;
        fade.SetScalarParameter(h!("end"), Lens::END)?;
        fade.SetScalarParameter(h!("over"), Lens::FADE)?;
        visual.StartAnimation(h!("Opacity"), &fade)?;

        let half = (WATCH_ICON / 2.0 + ROOM) * scale;
        let place = compositor.CreateExpressionAnimationWithExpression(h!(
            "Vector3(left - across * (1.0 - own.size) * pull, top + middle - view.y - (middle - view.y) / half * (1.0 - own.size) * pull, 0.0)"
        ))?;
        place.SetReferenceParameter(h!("own"), &own)?;
        place.SetReferenceParameter(h!("view"), view)?;
        place.SetScalarParameter(h!("left"), x * scale - half)?;
        place.SetScalarParameter(h!("top"), lens.middle.1 * scale - half)?;
        place.SetScalarParameter(h!("middle"), (y - lens.middle.1) * scale)?;
        place.SetScalarParameter(h!("half"), lens.half.1 * scale)?;
        place.SetScalarParameter(h!("across"), across)?;
        place.SetScalarParameter(h!("pull"), Lens::PULL * scale)?;
        visual.StartAnimation(h!("Offset"), &place)
    }
}

impl Surface {
    /// Shows `spots` through `lens`, drawing with `paint` only the pictures
    /// that changed. `true` if any did.
    pub fn draw_bubbles(
        &mut self,
        lens: &Lens,
        scale: f32,
        spots: &[Spot],
        mut paint: impl FnMut(usize, &ID2D1RenderTarget) -> Result<()>,
    ) -> Result<bool> {
        let compositor = self.root.Compositor()?;
        let moved = self.bubbles.laid != Some((*lens, scale));
        self.bubbles.laid = Some((*lens, scale));
        self.bubbles.set_scale(scale, GLIDE_MS);
        let side = (WATCH_ICON + 2.0 * ROOM) * scale;
        let pixels = side.ceil() as i32;
        for gone in self.bubbles.all.drain(spots.len().min(self.bubbles.all.len())..) {
            self.bubbles.layer.Children()?.Remove(&gone.visual)?;
        }
        let mut drawn = false;
        for (index, spot) in spots.iter().enumerate() {
            let fresh = index == self.bubbles.all.len();
            if fresh {
                let picture = Layer::new(&self.graphics)?;
                let visual = compositor.CreateSpriteVisual()?;
                visual.SetBrush(&compositor.CreateSurfaceBrushWithSurface(&picture.drawing)?)?;
                self.bubbles.layer.Children()?.InsertAtTop(&visual)?;
                self.bubbles.all.push(Bubble {
                    visual,
                    picture,
                    face: None,
                    middle: spot.middle,
                });
            }
            let bubble = &mut self.bubbles.all[index];
            if fresh || moved || bubble.middle != spot.middle {
                bubble.middle = spot.middle;
                let size = pixels as f32;
                bubble.visual.SetSize(Vector2::new(size, size))?;
                let half = side / 2.0;
                bubble.visual.SetCenterPoint(Vector3::new(half, half, 0.0))?;
                bubble.follow(&self.bubbles.view, lens, scale)?;
            }
            if moved || bubble.face.as_ref() != Some(&spot.face) {
                bubble.face = None;
                bubble
                    .picture
                    .draw((pixels, pixels), scale, |target| paint(index, target))?;
                bubble.face = Some(spot.face.clone());
                drawn = true;
            }
            bubble.visual.SetIsVisible(!spot.held)?;
        }
        self.bubbles.show(true)?;
        Ok(drawn)
    }

    /// Scrolls the icons to `to`, in device independent pixels.
    pub fn scroll_bubbles(&self, to: f32, glide: bool) -> Result<()> {
        self.bubbles
            .scroll((to * self.bubbles.scale.get()).round(), glide)
    }

    pub fn push_bubbles(&self, way: f32) -> Result<()> {
        self.bubbles.push(way, self.bubbles.scale.get())
    }

    pub fn hide_bubbles(&self) -> Result<()> {
        self.bubbles.show(false)
    }

    /// The next scroll is a jump, not a glide from where the page was left.
    pub fn forget_scroll(&self) {
        self.bubbles.forget_scroll();
    }
}
