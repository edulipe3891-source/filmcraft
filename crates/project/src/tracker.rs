//! PhotoMesa: motion trackers. A tracker belongs to a video clip and holds where a region of its
//! picture is in each media frame; the engine's `tracking.*` commands measure it and turn it into
//! keyframes.

use filmcraft_geom::{Affine, Vec2};
use filmcraft_time::Tick;
use serde::{Deserialize, Serialize};

use crate::{MaskPath, TrackMethod};

/// Where the tracked region is in one frame of the media.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackSample {
    /// Media time.
    pub time: Tick,
    /// The region's centre, in clip pixels.
    pub center: Vec2,
    /// Against the region's own size (1 = as drawn).
    pub scale: f64,
    /// Degrees, clockwise, not wrapped at a full turn.
    pub rotation: f64,
    /// How sure the measurement is, 0..1.
    pub confidence: f64,
    /// Placed by hand.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manual: bool,
}

impl TrackSample {
    /// Maps the region as drawn, centred on the origin, to clip pixels in this frame.
    pub fn matrix(&self) -> Affine {
        Affine::motion(self.center, Vec2::new(self.scale, self.scale), self.rotation, Vec2::ZERO)
    }

    /// The place `u` (0..1) of the way to `o`, at this sample's time.
    pub fn toward(&self, o: &TrackSample, u: f64) -> TrackSample {
        self.mix(o, u, self.time)
    }

    fn mix(&self, o: &TrackSample, u: f64, time: Tick) -> TrackSample {
        let f = |a: f64, b: f64| a + (b - a) * u;
        TrackSample {
            time,
            center: self.center.lerp(o.center, u),
            scale: f(self.scale, o.scale),
            rotation: f(self.rotation, o.rotation),
            confidence: self.confidence.min(o.confidence),
            manual: false,
        }
    }
}

/// A tracker of a clip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tracker {
    /// Unique in its clip.
    pub id: u64,
    pub name: String,
    /// The region as drawn: its centre and size in clip pixels.
    pub center: Vec2,
    pub size: Vec2,
    #[serde(default)]
    pub ellipse: bool,
    #[serde(default)]
    pub method: TrackMethod,
    /// 0..100: how much the trembling of the measurement is evened out when it is used.
    #[serde(default)]
    pub smoothing: f64,
    /// Sorted by time, one per media frame.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub samples: Vec<TrackSample>,
}

impl Tracker {
    /// The measurement at media time `t`, between frames too; the first or last one outside.
    /// `None` before anything was tracked.
    pub fn sample_at(&self, t: Tick) -> Option<TrackSample> {
        let i = self.samples.partition_point(|s| s.time <= t);
        let (Some(a), b) = (i.checked_sub(1).and_then(|i| self.samples.get(i)), self.samples.get(i)) else {
            return self.samples.first().copied();
        };
        let Some(b) = b.filter(|_| a.time != t) else { return Some(*a) };
        let u = (t - a.time).0 as f64 / (b.time - a.time).0.max(1) as f64;
        Some(a.mix(b, u, t))
    }

    /// The region at media time `t`: where it was measured, or as drawn when nothing was.
    pub fn place_at(&self, t: Tick) -> TrackSample {
        self.sample_at(t).unwrap_or(TrackSample { time: t, center: self.center, scale: 1.0, rotation: 0.0, confidence: 1.0, manual: true })
    }

    /// The region's outline, centred on the origin.
    pub fn outline(&self) -> MaskPath {
        let half = self.size * 0.5;
        if self.ellipse { MaskPath::ellipse(Vec2::ZERO, half) } else { MaskPath::rect(-half.x, -half.y, half.x, half.y) }
    }

    /// Put a measurement in, replacing the one of the same time.
    pub fn put(&mut self, sample: TrackSample) {
        match self.samples.binary_search_by_key(&sample.time, |s| s.time) {
            Ok(i) => self.samples[i] = sample,
            Err(i) => self.samples.insert(i, sample),
        }
    }

    /// The measurements with [`Tracker::smoothing`] applied: a Gaussian average over neighbouring
    /// frames, up to 8 frames wide (one deviation). It is mirrored through the end points, so the
    /// first and last measurements stay in place.
    pub fn smoothed(&self) -> Tracker {
        let mut out = self.clone();
        let sigma = self.smoothing.clamp(0.0, 100.0) / 100.0 * 8.0;
        let n = self.samples.len();
        if sigma < 0.05 || n < 3 {
            return out;
        }
        let reach = (sigma * 3.0).ceil() as i64;
        let last = n as i64 - 1;
        let get = |i: i64| -> [f64; 4] {
            let v = |i: i64| {
                let s = &self.samples[i.clamp(0, last) as usize];
                [s.center.x, s.center.y, s.scale, s.rotation]
            };
            let mirrored = |end: i64, i: i64| {
                let (e, m) = (v(end), v(2 * end - i));
                std::array::from_fn(|k| 2.0 * e[k] - m[k])
            };
            if i < 0 {
                mirrored(0, i)
            } else if i > last {
                mirrored(last, i)
            } else {
                v(i)
            }
        };
        for (i, s) in out.samples.iter_mut().enumerate() {
            let (mut sum, mut weight) = ([0.0; 4], 0.0);
            for d in -reach..=reach {
                let w = (-0.5 * (d as f64 / sigma).powi(2)).exp();
                let v = get(i as i64 + d);
                for k in 0..4 {
                    sum[k] += v[k] * w;
                }
                weight += w;
            }
            let [x, y, scale, rotation] = sum.map(|v| v / weight);
            s.center = Vec2::new(x, y);
            s.scale = scale.max(0.01);
            s.rotation = rotation;
        }
        out
    }

    /// Move the measurement at `time` to `center` by hand. The frames after it, up to the next one
    /// placed by hand, move by the same amount; those before it, back to the previous one placed by
    /// hand, take the correction in gradually.
    pub fn correct(&mut self, time: Tick, center: Vec2) {
        let was = self.place_at(time);
        let by = center - was.center;
        let prev = self.samples.iter().rev().find(|s| s.manual && s.time < time).or(self.samples.first()).map(|s| s.time).filter(|t| *t < time);
        let next = self.samples.iter().find(|s| s.manual && s.time > time).map(|s| s.time);
        for s in &mut self.samples {
            if s.time > time && next.is_none_or(|n| s.time < n) {
                s.center = s.center + by;
            } else if let Some(p) = prev
                && s.time > p
                && s.time < time
            {
                s.center = s.center + by * ((s.time - p).0 as f64 / (time - p).0 as f64);
            }
        }
        self.put(TrackSample { time, center, confidence: 1.0, manual: true, ..was });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracker(xs: &[f64]) -> Tracker {
        let samples = xs
            .iter()
            .enumerate()
            .map(|(i, x)| TrackSample { time: Tick(i as i64 * 10), center: Vec2::new(*x, 0.0), scale: 1.0, rotation: 0.0, confidence: 0.9, manual: false })
            .collect();
        Tracker {
            id: 1,
            name: "t".into(),
            center: Vec2::ZERO,
            size: Vec2::new(10.0, 10.0),
            ellipse: false,
            method: TrackMethod::Position,
            smoothing: 0.0,
            samples,
        }
    }

    #[test]
    fn a_correction_moves_what_follows_and_eases_in_what_came_before() {
        let mut t = tracker(&[0.0, 0.0, 0.0, 0.0, 0.0]);
        t.correct(Tick(20), Vec2::new(8.0, 0.0));
        let xs: Vec<f64> = t.samples.iter().map(|s| s.center.x).collect();
        assert_eq!(xs, [0.0, 4.0, 8.0, 8.0, 8.0]);
        // a second one later leaves the first where it was put
        t.correct(Tick(40), Vec2::new(0.0, 0.0));
        let xs: Vec<f64> = t.samples.iter().map(|s| s.center.x).collect();
        assert_eq!(xs, [0.0, 4.0, 8.0, 4.0, 0.0]);
    }

    #[test]
    fn smoothing_calms_a_tremble_and_keeps_a_steady_move_and_its_ends() {
        let mut shaky = tracker(&(0..40).map(|i| if i % 2 == 0 { 1.0 } else { -1.0 }).collect::<Vec<_>>());
        shaky.smoothing = 30.0;
        assert!(shaky.smoothed().samples[10..30].iter().all(|s| s.center.x.abs() < 0.2));
        let mut steady = tracker(&(0..40).map(|i| i as f64 * 3.0).collect::<Vec<_>>());
        steady.smoothing = 100.0;
        for (a, b) in steady.samples.iter().zip(&steady.smoothed().samples) {
            assert!((a.center.x - b.center.x).abs() < 1e-6);
        }
    }

    #[test]
    fn a_measurement_between_frames_is_between_them() {
        let t = tracker(&[0.0, 10.0]);
        assert_eq!(t.sample_at(Tick(5)).unwrap().center.x, 5.0);
        assert_eq!(t.sample_at(Tick(-5)).unwrap().center.x, 0.0);
        assert_eq!(t.sample_at(Tick(99)).unwrap().center.x, 10.0);
    }
}
