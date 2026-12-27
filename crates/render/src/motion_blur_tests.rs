use super::*;
use crate::{SourceMap, render_sequence};
use filmcraft_media::generators::GeneratorSource;
use filmcraft_media::{Generator, MediaSource as _, SharedSource};
use filmcraft_project::{ItemId, ItemKind, Keyframe, Label, MediaClip, MediaRef, ParamValue, SequenceSettings, TrackKind};
use filmcraft_time::{FrameRate, TICKS_PER_SECOND, TimeRange};

/// A white 20 px square crossing a 320 x 180 frame from left to right in a second.
fn crossing(blurred: bool) -> (Project, ItemId, SourceMap) {
    let (mut p, mut map) = (Project::new("b"), SourceMap::default());
    let g = GeneratorSource::new(Generator::ColorMatte { color: [1.0; 4] }, 20, 20, FrameRate::FPS_24, Tick(10 * TICKS_PER_SECOND));
    let info = g.info().clone();
    let media = MediaClip {
        media: MediaRef::Generator(g.generator.clone()),
        info,
        interpret: Default::default(),
        mark_in: None,
        mark_out: None,
        markers: vec![],
        offline: false,
        proxy: None,
        proxy_made_from: None,
        identity: None,
        last_read: None,
    };
    let id = p.add_item("m", Label::Iris, ItemKind::Media(Box::new(media)), None);
    map.0.insert(id, std::sync::Arc::new(g) as SharedSource);
    let seq = p.new_sequence("s", SequenceSettings { width: 320, height: 180, frame_rate: FrameRate::FPS_24, ..Default::default() }, 1, 0, None);
    let r = FrameRate::FPS_24;
    let mut it = p.make_track_item(id, TrackKind::Video, Tick::ZERO, TimeRange::new(Tick::ZERO, r.tick_of(48)), r).unwrap();
    let pos = it.effect_mut("motion").unwrap().params.get_mut("position").unwrap();
    for (t, x) in [(0, 20.0), (24, 300.0)] {
        pos.keyframes.push(Keyframe::new(r.tick_of(t), ParamValue::Vec2(Vec2::new(x, 90.0))));
    }
    if blurred {
        it.effects.push(filmcraft_project::find_effect(ID).unwrap().instance());
    }
    p.sequence_mut(seq).unwrap().video_tracks[0].items.push(it);
    (p, seq, map)
}

fn light(img: &Image) -> (f32, usize) {
    (img.px.iter().skip(3).step_by(4).sum(), (0..img.w).filter(|x| img.get(*x, 90)[3] > 0.01).count())
}

fn set(p: &mut Project, seq: ItemId, id: &str, v: f64) {
    let e = p.sequence_mut(seq).unwrap().video_tracks[0].items[0].effect_mut(ID).unwrap();
    e.params.get_mut(id).unwrap().value = ParamValue::Float(v);
}

#[test]
fn a_moving_clip_smears_along_its_path_and_keeps_its_light() {
    let at = FrameRate::FPS_24.tick_of(12);
    let best = RenderOptions { final_quality: true, ..Default::default() };
    let (p, seq, map) = crossing(false);
    let sharp = light(&render_sequence(&p, seq, at, best, &map));
    let (mut p, seq, map) = crossing(true);
    let half = light(&render_sequence(&p, seq, at, best, &map));
    assert!(half.1 > sharp.1 + 3, "{half:?} wider than {sharp:?}");
    assert!((half.0 - sharp.0).abs() < sharp.0 * 0.02, "the same light, spread out: {half:?} {sharp:?}");
    set(&mut p, seq, "shutter_angle", 360.0);
    let full = light(&render_sequence(&p, seq, at, best, &map));
    assert!(full.1 > half.1 + 3, "a longer shutter leaves a longer trail");
    set(&mut p, seq, "amount", 0.0);
    assert_eq!(light(&render_sequence(&p, seq, at, best, &map)), sharp, "no amount, no blur");
}

#[test]
fn a_still_clip_is_drawn_once_and_the_preview_takes_fewer_samples() {
    let (mut p, seq, _) = crossing(true);
    let ask = |p: &Project, frame: i64, final_quality: bool| {
        let q = p.sequence(seq).unwrap();
        let opts = RenderOptions { final_quality, ..Default::default() };
        times(p, q, &q.video_tracks[0].items[0], FrameRate::FPS_24.tick_of(frame), opts, false).map(|t| t.len())
    };
    assert_eq!(ask(&p, 36, true), None, "past the last keyframe nothing moves");
    set(&mut p, seq, "shutter_angle", 720.0);
    assert!(ask(&p, 12, true) > ask(&p, 12, false), "export {:?}, preview {:?}", ask(&p, 12, true), ask(&p, 12, false));
}

#[test]
fn damaged_settings_neither_panic_nor_ask_for_endless_samples() {
    let (mut p, seq, map) = crossing(true);
    for v in [f64::NAN, f64::INFINITY, -1e300, 1e300] {
        for id in ["amount", "shutter_angle", "samples", "preview_samples"] {
            set(&mut p, seq, id, v);
        }
        let img = render_sequence(&p, seq, FrameRate::FPS_24.tick_of(12), RenderOptions { scale: 0.25, ..Default::default() }, &map);
        assert!(img.px.iter().all(|v| v.is_finite()));
    }
}
