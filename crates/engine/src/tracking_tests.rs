use filmcraft_geom::Vec2;
use filmcraft_project::{ClipId, ParamValue};
use filmcraft_time::{FrameRate, Tick};
use serde_json::{Value, json};

use crate::Session;
use crate::masks_tests::{tracking_session, truth};

const RATE: FrameRate = FrameRate::FPS_24;

/// A textured disc that moves, grows and turns by a known amount in each of 48 frames, a tracker on
/// it at frame `at`, and a copy of the clip above it to link.
fn scene(at: i64) -> (Session, ClipId, ClipId) {
    let (mut s, clip) = tracking_session();
    let seq = s.state.active_sequence.unwrap();
    let p = std::sync::Arc::make_mut(&mut s.project);
    let q = p.sequence_mut(seq).unwrap();
    let mut over = q.video_tracks[0].items[0].clone();
    over.id = ClipId(900_000);
    let mut track = q.video_tracks[0].clone();
    track.items = vec![over];
    track.id = filmcraft_project::TrackId(900_001);
    q.video_tracks.push(track);
    s.set_playhead(RATE.tick_of(at));
    let c = truth(at as f64).apply(Vec2::ZERO);
    s.execute("tracking.add", json!({"clip": clip.0, "center": [c.x, c.y], "size": [80, 80]})).unwrap();
    (s, clip, ClipId(900_000))
}

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, p.clone()).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn samples(s: &Session) -> Vec<filmcraft_project::TrackSample> {
    s.active_sequence().unwrap().video_tracks[0].items[0].trackers[0].samples.clone()
}

#[test]
fn it_measures_place_size_and_turn_both_ways_and_is_sure() {
    let (mut s, ..) = scene(10);
    run(&mut s, "tracking.start", json!({"wait": true, "frames": 14}));
    run(&mut s, "tracking.start", json!({"wait": true, "direction": "backward", "frames": 8}));
    let got = samples(&s);
    assert_eq!(got.len(), 23);
    assert_eq!(s.tracking_notes, [(s.state.selected_tracker.unwrap(), crate::tracking::Outcome::Tracked(8))]);
    let (base, mut worst) = (truth(10.0), (0.0f64, 0.0f64, 0.0f64));
    for g in &got {
        let t = truth(RATE.frame_at(g.time) as f64);
        worst.0 = worst.0.max((g.center - t.apply(Vec2::ZERO)).length());
        worst.1 = worst.1.max((g.scale - (t.determinant() / base.determinant()).sqrt()).abs());
        worst.2 = worst.2.max((g.rotation - (t.b.atan2(t.a) - base.b.atan2(base.a)).to_degrees()).abs());
        assert!(g.confidence > 0.7, "{g:?}");
    }
    assert!(worst.0 < 1.5 && worst.1 < 0.02 && worst.2 < 1.0, "place, size, turn off by {worst:?}");
    // each run is one step
    s.undo();
    assert_eq!(samples(&s).len(), 15);
    s.undo();
    assert!(samples(&s).is_empty());
}

/// The clip above becomes an image, as wide as the sequence.
fn make_image(s: &mut Session, over: ClipId) {
    let seq = s.state.active_sequence.unwrap();
    let p = std::sync::Arc::make_mut(&mut s.project);
    let item = p.sequence(seq).unwrap().find_item(over).unwrap().1.item;
    let mut media = p.item(item).unwrap().as_media().unwrap().clone();
    media.info.kind = filmcraft_media::MediaKind::Still;
    let still = p.add_item("image", filmcraft_project::Label::Iris, filmcraft_project::ItemKind::Media(Box::new(media)), None);
    p.sequence_mut(seq).unwrap().find_item_mut(over).unwrap().1.item = still;
}

#[test]
fn a_new_region_goes_on_the_video_under_a_selected_image() {
    let (mut s, clip, over) = scene(4);
    make_image(&mut s, over);
    s.state.selected_tracker = None;
    s.state.selection = vec![over];
    let c = truth(4.0).apply(Vec2::ZERO);
    let r = run(&mut s, "tracking.add", json!({"space": "sequence", "center": [c.x, c.y], "size": [80, 80]}));
    assert_eq!(r["clip"], clip.0);
    run(&mut s, "tracking.start", json!({"wait": true, "frames": 10}));
    run(&mut s, "tracking.apply", json!({"target": over.0}));
    // the image itself is refused, also a tracker an older version left on it
    s.execute("tracking.add", json!({"clip": over.0})).unwrap_err();
    let seq = s.state.active_sequence.unwrap();
    let q = std::sync::Arc::make_mut(&mut s.project).sequence_mut(seq).unwrap();
    let old = q.find_item(clip).unwrap().1.trackers.clone();
    q.find_item_mut(over).unwrap().1.trackers = old;
    s.execute("tracking.start", json!({"clip": over.0, "tracker": 1, "wait": true})).unwrap_err();
    // where there is no video, nothing is added
    s.execute("tracking.add", json!({"space": "sequence", "center": [-50, 10]})).unwrap_err();
}

#[test]
fn a_region_on_a_scaled_clip_is_placed_where_it_was_drawn() {
    let (mut s, clip, over) = scene(4);
    make_image(&mut s, over);
    run(&mut s, "effects.setParam", json!({"clip": clip.0, "effect": "motion", "param": "scale", "value": 200}));
    let r = run(&mut s, "tracking.add", json!({"space": "sequence", "center": [100, 60], "size": [80, 40]}));
    let list = run(&mut s, "tracking.list", json!({"clip": clip.0}));
    let t = list["trackers"].as_array().unwrap().iter().find(|t| t["tracker"] == r["tracker"]).unwrap().clone();
    assert_eq!(t["size"], json!([40.0, 20.0]));
    let c = Vec2::new(t["center"][0].as_f64().unwrap(), t["center"][1].as_f64().unwrap());
    let back = crate::tracking::clip_matrix(&s, clip, RATE.tick_of(4)).unwrap().apply(c);
    assert!((back - Vec2::new(100.0, 60.0)).length() < 1e-6, "{back:?}");
}

#[test]
fn a_linked_clip_keeps_its_distance_to_the_object() {
    let (mut s, _, over) = scene(4);
    run(&mut s, "tracking.start", json!({"wait": true, "frames": 30}));
    let r = run(&mut s, "tracking.apply", json!({"target": over.0}));
    let keys = r["keyframes"].as_u64().unwrap();
    assert!((2..31).contains(&keys), "straight parts take few keyframes: {r}");
    let place = |s: &Session, n: i64| {
        let (_, it) = s.active_sequence().unwrap().find_item(over).unwrap();
        it.effect("motion").unwrap().vec2_at("position", it.effect_time_at(RATE.tick_of(n)))
    };
    let from = place(&s, 4);
    for n in [4, 9, 17, 26, 34] {
        let object = truth(n as f64).apply(Vec2::ZERO) - truth(4.0).apply(Vec2::ZERO);
        assert!((place(&s, n) - from - object).length() < 2.0, "frame {n}");
    }
    // with size and turn too, a point of the clip stays on the same point of the object
    s.undo();
    run(&mut s, "tracking.apply", json!({"target": over.0, "scale": true, "rotation": true}));
    let m = |s: &Session, n: i64| crate::tracking::clip_matrix(s, over, RATE.tick_of(n)).unwrap();
    let pin = truth(4.0).apply(Vec2::new(30.0, -10.0));
    let on_clip = m(&s, 4).inverse().unwrap().apply(pin);
    for n in [12, 22, 34] {
        let off = (m(&s, n).apply(on_clip) - truth(n as f64).apply(Vec2::new(30.0, -10.0))).length();
        assert!(off < 2.0, "frame {n}: {off}");
    }
}

#[test]
fn censoring_covers_the_object_in_every_frame() {
    let (mut s, clip, _) = scene(4);
    s.execute("tracking.censor", json!({})).unwrap_err();
    run(&mut s, "tracking.start", json!({"wait": true, "frames": 30}));
    let r = run(&mut s, "tracking.censor", json!({"style": "mosaic"}));
    let (_, it) = s.active_sequence().unwrap().find_item(clip).unwrap();
    let mask = &it.effects[r["effect"].as_u64().unwrap() as usize].masks[0];
    for n in [4, 15, 34] {
        let c = mask.path_at(it.effect_time_at(RATE.tick_of(n))).centroid();
        assert!((c - truth(n as f64).apply(Vec2::ZERO)).length() < 2.0, "frame {n}");
    }
}

#[test]
fn something_in_front_is_never_followed_instead_of_the_object() {
    // for a moment: it goes on past it, and says which frames it could not see
    let (mut s, ..) = scene(0);
    crate::masks_tests::COVERED.set(10..13);
    run(&mut s, "tracking.start", json!({"wait": true, "frames": 30}));
    let got = samples(&s);
    assert_eq!(got.len(), 31);
    for g in &got {
        let n = RATE.frame_at(g.time);
        let off = (g.center - truth(n as f64).apply(Vec2::ZERO)).length();
        assert!(off < 2.0, "frame {n}: {off}, {g:?}");
        assert_eq!((10..13).contains(&n), g.confidence < 0.25, "frame {n}: {}", g.confidence);
    }
    // for good: it stops, with nothing written past the last frame it was seen in
    s.undo();
    crate::masks_tests::COVERED.set(15..48);
    run(&mut s, "tracking.start", json!({"wait": true}));
    crate::masks_tests::COVERED.set(0..0);
    assert_eq!(samples(&s).len(), 15);
    assert!(matches!(s.tracking_notes[0].1, crate::tracking::Outcome::Lost(14, _)), "{:?}", s.tracking_notes);
}

#[test]
fn a_run_can_be_stopped_continued_and_taken_back() {
    let (mut s, ..) = scene(0);
    run(&mut s, "tracking.start", json!({"wait": true, "frames": 5}));
    run(&mut s, "tracking.start", json!({"wait": true, "from": "last", "frames": 5}));
    assert_eq!(samples(&s).len(), 11);
    run(&mut s, "tracking.start", json!({"from": "last"}));
    s.execute("tracking.start", json!({})).unwrap_err();
    // let it write something, then take that run back alone
    let t0 = std::time::Instant::now();
    while samples(&s).len() < 13 && !s.tracking_jobs.is_empty() && t0.elapsed().as_secs() < 60 {
        s.poll_persistence();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(samples(&s).len() > 11);
    if !s.tracking_jobs.is_empty() {
        run(&mut s, "tracking.stop", json!({"discard": true}));
        assert_eq!(samples(&s).len(), 11);
        assert!(s.tracking_jobs.is_empty());
    }
}

#[test]
fn a_correction_is_kept_and_unreadable_requests_change_nothing() {
    let (mut s, clip, _) = scene(0);
    run(&mut s, "tracking.start", json!({"wait": true, "frames": 20}));
    s.set_playhead(RATE.tick_of(10));
    let was = samples(&s);
    run(&mut s, "tracking.correct", json!({"center": [200, 100]}));
    let now = samples(&s);
    assert_eq!(now[10].center, Vec2::new(200.0, 100.0));
    assert!(now[10].manual && now[0] == was[0] && now[20].center != was[20].center);
    let before = s.project.clone();
    for (id, p) in [
        ("tracking.set", json!({"center": [1, 1]})),
        ("tracking.set", json!({"size": [0, 5]})),
        ("tracking.set", json!({"smoothing": 101})),
        ("tracking.correct", json!({"center": "x"})),
        ("tracking.start", json!({"direction": "up"})),
        ("tracking.start", json!({"tracker": 77})),
        ("tracking.apply", json!({"target": clip.0})),
        ("tracking.apply", json!({"target": 12345})),
        ("tracking.apply", json!({"target": clip.0, "effect": 0, "mask": 9})),
        ("tracking.censor", json!({"style": "x"})),
    ] {
        assert!(s.execute(id, p.clone()).is_err(), "{id} {p}");
    }
    assert!(std::sync::Arc::ptr_eq(&before, &s.project));
}

#[test]
fn trackers_are_saved_with_the_project_and_follow_a_cut() {
    let (mut s, clip, _) = scene(0);
    run(&mut s, "tracking.start", json!({"wait": true, "frames": 6}));
    let text = serde_json::to_string(&*s.project).unwrap();
    let back: filmcraft_project::Project = serde_json::from_str(&text).unwrap();
    assert_eq!(back, *s.project);
    let (_, it) = s.active_sequence().unwrap().find_item(clip).unwrap();
    assert!(matches!(it.effect("motion").unwrap().param("position").unwrap().value, ParamValue::Vec2(_)));
    // a tracker reads the same frame of the picture wherever the clip is moved to
    let sel = s.state.selected_tracker.unwrap();
    let was = crate::tracking::place(&s, sel, RATE.tick_of(5)).unwrap();
    let seq = s.state.active_sequence.unwrap();
    std::sync::Arc::make_mut(&mut s.project).sequence_mut(seq).unwrap().find_item_mut(clip).unwrap().1.start = Tick(RATE.tick_of(20).0);
    assert_eq!(crate::tracking::place(&s, sel, RATE.tick_of(25)).unwrap(), was);
}

/// A still object behind a passing cover, with its exact twin beside it: it is found again where it was.
#[test]
fn a_covered_object_is_not_taken_for_its_twin() {
    use crate::masks_tests::{COVERED, TWINS};
    let (mut s, ..) = scene(0);
    TWINS.set(true);
    COVERED.set(8..16);
    let tracker = s.state.selected_tracker.unwrap();
    run(&mut s, "tracking.set", json!({"tracker": tracker.tracker, "center": [90, 120], "size": [60, 60]}));
    run(&mut s, "tracking.start", json!({"wait": true, "frames": 40}));
    COVERED.set(0..0);
    TWINS.set(false);
    let got = samples(&s);
    assert_eq!(got.len(), 41, "{:?}", s.tracking_notes);
    for g in &got {
        assert!((g.center - Vec2::new(90.0, 120.0)).length() < 14.0, "{g:?}");
    }
}
