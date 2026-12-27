//! PhotoMesa: the Motion Blur effect. A clip that carries it is drawn at every place its Motion puts
//! it while the shutter is open, and the pictures are averaged in linear light, as a camera does.
//!
//! It follows the clip's own animation (Motion, and the layers of a graphic clip); movement inside
//! the footage is already in the footage. A clip that is still for the frame is drawn as usual.

use filmcraft_geom::{Affine, Vec2};
use filmcraft_project::{EffectInstance, Project, Sequence, TrackItem};
use filmcraft_time::Tick;

use crate::{Image, RenderOptions, motion_matrix, source_par, source_size};

pub const ID: &str = "motion_blur";
const MAX_SAMPLES: usize = 128;
/// Travel under this many output pixels does not show.
const STILL: f64 = 0.35;
/// Automatic sampling takes one picture per this many output pixels of travel.
const PX_PER_SAMPLE: f64 = 1.5;

/// The enabled Motion Blur of a clip.
pub fn effect(item: &TrackItem) -> Option<&EffectInstance> {
    item.effects.iter().find(|e| e.effect == ID && e.enabled)
}

/// The timeline times to draw `item` at for the frame at `t`, spread evenly over the open shutter;
/// `None` when the clip is still, so one drawing does. `layers_move`: whether the layers of a
/// graphic clip are animated and drawn anew for every time.
pub(crate) fn times(project: &Project, seq: &Sequence, item: &TrackItem, t: Tick, opts: RenderOptions, layers_move: bool) -> Option<Vec<Tick>> {
    let e = effect(item)?;
    let mt = item.effect_time_at(t);
    let number = |id: &str, or: f64| Some(e.f64_at(id, mt)).filter(|v| v.is_finite()).unwrap_or(or);
    let open = (number("shutter_angle", 180.0) / 360.0 * number("amount", 100.0) / 100.0).clamp(0.0, 8.0);
    let limit = if opts.final_quality { number("samples", 32.0) } else { number("preview_samples", 8.0) };
    let limit = (limit.round().max(1.0) as usize).min(MAX_SAMPLES);
    let frame = seq.settings.frame_rate.frame_duration().0 as f64;
    if limit < 2 || open * frame < 2.0 {
        return None;
    }
    let last = Tick((item.end().0 - 1).max(item.start.0));
    let at = |f: f64| (t + Tick(((f - 0.5) * open * frame) as i64)).clamp(item.start, last);
    let size = source_size(project, item.item)?;
    let par = source_par(project, item.item);
    // how far the clip's corners go while the shutter is open
    let corners = |f: f64| {
        let m = motion_matrix(seq, item, size, par, item.effect_time_at(at(f)));
        let (w, h) = (size.0 as f64, size.1 as f64);
        [Vec2::ZERO, Vec2::new(w, 0.0), Vec2::new(0.0, h), Vec2::new(w, h)].map(|p| m.apply(p) * opts.scale as f64)
    };
    let mut travel = [0.0f64; 4];
    let mut from = corners(0.0);
    for i in 1..=8 {
        let to = corners(i as f64 / 8.0);
        for ((sum, a), b) in travel.iter_mut().zip(from).zip(to) {
            *sum += (b - a).length();
        }
        from = to;
    }
    let travel = travel.into_iter().fold(0.0, f64::max);
    if !travel.is_finite() || travel < STILL && !layers_move {
        return None;
    }
    let automatic = e.param("automatic").and_then(|p| p.value.as_bool()).unwrap_or(true);
    let n = if automatic && !layers_move { ((travel / PX_PER_SAMPLE).ceil() as usize).clamp(2, limit) } else { limit };
    Some((0..n).map(|i| at((i as f64 + 0.5) / n as f64)).collect())
}

/// The mean of the pictures `draw` makes at each of `times`.
pub(crate) fn average(w: usize, h: usize, times: &[Tick], mut draw: impl FnMut(Tick) -> Image) -> Option<Image> {
    use rayon::prelude::*;
    let mut sum = Image::new(w, h);
    let share = 1.0 / times.len().max(1) as f32;
    let row = (w * 4).max(1);
    for t in times {
        if filmcraft_media::cancel::cancelled() {
            return None;
        }
        let one = draw(*t);
        sum.px.par_chunks_mut(row).zip(one.px.par_chunks(row)).for_each(|(to, from)| {
            for (a, b) in to.iter_mut().zip(from) {
                *a += b * share;
            }
        });
    }
    Some(sum)
}

/// Whether the layers of a graphic clip have keyframes of their own.
pub(crate) fn layers_animated(item: &TrackItem) -> bool {
    item.graphic_layers().any(|e| e.enabled && e.is_animated())
}

/// Layer pixels to output pixels at timeline `t`, as `item_layer_ex` places a layer.
pub(crate) fn placement(project: &Project, seq: &Sequence, item: &TrackItem, size: (u32, u32), t: Tick, scale: f64, px_scale: f64) -> Affine {
    let motion = motion_matrix(seq, item, size, source_par(project, item.item), item.effect_time_at(t));
    let motion = crate::reframe_cover(seq, item, size, motion);
    Affine::scale(scale, scale).then_apply(&motion).then_apply(&Affine::scale(1.0 / px_scale, 1.0 / px_scale))
}

#[cfg(test)]
#[path = "motion_blur_tests.rs"]
mod tests;
