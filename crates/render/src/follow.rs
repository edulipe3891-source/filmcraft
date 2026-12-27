//! PhotoMesa: following a region from frame to frame, with a measure of how sure the result is.
//!
//! Each step takes the motion [`crate::track`] finds (features, Lucas–Kanade, RANSAC) and compares
//! the picture inside the region before and after with normalised cross-correlation. When there is
//! no such motion or the pictures disagree, as after a jump or with motion blur, it looks for the
//! region around where it was: an exhaustive correlation search on a reduced picture, refined down
//! to full size. That search finds a new position only, not a turn or a change of size.
//!
//! Games and crowds are full of things that look the same. So the search looks around where the
//! object should be by now, passes over places where something like it already was while the object
//! was elsewhere, and the colours have to agree as well as the light and dark.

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

/// A frame to follow something in: light and dark in full, colour at a quarter of the size.
pub struct Look {
    y: Gray,
    /// Blue and red difference.
    chroma: [Gray; 2],
}

/// Pixels of a frame per colour sample.
const COLOUR: usize = 4;

impl Look {
    pub fn from_rgba8(w: usize, h: usize, rgba: &[u8]) -> Self {
        let y = Gray::from_rgba8(w, h, rgba);
        let (cw, ch) = (w.div_ceil(COLOUR), h.div_ceil(COLOUR));
        let px: Vec<[f32; 2]> = (0..cw * ch)
            .into_par_iter()
            .map(|i| {
                let (x0, y0) = (i % cw * COLOUR, i / cw * COLOUR);
                let (mut sum, mut n) = ([0.0f32; 2], 0.0f32);
                for at in (y0..(y0 + COLOUR).min(h)).flat_map(|yy| (x0..(x0 + COLOUR).min(w)).map(move |xx| yy * w + xx)) {
                    if let (Some(p), Some(l)) = (rgba.get(at * 4..at * 4 + 3), y.px.get(at)) {
                        sum[0] += f32::from(p[2]) / 255.0 - l;
                        sum[1] += f32::from(p[0]) / 255.0 - l;
                        n += 1.0;
                    }
                }
                sum.map(|s| s * 0.6 / n.max(1.0))
            })
            .collect();
        Self { y, chroma: [0, 1].map(|c| Gray::new(cw, ch, px.iter().map(|p| p[c]).collect())) }
    }

    fn colour(&self, p: Vec2) -> [f64; 2] {
        // pixel centres are at integers
        let at = |v: f64| ((v + 0.5) / COLOUR as f64 - 0.5) as f32;
        [0, 1].map(|c| f64::from(self.chroma[c].sample(at(p.x), at(p.y))))
    }

    /// How much of each colour the region holds, to know the object by whatever its pose.
    pub fn palette(&self, region: &[Vec2]) -> Palette {
        let mut out = vec![0.0; PALETTE * PALETTE];
        let pts = points(region, &self.y);
        for p in &pts {
            let [u, v] = self.colour(*p).map(|c| ((c + 0.3) / 0.6).clamp(0.0, 1.0) * (PALETTE - 1) as f64);
            // shared between neighbours, so a small change of light is a small change here
            for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let (cx, cy) = ((u.floor() + x).min((PALETTE - 1) as f64), (v.floor() + y).min((PALETTE - 1) as f64));
                let part = (1.0 - (u - u.floor() - x).abs()) * (1.0 - (v - v.floor() - y).abs());
                out[cy as usize * PALETTE + cx as usize] += part / pts.len() as f64;
            }
        }
        Palette(out)
    }
}

const PALETTE: usize = 10;

/// The colours of a region ([`Look::palette`]).
pub struct Palette(Vec<f64>);

impl Palette {
    /// The part two regions have in common, 0..1.
    pub fn shared(&self, o: &Palette) -> f64 {
        self.0.iter().zip(&o.0).map(|(a, b)| a.min(*b)).sum()
    }
}

/// Where to look for the object: how far it should have moved, and how far from there it may be.
#[derive(Clone, Copy, Debug)]
pub struct Expect {
    pub shift: Vec2,
    pub reach: f64,
}

/// The part of the frame around a region, `room` wider on every side, that is in the picture both
/// here and `shift` further on: where it starts, and its size.
fn around(g: &Gray, region: &[Vec2], room: f64, shift: Vec2) -> Option<(Vec2, (usize, usize))> {
    let (lo, hi) = bounds(region);
    let (w, h) = (g.w as f64, g.h as f64);
    let (x0, y0) = ((lo.x - room).floor().max(0.0).max(-shift.x), (lo.y - room).floor().max(0.0).max(-shift.y));
    let (x1, y1) = ((hi.x + room).ceil().min(w).min(w - shift.x), (hi.y + room).ceil().min(h).min(h - shift.y));
    // a sliver holds no picture to compare (nor does a region off the frame, or one that is no number)
    (x1 - x0 >= 8.0 && y1 - y0 >= 8.0).then(|| (Vec2::new(x0, y0), ((x1 - x0) as usize, (y1 - y0) as usize)))
}

fn part(g: &Gray, o: Vec2, (w, h): (usize, usize)) -> Prepared {
    Prepared::new(g.part(o.x as usize, o.y as usize, w, h))
}

/// 1 where the colours of the region of `a` and of the place `m` takes it to in `b` agree, 0 where
/// they are others.
fn same_colours(a: &Look, b: &Look, region: &[Vec2], m: &Affine) -> f64 {
    let pts = points(region, &a.y);
    let apart = |p: &Vec2| {
        let (x, y) = (a.colour(*p), b.colour(m.apply(*p)));
        (x[0] - y[0]).hypot(x[1] - y[1])
    };
    let apart = pts.iter().map(apart).sum::<f64>() / pts.len().max(1) as f64;
    (1.0 - (apart - 0.05) / 0.08).clamp(0.0, 1.0)
}

/// How alike the region of `a` and the place `m` takes it to in `b` look, colours included (up to
/// 1); `None` when either is plain.
pub fn compare(a: &Look, b: &Look, region: &[Vec2], m: &Affine) -> Option<f64> {
    let there: Vec<Vec2> = region.iter().map(|p| m.apply(*p)).collect();
    let (oa, sa) = around(&a.y, region, 16.0, Vec2::ZERO)?;
    let (ob, sb) = around(&b.y, &there, 16.0, Vec2::ZERO)?;
    let local: Vec<Vec2> = region.iter().map(|p| *p - oa).collect();
    let within = Affine::translate(-ob.x, -ob.y).then_apply(m).then_apply(&Affine::translate(oa.x, oa.y));
    Some(likeness_at(&part(&a.y, oa, sa), &part(&b.y, ob, sb), &local, &within)? * same_colours(a, b, region, m))
}

fn likeness_at(a: &Prepared, b: &Prepared, region: &[Vec2], m: &Affine) -> Option<f64> {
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
fn search(a: &Prepared, b: &Prepared, region: &[Vec2], e: Expect) -> Option<(Vec2, f64)> {
    let (lo, hi) = bounds(region);
    let side = (hi.x - lo.x).min(hi.y - lo.y);
    let reach = e.reach;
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
                let v = score(d);
                if level != top {
                    return (d, v);
                }
                // what looked like it beside the object while that was still here is another one
                let moved = d + e.shift * s;
                let beside = moved.x.abs() > (hi.x - lo.x) * s * 0.7 || moved.y.abs() > (hi.y - lo.y) * s * 0.7;
                let other = if v > 0.2 && beside { patch(ga, pts.iter().map(|p| *p + moved)).map_or(0.0, |was| likeness(&pa, &was).max(0.0)) } else { 0.0 };
                // of two equal places the nearer one
                (d, v - other - 0.1 * d.length() / (reach * s))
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
/// is nothing in it to hold on to. Only the surroundings are looked at, so a small region costs little
/// in a large frame.
pub fn follow(a: &Look, b: &Look, region: &[Vec2], method: TrackMethod, e: Expect) -> Option<Followed> {
    if region.len() < 3 || (a.y.w, a.y.h) != (b.y.w, b.y.h) {
        return None;
    }
    let shift = Vec2::new(e.shift.x.round(), e.shift.y.round());
    let (o, size) = around(&a.y, region, e.reach + 16.0, shift)?;
    let local: Vec<Vec2> = region.iter().map(|p| *p - o).collect();
    let f = follow_near(&part(&a.y, o, size), &part(&b.y, o + shift, size), &local, method, Expect { shift, ..e })?;
    let to = o + shift;
    let transform = Affine::translate(to.x, to.y).then_apply(&f.transform).then_apply(&Affine::translate(-o.x, -o.y));
    Some(Followed { transform, confidence: f.confidence * same_colours(a, b, region, &transform) })
}

/// [`follow`] on the cut out surroundings, `b` cut out where the object is expected.
fn follow_near(a: &Prepared, b: &Prepared, region: &[Vec2], method: TrackMethod, e: Expect) -> Option<Followed> {
    let (lo, hi) = bounds(region);
    let middle = (lo + hi) * 0.5;
    let moved = track_step(a, b, region, method).and_then(|st| {
        let size = st.transform.determinant().abs().sqrt();
        let turn = st.transform.b.atan2(st.transform.a).to_degrees().abs();
        // more than an object does between two frames
        if !(0.75..=1.33).contains(&size) || turn > 25.0 || (st.transform.apply(middle) - middle).length() > e.reach {
            return None;
        }
        let like = likeness_at(a, b, region, &st.transform)?;
        Some((st.transform, like, 0.6 + 0.4 * st.inliers as f64 / st.features.max(1) as f64))
    });
    let mut best = moved;
    if moved.is_none_or(|(_, like, _)| like < DOUBT)
        && let Some((d, _)) = search(a, b, region, e)
    {
        let m = Affine::translate(d.x, d.y);
        if let Some(like) = likeness_at(a, b, region, &m)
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
    fn frame(c: Vec2, cover: bool) -> Look {
        painted(c, cover, [0.0; 2])
    }

    /// The same with the square in a colour (blue and red difference).
    fn painted(c: Vec2, cover: bool, colour: [f32; 2]) -> Look {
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
        let (cw, ch) = (w / COLOUR, h.div_ceil(COLOUR));
        let on = |i: usize| {
            let o = Vec2::new((i % cw * COLOUR) as f64, (i / cw * COLOUR) as f64) - c;
            if o.x.abs() < 30.0 && o.y.abs() < 30.0 { 1.0 } else { 0.0 }
        };
        Look { y: Gray::new(w, h, px), chroma: colour.map(|k| Gray::new(cw, ch, (0..cw * ch).map(|i| k * on(i)).collect())) }
    }

    fn square(c: Vec2) -> Vec<Vec2> {
        [(-25.0, -25.0), (25.0, -25.0), (25.0, 25.0), (-25.0, 25.0)].map(|(x, y)| c + Vec2::new(x, y)).to_vec()
    }

    const ANYWHERE: Expect = Expect { shift: Vec2::ZERO, reach: 60.0 };

    /// Two frames put together: what differs from the first in `b` wins.
    fn both(a: &Look, b: &Look) -> Look {
        let mix =
            |a: &Gray, b: &Gray, plain: &Gray| Gray::new(a.w, a.h, (0..a.px.len()).map(|i| if a.px[i] == plain.px[i] { b.px[i] } else { a.px[i] }).collect());
        let none = frame(Vec2::new(-500.0, 0.0), false);
        Look { y: mix(&a.y, &b.y, &none.y), chroma: [0, 1].map(|c| mix(&a.chroma[c], &b.chroma[c], &none.chroma[c])) }
    }

    #[test]
    fn another_one_that_was_already_there_is_not_taken_for_it() {
        let (here, there) = (Vec2::new(150.0, 130.0), Vec2::new(225.0, 130.0));
        let e = Expect { reach: 90.0, ..ANYWHERE };
        // covered while its twin beside it stays in view
        let f = follow(&both(&frame(here, false), &frame(there, false)), &frame(there, false), &square(here), TrackMethod::Position, e);
        assert!(f.is_none_or(|f| f.confidence < 0.25), "{f:?}");
        // the same move with nothing there before is the object itself
        let f = follow(&frame(here, false), &frame(there, false), &square(here), TrackMethod::Position, e).unwrap();
        assert!(f.confidence > 0.6 && (f.transform.apply(here) - there).length() < 1.0, "{f:?}");
    }

    #[test]
    fn the_same_shape_in_another_colour_is_another_thing() {
        let at = Vec2::new(150.0, 130.0);
        let (yellow, green) = (painted(at, false, [-0.25, 0.1]), painted(at, false, [-0.2, -0.1]));
        let f = follow(&yellow, &green, &square(at), TrackMethod::Position, ANYWHERE).unwrap();
        assert!(f.confidence < 0.25, "{f:?}");
        assert!(yellow.palette(&square(at)).shared(&green.palette(&square(at))) < 0.3);
        assert!(yellow.palette(&square(at)).shared(&yellow.palette(&square(at))) > 0.99);
    }

    #[test]
    fn it_finds_a_slow_move_and_a_jump_and_is_sure_of_both() {
        let from = Vec2::new(150.0, 130.0);
        for by in [Vec2::new(3.4, -1.6), Vec2::new(51.0, 23.0), Vec2::new(-48.0, 30.5)] {
            let f = follow(&frame(from, false), &frame(from + by, false), &square(from), TrackMethod::PositionScaleRotation, ANYWHERE).unwrap();
            let off = (f.transform.apply(from) - from - by).length();
            assert!(off < 1.0, "{by:?}: {off} px off");
            assert!(f.confidence > 0.6, "{by:?}: {}", f.confidence);
        }
    }

    #[test]
    fn a_covered_object_lowers_the_confidence() {
        let at = Vec2::new(200.0, 130.0);
        let c = follow(&frame(at, false), &frame(at, true), &square(at), TrackMethod::Position, ANYWHERE).map_or(0.0, |f| f.confidence);
        assert!(c < 0.25, "{c}");
    }

    #[test]
    fn a_plain_picture_is_refused() {
        let g = || Look::from_rgba8(200, 200, &[128; 160_000]);
        assert!(follow(&g(), &g(), &square(Vec2::new(100.0, 100.0)), TrackMethod::Position, ANYWHERE).is_none());
    }
}
