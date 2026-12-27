use super::*;
use filmcraft_time::Tick;

/// The demo project with two Scale and three Position keyframes on its first clip.
fn animated_session() -> (Session, ClipId) {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let clip = s.active_sequence().unwrap().video_tracks[0].items[0].id;
    s.execute("timeline.select", json!({"clips": [clip.0]})).unwrap();
    for (secs, scale) in [(0.5, 50.0), (1.5, 120.0)] {
        s.execute("playhead.set", json!({"seconds": secs})).unwrap();
        s.execute("effects.setParam", json!({"clip": clip.0, "effect": "motion", "param": "scale", "value": scale, "keyframe": true})).unwrap();
    }
    for (secs, at) in [(0.5, [300, 300]), (1.0, [900, 700]), (1.5, [1500, 300])] {
        s.execute("playhead.set", json!({"seconds": secs})).unwrap();
        s.execute("effects.setParam", json!({"clip": clip.0, "effect": "motion", "param": "position", "value": at, "keyframe": true})).unwrap();
    }
    (s, clip)
}

fn param(s: &Session, clip: ClipId, id: &str) -> Param {
    s.active_sequence().unwrap().find_item(clip).unwrap().1.effect("motion").unwrap().param(id).unwrap().clone()
}

#[test]
fn applying_a_curve_shapes_every_animation_of_the_selection_in_one_undo_step() {
    let (mut s, clip) = animated_session();
    let (before, steps) = (s.project.clone(), s.history.undo.len());
    let r = s.execute("motion.apply", json!({"preset": "Elastic", "intensity": 0.8})).unwrap();
    assert_eq!(r["keyframes"], 5);
    let scale = param(&s, clip, "scale");
    assert_eq!(scale.keyframes[0].curve.as_ref().unwrap().intensity, 0.8);
    let (a, b) = (scale.keyframes[0].time, scale.keyframes[1].time);
    let top = (0..200).map(|i| scale.f64_at(a + Tick((b - a).0 * i / 200))).fold(0.0, f64::max);
    assert!(top > 121.0, "it swings past 120: {top}");
    assert_eq!(s.history.undo.len(), steps + 1);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(serde_json::to_value(&s.project).unwrap(), serde_json::to_value(before).unwrap());
}

#[test]
fn a_curve_can_go_on_chosen_keyframes_and_be_copied_to_others() {
    let (mut s, clip) = animated_session();
    let effect = s.active_sequence().unwrap().find_item(clip).unwrap().1.effects.iter().position(|e| e.effect == "motion").unwrap();
    let key = |id: &str, i: usize| json!([{"clip": clip.0, "effect": effect, "param": id, "time": param(&s, clip, id).keyframes[i].time.0}]);
    let (first, other) = (key("position", 0), key("scale", 0));
    s.execute("motion.apply", json!({"preset": "Bounce", "keyframes": first})).unwrap();
    assert!(param(&s, clip, "position").keyframes[1].curve.is_none() && param(&s, clip, "scale").keyframes[0].curve.is_none());
    s.execute("motion.copyCurve", json!({"keyframes": first})).unwrap();
    s.execute("motion.pasteCurve", json!({"keyframes": other})).unwrap();
    assert_eq!(param(&s, clip, "scale").keyframes[0].curve.as_ref().unwrap().name, "Bounce");
    // a plain interpolation takes the curve off again
    s.execute("effects.setInterpolation", json!({"keyframes": first, "interpolation": "linear"})).unwrap();
    assert!(param(&s, clip, "position").keyframes[0].curve.is_none());
}

#[test]
fn paths_bend_and_straighten_without_moving_the_keyframes() {
    let (mut s, clip) = animated_session();
    let straight = param(&s, clip, "position");
    let t = straight.keyframes[0].time + Tick((straight.keyframes[1].time - straight.keyframes[0].time).0 / 2);
    for mode in ["smooth", "arc"] {
        s.execute("motion.setPath", json!({"mode": mode})).unwrap();
        let bent = param(&s, clip, "position");
        assert!((bent.vec2_at(t) - straight.vec2_at(t)).length() > 10.0, "{mode}");
        assert!(bent.keyframes.iter().zip(&straight.keyframes).all(|(a, b)| a.value == b.value && a.time == b.time));
    }
    s.execute("motion.setPath", json!({"mode": "straight"})).unwrap();
    assert_eq!(param(&s, clip, "position"), straight);
}

#[test]
fn new_keyframes_take_the_users_curve_and_an_asked_for_interpolation_wins() {
    let (mut s, clip) = animated_session();
    assert!(param(&s, clip, "scale").keyframes[0].curve.is_none(), "a session without a data folder stays stock");
    let dir = tempfile::tempdir().unwrap();
    s.motion.set_dir(dir.path());
    let add = |s: &mut Session, id: &str, extra: Value| {
        let mut p = json!({"clip": clip.0, "effect": "motion", "param": id, "value": 10.0, "keyframe": true});
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        s.execute("effects.setParam", p).unwrap();
        param(s, clip, id).keyframes[0].clone()
    };
    assert_eq!(add(&mut s, "rotation", json!({})).curve.unwrap().name, "Smooth");
    let hold = add(&mut s, "scale_width", json!({"interp": "hold"}));
    assert_eq!((hold.interp, hold.curve), (Interpolation::Hold, None));
    s.execute("motion.setDefault", json!({"name": "Overshoot"})).unwrap();
    let mut again = MotionLibrary::default();
    again.set_dir(dir.path());
    assert_eq!(again.for_new_keyframes().unwrap().name, "Overshoot", "it is remembered");
}

#[test]
fn saved_curves_travel_through_a_file_and_never_replace_the_users() {
    let mut s = Session::default();
    let dir = tempfile::tempdir().unwrap();
    s.motion.set_dir(dir.path());
    assert!(s.execute("motion.saveCurve", json!({"name": "smooth", "preset": "Sine"})).is_err(), "built-in names are taken");
    s.execute("motion.saveCurve", json!({"name": "Mine", "curve": {"shape": {"bezier": [0.2, -0.4, 0.1, 1.3]}}})).unwrap();
    let file = dir.path().join("out.json");
    s.execute("motion.exportCurves", json!({"path": file})).unwrap();
    let r = s.execute("motion.importCurves", json!({"path": file})).unwrap();
    assert_eq!(r["imported"], json!(["Mine 2"]));
    assert_eq!(s.motion.user[0].shape, s.motion.user[1].shape);
    std::fs::write(&file, b"{\"format\":\"other\"}").unwrap();
    assert!(s.execute("motion.importCurves", json!({"path": file})).is_err());
}

#[test]
fn an_unreadable_library_is_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE), b"damaged").unwrap();
    let mut s = Session::default();
    s.motion.set_dir(dir.path());
    assert!(s.execute("motion.favorite", json!({"name": "Bounce"})).is_err());
    assert!(s.motion.favorites.is_empty());
    assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), b"damaged");
}
