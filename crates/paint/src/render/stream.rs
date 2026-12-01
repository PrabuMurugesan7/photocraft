//! A stroke's dabs as [`StrokeRenderer`] paints them, for a live preview drawn somewhere else (the
//! GPU canvas paints large round brushes itself while the CPU renders the stroke that commits).
//!
//! The stream runs the same [`DabGenerator`], dab rectangles, clip and dab-area budget as the
//! renderer, so it admits exactly the dabs the renderer rasterises. It only describes computed tips
//! whose coverage is a function of the distance to the dab centre ([`gpu_round_brush`]); each dab
//! carries the numbers [`RoundTip`](super::RoundTip) and the general rasteriser's small-tip path
//! use, so another rasteriser can reproduce its coverage.

use photocraft_geom::Rect;

use super::{BrushContext, MAX_STROKE_DAB_AREA, SMALL_TIP_RADIUS, admit};
use crate::brush::BrushSettings;
use crate::dynamics::DabGenerator;
use crate::{Dab, StrokePoint, TipProfile};

/// Whether every dab of `brush` is a computed round or elliptical tip with no per-pixel features,
/// painted with one colour in Normal mode or erasing: what a [`RoundDab`] describes. Pencil tips,
/// sampled tips, noise, texture, wet edges, dual brush, colour dynamics, Behind and the other blend
/// modes are not.
pub fn gpu_round_brush(brush: &BrushSettings) -> bool {
    let b = brush.bounded_for_render();
    b.tip.bitmap().is_none()
        && !b.aliased
        && !b.square
        && !b.noise
        && !b.wet_edges
        && !b.texture.enabled
        && !b.dual_brush.enabled
        && !b.color_dynamics.enabled
        && !b.behind
        && (b.erase || b.mode == photocraft_color::BlendMode::Normal)
}

/// One dab as numbers a rasteriser needs: the pixels it may cover and its coverage function.
///
/// Coverage at pixel `(x, y)` inside `rect`: with `(dx, dy)` the pixel centre minus `center`,
/// `(u, v) = ((dx·cos + (−dy)·sin)·flip_x, (−dx·sin + (−dy)·cos)·flip_y)` and `d² = (u·roundness)² + v²`,
/// it is 0 from `d² ≥ reach2`, else `falloff(√d²)`; a small tip averages `falloff` over a 4×4 grid
/// of sub-pixel samples (offsets ±0.125, ±0.375) inside `small_reach2`. `falloff(d)` is 1 up to
/// `core`, else `soft_exp(((d − core) / shoulder)²)` with `soft_exp(u) = clamp(1 − u/64, 0, 1)^64`.
/// The dab adds `coverage × alpha` to the stroke buffer, up to `ceiling`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundDab {
    pub rect: Rect,
    pub center: [f32; 2],
    pub alpha: f32,
    pub ceiling: f32,
    /// `(cos angle, sin angle, flip_x, flip_y)`, flips as ±1.
    pub rotation: [f32; 4],
    pub roundness: f32,
    pub core: f32,
    pub shoulder: f32,
    pub reach2: f32,
    pub small: bool,
    pub small_reach2: f32,
}

impl RoundDab {
    /// `d`'s description, or `None` when its coverage isn't a [`RoundDab`]'s (Brush Projection
    /// foreshortens it, or a value isn't finite).
    fn of(ctx: &BrushContext, d: &Dab, rect: Rect) -> Option<Self> {
        if d.proj_scale < 0.999 {
            return None;
        }
        let r = d.radius;
        let ro = d.roundness.max(0.5 / r).min(1.0);
        let rm = (r * ro).max(0.5);
        let profile = TipProfile::new(rm, ctx.brush.hardness);
        let reach = profile.reach().max(rm);
        let (sn, cs) = d.angle.sin_cos();
        let dab = Self {
            rect,
            center: [d.center.x as f32, d.center.y as f32],
            alpha: d.alpha,
            ceiling: d.opacity,
            rotation: [cs, sn, if d.flip_x { -1.0 } else { 1.0 }, if d.flip_y { -1.0 } else { 1.0 }],
            roundness: ro,
            core: profile.core,
            shoulder: profile.shoulder,
            reach2: (reach + 0.5) * (reach + 0.5),
            small: rm < SMALL_TIP_RADIUS,
            small_reach2: (reach + 0.75) * (reach + 0.75),
        };
        let finite = [dab.center[0], dab.center[1], dab.alpha, dab.ceiling, cs, sn, ro, dab.core, dab.shoulder, dab.reach2].iter().all(|v| v.is_finite());
        finite.then_some(dab)
    }
}

/// The dabs a [`StrokeRenderer`](super::StrokeRenderer) made with the same brush, zoom and clip
/// rasterises, as [`RoundDab`]s. Feed it the same points in the same order (any chunking).
#[derive(Clone, Debug)]
pub struct DabStream {
    ctx: BrushContext,
    generator: DabGenerator,
    clip: Option<Rect>,
    area_left: u64,
    refused: bool,
    dabs: Vec<Dab>,
    dual: Vec<Dab>,
}

impl DabStream {
    /// `None` unless [`gpu_round_brush`] holds for `brush`.
    pub fn new(brush: &BrushSettings, zoom: f32, clip: Option<Rect>) -> Option<Self> {
        gpu_round_brush(brush).then(|| Self {
            ctx: BrushContext::new(brush),
            generator: DabGenerator::new(brush, zoom),
            clip,
            area_left: MAX_STROKE_DAB_AREA,
            refused: false,
            dabs: Vec::new(),
            dual: Vec::new(),
        })
    }

    /// The dabs `pts` add that the renderer rasterises. `None` when one of them isn't a
    /// [`RoundDab`]: the stream can't describe the stroke from there on.
    pub fn push(&mut self, pts: &[StrokePoint]) -> Option<Vec<RoundDab>> {
        self.dabs.clear();
        self.dual.clear();
        self.generator.push(pts, &mut self.dabs, &mut self.dual);
        let mut out = Vec::with_capacity(self.dabs.len());
        for d in &self.dabs {
            let rect = self.ctx.dab_rect(d, false);
            if !admit(self.clip, &mut self.area_left, &mut self.refused, rect) {
                continue;
            }
            out.push(RoundDab::of(&self.ctx, d, rect)?);
        }
        Some(out)
    }

    /// The brush's diameter in pixels.
    pub fn size(&self) -> f32 {
        self.ctx.brush.size
    }

    /// How the stream's coverage composites onto the layer.
    pub fn style(&self) -> StrokeStyle {
        let b = &self.ctx.brush;
        StrokeStyle { color: b.color, opacity: b.opacity.clamp(0.0, 1.0), erase: b.erase }
    }
}

/// How a stroke's coverage composites onto the pre-stroke pixels (straight alpha):
/// `k = min(coverage × opacity, 1)`; erasing scales alpha by `1 − k`, painting puts `color` with
/// alpha `color[3] × k` over the pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokeStyle {
    pub color: [f32; 4],
    pub opacity: f32,
    pub erase: bool,
}
