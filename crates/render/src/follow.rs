//! PhotoMesa: following a region from frame to frame, with a measure of how sure the result is.
//!
//! Each step takes the motion [`crate::track`] finds (features, Lucas–Kanade, RANSAC) and compares
//! the picture inside the region before and after with normalised cross-correlation. When there is
//! no such motion or the pictures disagree, as after a jump or with motion blur, it looks for the
//! region around where it was: an exhaustive correlation search on a reduced picture, refined down
//! to full size. That search finds a new position only, not a turn or a change of size.

use filmcraft_geom::{Affine, Vec2};
use filmcraft_project::TrackMethod;
use rayon::prelude::*;

use crate::track::{Gray, Prepared, track_step};

/// Below this likeness the motion from the features is checked against a search.
const DOUBT: f64 = 0.75;
/// Points compared along each side of the region.
const GRID: usize = 24;

/// One step of a followed region.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Followed {
    /// Maps the first frame's pixels to the second's.
    pub transform: Affine,
    /// 0..1.
    pub confidence: f64,
}

fn bounds(region: &[Vec2]) -> (Vec2, Vec2) {
    region.iter().fold((Vec2::new(f64::INFINITY, f64::INFINITY), Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| {
        (Vec2::new(lo.x.min(p.x), lo.y.min(p.y)), Vec2::new(hi.x.max(p.x), hi.y.max(p.y)))
    })
}

fn inside(region: &[Vec2], p: Vec2) -> bool {
    let mut odd = false;
    for (i, a) in region.iter().enumerate() {
        let b = region[(i + 1) % region.len()];
        if (a.y <= p.y) != (b.y <= p.y) && a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) > p.x {
            odd = !odd;
        }
    }
    odd
}

/// Points spread over the region, all of them on `g`.
fn points(region: &[Vec2], g: &Gray) -> Vec<Vec2> {
    let (lo, hi) = bounds(region);
    let step = |a: f64, b: f64, i: usize| a + (b - a) * (i as f64 + 0.5) / GRID as f64;
    (0..GRID * GRID)
        .map(|i| Vec2::new(step(lo.x, hi.x, i % GRID), step(lo.y, hi.y, i / GRID)))
        .filter(|p| p.x >= 0.0 && p.y >= 0.0 && p.x < g.w as f64 && p.y < g.h as f64 && inside(region, *p))
        .collect()
}

/// The values at some points, with their mean taken away, and their spread. `None` for a plain patch.
fn patch(g: &Gray, at: impl Iterator<Item = Vec2>) -> Option<(Vec<f64>, f64)> {
    let mut v: Vec<f64> = at.map(|p| f64::from(g.sample(p.x as f32, p.y as f32))).collect();
    if v.len() < 12 {
        return None;
    }
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    v.iter_mut().for_each(|x| *x -= mean);
    let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    (norm * norm / v.len() as f64 > 1e-5).then_some((v, norm))
}

fn likeness(a: &(Vec<f64>, f64), b: &(Vec<f64>, f64)) -> f64 {
    a.0.iter().zip(&b.0).map(|(x, y)| x * y).sum::<f64>() / (a.1 * b.1)
}

/// How alike the region of `a` and the place `m` takes it to in `b` look (−1..1); `None` when
/// either is plain.
pub fn compare(a: &Prepared, b: &Prepared, region: &[Vec2], m: &Affine) -> Option<f64> {
    // one level down, where noise and compression weigh less
    let level = a.levels().len().min(b.levels().len()).min(2) - 1;
    let s = 1.0 / f64::from(1u32 << level);
    let small: Vec<Vec2> = region.iter().map(|p| *p * s).collect();
    let (ga, gb) = (&a.levels()[level], &b.levels()[level]);
    let pts = points(&small, ga);
    let pa = patch(ga, pts.iter().copied())?;
    let pb = patch(gb, pts.iter().map(|p| m.apply(*p * (1.0 / s)) * s))?;
    Some(likeness(&pa, &pb))
}

/// The shift that puts the region of `a` where it looks most alike in `b`, and that likeness.
fn search(a: &Prepared, b: &Prepared, region: &[Vec2]) -> Option<(Vec2, f64)> {
    let (lo, hi) = bounds(region);
    let side = (hi.x - lo.x).min(hi.y - lo.y);
    let base = a.base();
    let reach = (hi.x - lo.x).max(hi.y - lo.y).max(base.w as f64 * 0.12);
    let levels = a.levels().len().min(b.levels().len());
    // the smallest picture on which the region is still 12 pixels wide
    let top = (0..levels).rev().find(|l| side / f64::from(1u32 << l) >= 12.0).unwrap_or(0);
    let mut best = (Vec2::ZERO, -1.0);
    for level in (0..=top).rev() {
        let s = 1.0 / f64::from(1u32 << level);
        let (ga, gb) = (&a.levels()[level], &b.levels()[level]);
        let small: Vec<Vec2> = region.iter().map(|p| *p * s).collect();
        let pts = points(&small, ga);
        let pa = patch(ga, pts.iter().copied())?;
        let r = if level == top { (reach * s).ceil() as i32 } else { 2 };
        let from = best.0 * s;
        let score = |d: Vec2| patch(gb, pts.iter().map(|p| *p + d)).map_or(-1.0, |pb| likeness(&pa, &pb));
        let (d, v) = (0..(2 * r + 1) * (2 * r + 1))
            .into_par_iter()
            .map(|i| {
                let d = from + Vec2::new(f64::from(i % (2 * r + 1) - r), f64::from(i / (2 * r + 1) - r));
                // of two equal places the nearer one
                let far = if level == top { 0.05 * d.length() / (reach * s) } else { 0.0 };
                (d, score(d) - far)
            })
            .reduce(|| (from, -2.0), |x, y| if y.1 > x.1 { y } else { x });
        // between pixels: the top of a parabola through the neighbours
        let d = if level == 0 {
            let peak = |lo: f64, hi: f64| {
                let bend = lo - 2.0 * v + hi;
                if bend < -1e-9 { ((lo - hi) / (2.0 * bend)).clamp(-0.5, 0.5) } else { 0.0 }
            };
            let (x, y) = (Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0));
            d + Vec2::new(peak(score(d - x), score(d + x)), peak(score(d - y), score(d + y)))
        } else {
            d
        };
        best = (d * (1.0 / s), v);
    }
    Some(best)
}

/// Follow the picture inside `region` (a polygon in frame pixels) from `a` to `b`. `None` when there
/// is nothing in it to hold on to.
pub fn follow(a: &Prepared, b: &Prepared, region: &[Vec2], method: TrackMethod) -> Option<Followed> {
    if region.len() < 3 {
        return None;
    }
    let moved = track_step(a, b, region, method).and_then(|st| {
        let size = st.transform.determinant().abs().sqrt();
        let turn = st.transform.b.atan2(st.transform.a).to_degrees().abs();
        // more than an object does between two frames
        if !(0.75..=1.33).contains(&size) || turn > 25.0 {
            return None;
        }
        let like = compare(a, b, region, &st.transform)?;
        Some((st.transform, like, 0.6 + 0.4 * st.inliers as f64 / st.features.max(1) as f64))
    });
    let mut best = moved;
    if moved.is_none_or(|(_, like, _)| like < DOUBT)
        && let Some((d, _)) = search(a, b, region)
    {
        let m = Affine::translate(d.x, d.y);
        if let Some(like) = compare(a, b, region, &m)
            && moved.is_none_or(|(_, was, _)| like > was + 0.1)
        {
            best = Some((m, like, 0.85));
        }
    }
    let (transform, like, held) = best?;
    Some(Followed { transform, confidence: ((like - 0.4) / 0.5).clamp(0.0, 1.0) * held })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(x: i64, y: i64) -> f64 {
        let mut h = (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)) as u64;
        h ^= h >> 13;
        h = h.wrapping_mul(0x5bd1_e995_9d1d_4f2d);
        (h >> 40) as f64 / (1u64 << 24) as f64
    }

    /// Smooth random texture with 8-pixel detail.
    fn texture(x: f64, y: f64) -> f64 {
        let (u, v) = (x / 8.0, y / 8.0);
        let (iu, iv) = (u.floor(), v.floor());
        let (fu, fv) = (u - iu, v - iv);
        let n = |a: f64, b: f64| noise((iu + a) as i64, (iv + b) as i64);
        let top = n(0.0, 0.0) + (n(1.0, 0.0) - n(0.0, 0.0)) * fu;
        top + (n(0.0, 1.0) + (n(1.0, 1.0) - n(0.0, 1.0)) * fu - top) * fv
    }

    /// A 60 × 60 textured square centred at `c` on a quieter background, with an optional cover.
    fn frame(c: Vec2, cover: bool) -> Prepared {
        let (w, h) = (480usize, 270usize);
        let px = (0..w * h)
            .map(|i| {
                let p = Vec2::new((i % w) as f64, (i / w) as f64);
                let o = p - c;
                let v = if cover && p.x < c.x + 40.0 && p.x > c.x - 40.0 {
                    texture(p.x + 5000.0, p.y + 900.0)
                } else if o.x.abs() < 30.0 && o.y.abs() < 30.0 {
                    texture(o.x + 400.0, o.y + 400.0)
                } else {
                    0.4 + 0.15 * texture(p.x + 9000.0, p.y)
                };
                v as f32
            })
            .collect();
        Prepared::new(Gray::new(w, h, px))
    }

    fn square(c: Vec2) -> Vec<Vec2> {
        [(-25.0, -25.0), (25.0, -25.0), (25.0, 25.0), (-25.0, 25.0)].map(|(x, y)| c + Vec2::new(x, y)).to_vec()
    }

    #[test]
    fn it_finds_a_slow_move_and_a_jump_and_is_sure_of_both() {
        let from = Vec2::new(150.0, 130.0);
        for by in [Vec2::new(3.4, -1.6), Vec2::new(51.0, 23.0), Vec2::new(-48.0, 30.5)] {
            let f = follow(&frame(from, false), &frame(from + by, false), &square(from), TrackMethod::PositionScaleRotation).unwrap();
            let off = (f.transform.apply(from) - from - by).length();
            assert!(off < 1.0, "{by:?}: {off} px off");
            assert!(f.confidence > 0.6, "{by:?}: {}", f.confidence);
        }
    }

    #[test]
    fn a_covered_object_lowers_the_confidence() {
        let at = Vec2::new(200.0, 130.0);
        let c = follow(&frame(at, false), &frame(at, true), &square(at), TrackMethod::Position).map_or(0.0, |f| f.confidence);
        assert!(c < 0.25, "{c}");
    }

    #[test]
    fn a_plain_picture_is_refused() {
        let g = || Prepared::new(Gray::new(200, 200, vec![0.5; 40_000]));
        assert!(follow(&g(), &g(), &square(Vec2::new(100.0, 100.0)), TrackMethod::Position).is_none());
    }
}
