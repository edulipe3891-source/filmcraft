//! PhotoMesa: animation curves beyond the seven stock interpolations, and curved motion paths.
//!
//! [`MotionCurve`] shapes the pace of the segment leaving a keyframe. It is optional: a keyframe
//! without one eases as it always did, and builds that don't know the field ignore it and use the
//! keyframe's plain interpolation. [`MotionPath`] bends the route of a point parameter
//! (Position), independently of the pace.

use filmcraft_geom::Vec2;
use serde::{Deserialize, Serialize};

use crate::keyframe::cubic_bezier_y_for_x;

/// The form of a curve, from (0, 0) to (1, 1) in time and value.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CurveShape {
    /// Cubic Bézier handles `[x1, y1, x2, y2]`; `y` may leave 0..1 (overshoot, anticipation).
    Bezier([f64; 4]),
    /// Falls onto the end value and rebounds `bounces` times.
    Bounce { bounces: u32 },
    /// Snaps past the end value and rings `cycles` times.
    Elastic { cycles: f64 },
    /// A damped spring that starts at rest.
    Spring { cycles: f64, damping: f64 },
}

fn one() -> f64 {
    1.0
}
fn is_one(v: &f64) -> bool {
    *v == 1.0
}
fn is_false(v: &bool) -> bool {
    !*v
}

/// A segment's pace: a shape, how strongly it applies, and how it is turned.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MotionCurve {
    pub shape: CurveShape,
    /// The preset it came from (display only).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// 0 = linear, 1 = the shape as drawn, up to 2 = exaggerated.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub intensity: f64,
    /// Turned round: how it ended is how it starts.
    #[serde(default, skip_serializing_if = "is_false")]
    pub reversed: bool,
    /// Played in the first half and turned round in the second.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirrored: bool,
}

impl MotionCurve {
    pub const MAX_INTENSITY: f64 = 2.0;

    pub fn new(name: impl Into<String>, shape: CurveShape) -> Self {
        Self { shape, name: name.into(), intensity: 1.0, reversed: false, mirrored: false }
    }

    /// The same curve with every number finite and in range; a project or a curve file may hold anything.
    pub fn sane(mut self) -> Self {
        let num = |v: f64, lo: f64, hi: f64, or: f64| if v.is_finite() { v.clamp(lo, hi) } else { or };
        self.intensity = num(self.intensity, 0.0, Self::MAX_INTENSITY, 1.0);
        self.shape = match self.shape {
            CurveShape::Bezier([x1, y1, x2, y2]) => {
                CurveShape::Bezier([num(x1, 0.0, 1.0, 1.0 / 3.0), num(y1, -3.0, 4.0, 1.0 / 3.0), num(x2, 0.0, 1.0, 2.0 / 3.0), num(y2, -3.0, 4.0, 2.0 / 3.0)])
            }
            CurveShape::Bounce { bounces } => CurveShape::Bounce { bounces: bounces.clamp(1, 8) },
            CurveShape::Elastic { cycles } => CurveShape::Elastic { cycles: num(cycles, 0.5, 12.0, 3.0) },
            CurveShape::Spring { cycles, damping } => CurveShape::Spring { cycles: num(cycles, 0.5, 12.0, 2.5), damping: num(damping, 1.0, 20.0, 6.0) },
        };
        self
    }

    /// The share of the way travelled at `u` (0..1 of the segment's time). 0 at 0 and 1 at 1.
    pub fn at(&self, u: f64) -> f64 {
        if u <= 0.0 {
            return 0.0;
        }
        if u >= 1.0 {
            return 1.0;
        }
        let turned = |u: f64| if self.reversed { 1.0 - shape_at(self.shape, 1.0 - u) } else { shape_at(self.shape, u) };
        let v = match (self.mirrored, u < 0.5) {
            (false, _) => turned(u),
            (true, true) => turned(2.0 * u) / 2.0,
            (true, false) => 1.0 - turned(2.0 - 2.0 * u) / 2.0,
        };
        u + (v - u) * self.intensity
    }

    /// The one Bézier this curve plays, with its intensity and reversal worked in; `None` for the
    /// other shapes and for a mirrored curve, which no single Bézier draws.
    pub fn plain_bezier(&self) -> Option<[f64; 4]> {
        let CurveShape::Bezier([x1, y1, x2, y2]) = self.shape else { return None };
        if self.mirrored {
            return None;
        }
        let [x1, y1, x2, y2] = if self.reversed { [1.0 - x2, 1.0 - y2, 1.0 - x1, 1.0 - y1] } else { [x1, y1, x2, y2] };
        Some([x1, x1 + (y1 - x1) * self.intensity, x2, x2 + (y2 - x2) * self.intensity])
    }

    pub fn is_linear(&self) -> bool {
        matches!(self.shape, CurveShape::Bezier([x1, y1, x2, y2]) if (x1 - y1).abs() < 1e-6 && (x2 - y2).abs() < 1e-6) || self.intensity == 0.0
    }

    /// The closest plain ease, as out and in influence: what a build without curves plays.
    pub fn fallback(&self) -> (f64, f64) {
        match self.shape {
            CurveShape::Bezier([x1, _, x2, _]) => (x1.clamp(0.01, 1.0), (1.0 - x2).clamp(0.01, 1.0)),
            _ => (1.0 / 3.0, 1.0 / 3.0),
        }
    }
}

fn shape_at(shape: CurveShape, u: f64) -> f64 {
    use std::f64::consts::TAU;
    if u <= 0.0 {
        return 0.0;
    }
    if u >= 1.0 {
        return 1.0;
    }
    match shape {
        CurveShape::Bezier([x1, y1, x2, y2]) => cubic_bezier_y_for_x(x1, y1, x2, y2, u),
        CurveShape::Bounce { bounces } => {
            // A drop, then rebounds each half as long (so a quarter as high) as the one before.
            let total = 1.0 + (0..bounces).map(|i| 0.5f64.powi(i as i32)).sum::<f64>();
            let mut t = u * total;
            if t < 1.0 {
                return t * t;
            }
            t -= 1.0;
            for i in 0..bounces {
                let len = 0.5f64.powi(i as i32);
                if t < len {
                    let half = len / 2.0;
                    return 1.0 - (half * half - (t - half) * (t - half));
                }
                t -= len;
            }
            1.0
        }
        CurveShape::Elastic { cycles } => {
            let v = 1.0 - 2f64.powf(-10.0 * u) * (TAU * cycles * u).cos();
            // what is left of the ringing at the end is spread over the curve, so it lands exactly
            let end = 1.0 - 2f64.powf(-10.0) * (TAU * cycles).cos();
            v + (1.0 - end) * u
        }
        CurveShape::Spring { cycles, damping } => {
            let w = TAU * cycles;
            let f = |t: f64| 1.0 - (-damping * t).exp() * ((w * t).cos() + damping / w * (w * t).sin());
            f(u) + (1.0 - f(1.0)) * u * u
        }
    }
}

/// The bend of the route leaving a point keyframe: Bézier handles, as offsets from the segment's
/// two ends, in the parameter's own units (pixels for Position).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MotionPath {
    /// From this keyframe's point.
    pub out: [f64; 2],
    /// From the next keyframe's point.
    pub into: [f64; 2],
}

impl MotionPath {
    const STEPS: usize = 48;

    pub fn is_finite(&self) -> bool {
        self.out.iter().chain(&self.into).all(|v| v.is_finite())
    }

    fn bezier(&self, a: Vec2, b: Vec2, s: f64) -> Vec2 {
        let (p1, p2) = (a + Vec2::new(self.out[0], self.out[1]), b + Vec2::new(self.into[0], self.into[1]));
        let r = 1.0 - s;
        a * (r * r * r) + p1 * (3.0 * r * r * s) + p2 * (3.0 * r * s * s) + b * (s * s * s)
    }

    /// The point `e` of the way along the route from `a` to `b`, by distance, so the pace is the
    /// curve's alone. Outside 0..1 (overshoot) it goes straight on along the route's end.
    pub fn at(&self, a: Vec2, b: Vec2, e: f64) -> Vec2 {
        if !self.is_finite() {
            return a + (b - a) * e;
        }
        let mut lengths = [0.0; Self::STEPS + 1];
        let mut last = a;
        for i in 1..=Self::STEPS {
            let p = self.bezier(a, b, i as f64 / Self::STEPS as f64);
            lengths[i] = lengths[i - 1] + (p - last).length();
            last = p;
        }
        let total = lengths[Self::STEPS];
        if total <= 1e-9 {
            return a + (b - a) * e;
        }
        let step = 1.0 / Self::STEPS as f64;
        if e < 0.0 || e > 1.0 {
            let (end, back) = if e < 0.0 { (a, self.bezier(a, b, step)) } else { (b, self.bezier(a, b, 1.0 - step)) };
            let d = end - back;
            let over = if e < 0.0 { -e } else { e - 1.0 };
            return if d.length() > 1e-9 { end + d * (over * total / d.length()) } else { end };
        }
        let want = e * total;
        let i = lengths.partition_point(|l| *l < want).clamp(1, Self::STEPS);
        let span = lengths[i] - lengths[i - 1];
        let f = if span > 0.0 { (want - lengths[i - 1]) / span } else { 0.0 };
        self.bezier(a, b, ((i - 1) as f64 + f) * step)
    }
}

/// The built-in curves, in the order the Motion panel shows them.
pub fn builtin_curves() -> Vec<MotionCurve> {
    let b = |name: &str, p: [f64; 4]| MotionCurve::new(name, CurveShape::Bezier(p));
    let third = 1.0 / 3.0;
    vec![
        b("Linear", [third, third, 2.0 * third, 2.0 * third]),
        b("Ease In", [0.42, 0.0, 1.0, 1.0]),
        b("Ease Out", [0.0, 0.0, 0.58, 1.0]),
        b("Ease In Out", [0.42, 0.0, 0.58, 1.0]),
        b("Smooth", [0.33, 0.0, 0.2, 1.0]),
        b("Smooth Strong", [0.7, 0.0, 0.1, 1.0]),
        b("Sine", [0.37, 0.0, 0.63, 1.0]),
        b("Quadratic", [0.45, 0.0, 0.55, 1.0]),
        b("Cubic", [0.65, 0.0, 0.35, 1.0]),
        b("Exponential", [0.87, 0.0, 0.13, 1.0]),
        b("Circular", [0.85, 0.0, 0.15, 1.0]),
        MotionCurve::new("Bounce", CurveShape::Bounce { bounces: 3 }),
        MotionCurve::new("Elastic", CurveShape::Elastic { cycles: 3.5 }),
        MotionCurve::new("Spring", CurveShape::Spring { cycles: 2.5, damping: 6.0 }),
        b("Overshoot", [0.34, 1.56, 0.64, 1.0]),
        b("Back", [0.68, -0.6, 0.32, 1.6]),
        b("Anticipation", [0.36, 0.0, 0.66, -0.56]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_starts_and_ends_on_its_keyframes_without_a_jump() {
        for base in builtin_curves() {
            for (reversed, mirrored) in [(false, false), (true, false), (false, true), (true, true)] {
                let c = MotionCurve { reversed, mirrored, ..base.clone() };
                assert_eq!((c.at(0.0), c.at(1.0)), (0.0, 1.0), "{}", c.name);
                let n = 4000;
                for i in 1..=n {
                    let (a, b) = (c.at((i - 1) as f64 / n as f64), c.at(i as f64 / n as f64));
                    assert!(b.is_finite() && (b - a).abs() < 0.05, "{} {reversed} {mirrored} jumps at {i}: {a} {b}", c.name);
                }
            }
        }
    }

    #[test]
    fn overshooting_curves_leave_the_range_and_the_others_do_not() {
        let range = |name: &str| {
            let c = builtin_curves().into_iter().find(|c| c.name == name).unwrap();
            (0..=500).map(|i| c.at(i as f64 / 500.0)).fold((0.0f64, 1.0f64), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };
        for name in ["Overshoot", "Elastic", "Spring", "Back"] {
            assert!(range(name).1 > 1.02, "{name}");
        }
        for name in ["Anticipation", "Back"] {
            assert!(range(name).0 < -0.02, "{name}");
        }
        for name in ["Linear", "Smooth", "Smooth Strong", "Cubic", "Bounce"] {
            let (lo, hi) = range(name);
            assert!(lo > -1e-6 && hi < 1.0 + 1e-6, "{name}");
        }
    }

    #[test]
    fn intensity_scales_the_ease_and_reversing_swaps_its_ends() {
        let mut c = MotionCurve::new("", CurveShape::Bezier([0.42, 0.0, 1.0, 1.0]));
        let full = c.at(0.3);
        c.intensity = 0.0;
        assert!((c.at(0.3) - 0.3).abs() < 1e-9);
        c.intensity = 0.5;
        assert!(c.at(0.3) > full && c.at(0.3) < 0.3);
        c.intensity = 1.0;
        c.reversed = true;
        assert!((c.at(0.7) - (1.0 - full)).abs() < 1e-9);
    }

    #[test]
    fn hostile_numbers_become_a_usable_curve() {
        for shape in [
            CurveShape::Bezier([f64::NAN, f64::INFINITY, -5.0, 1e300]),
            CurveShape::Bounce { bounces: u32::MAX },
            CurveShape::Elastic { cycles: f64::NAN },
            CurveShape::Spring { cycles: 0.0, damping: f64::NEG_INFINITY },
        ] {
            let c = MotionCurve { intensity: f64::NAN, ..MotionCurve::new("", shape) }.sane();
            assert!((0..=50).all(|i| c.at(i as f64 / 50.0).is_finite()), "{c:?}");
        }
    }

    #[test]
    fn a_bent_path_keeps_its_ends_and_an_even_pace() {
        let (a, b) = (Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0));
        let path = MotionPath { out: [0.0, 120.0], into: [0.0, 120.0] };
        assert!((path.at(a, b, 0.0) - a).length() < 1e-6 && (path.at(a, b, 1.0) - b).length() < 1e-6);
        assert!(path.at(a, b, 0.5).y > 50.0, "it bends away from the straight line");
        let steps: Vec<f64> = (1..=20).map(|i| (path.at(a, b, i as f64 / 20.0) - path.at(a, b, (i - 1) as f64 / 20.0)).length()).collect();
        let (lo, hi) = steps.iter().fold((f64::MAX, 0.0f64), |(l, h), s| (l.min(*s), h.max(*s)));
        assert!(hi / lo < 1.1, "even steps: {lo} {hi}");
        assert!([-0.2, 1.2].iter().all(|e| path.at(a, b, *e).length().is_finite()));
    }
}
