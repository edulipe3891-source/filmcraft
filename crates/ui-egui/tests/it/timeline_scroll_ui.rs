//! Headless UI tests of the Timeline's view: the frame requests of the continuous thumbnails and
//! the reveal of a playhead that a Home or End key leaves where it was.

use crate::support::{Drive, builder, demo_session, driver, f32x4, launch, start};
use serde_json::{Value, json};

driver!(Driver);

impl Driver {
    fn demo() -> Self {
        let (harness, tx) = launch(demo_session(), builder());
        start(Driver { harness, tx })
    }

    fn rect(&mut self, id: &str) -> [f32; 4] {
        f32x4(self.expect_rect(id))
    }

    /// (time at the left edge, zoom) of the view.
    fn view(&mut self) -> (f64, f64) {
        let v = &self.app().ui.timeline.time;
        (v.start.seconds(), v.points_per_second)
    }

    /// Put the view at `start` seconds and `pps` points a second, and let it settle.
    fn set_view(&mut self, start: f64, pps: f64) {
        let v = &mut self.app().ui.timeline.time;
        v.start = filmcraft_time::Tick::from_seconds_f64(start);
        v.points_per_second = pps;
        self.frames(3);
    }
}

fn none() -> Value {
    json!({})
}

/// Show Video Thumbnails ▸ Continuous asks for frames across each video clip, not only its head;
/// `ui.set` switches the mode (and Off) and refuses an unknown one.
#[test]
fn continuous_video_thumbnails_ask_for_frames_across_each_clip() {
    let mut d = Driver::demo();
    d.ok("ui.set", json!({"timeline": {"thumbnails": "head"}}));
    d.set_view(0.0, 50.0);
    d.frames(10);
    let head = d.app().frames.stats().request_misses;
    d.ok("ui.set", json!({"timeline": {"thumbnails": "continuous"}}));
    d.frames(3);
    let continuous = d.app().frames.stats().request_misses;
    assert!(continuous >= head + 5, "continuous thumbnails queued {} more frames", continuous - head);
    let tl = d.ok("ui.inspect", none())["ui"]["timeline"].clone();
    assert_eq!((tl["show_thumbnails"].clone(), tl["thumbnail_mode"].clone()), (json!(true), json!("Continuous")));
    d.ok("ui.set", json!({"timeline": {"thumbnails": "off"}}));
    assert!(!d.app().ui.timeline.show_thumbnails);
    let v = d.call("ui.set", json!({"timeline": {"thumbnails": "filmstrip"}}));
    assert_eq!(v["ok"], json!(false), "{v}");
    assert!(!d.app().ui.timeline.show_thumbnails);
}

/// The jump reveal of the view fires only when the playhead changed; Home or End with the
/// playhead already at the end point still reveals it, and later manual scrolling does not turn
/// into following.
#[test]
fn repeated_home_and_end_keys_reveal_a_playhead_already_at_the_endpoint() {
    let mut d = Driver::demo();
    let project = d.app().session.project.clone();
    let undo = d.app().session.history.undo.len();
    for (command, key, manual_scroll) in [("playhead.start", "Home", 5.0), ("playhead.end", "End", 0.0)] {
        d.exec(command, json!({}));
        d.frames(3);
        let playhead = d.app().session.playhead();
        d.set_view(manual_scroll, 400.0);
        assert_eq!(d.view().0, manual_scroll, "manual browsing is allowed while stopped");
        d.ok("ui.key", json!({"key": key}));
        d.frames(3);
        let (scroll, pps) = d.view();
        let x = (playhead.seconds() - scroll) * pps;
        let width = f64::from(d.rect("timeline.tracks")[2]);
        assert!((0.0..=width).contains(&x), "{key} reveals an unchanged playhead: x={x}, width={width}, scroll={scroll}");
        assert_eq!(d.app().session.playhead(), playhead);
        assert!(std::sync::Arc::ptr_eq(&project, &d.app().session.project));
        assert_eq!(d.app().session.history.undo.len(), undo);
        // An explicit navigation must not turn later manual browsing into continuous following.
        d.set_view(manual_scroll, 400.0);
        assert_eq!(d.view().0, manual_scroll);
    }
}

fn wheel(d: &mut Driver, target: &str, delta: egui::Vec2, modifiers: egui::Modifiers) {
    let [x, y, w, h] = d.rect(target);
    let pos = egui::pos2(x + w / 2., y + h / 2.);
    d.harness.input_mut().events.push(egui::Event::PointerMoved(pos));
    d.frames(1);
    d.harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers,
    });
    d.frames(5);
}

#[test]
fn shift_wheel_resizes_only_the_hovered_header_kind() {
    let mut d = Driver::demo();
    let heights = |d: &mut Driver| (d.app().ui.timeline.video_track_h, d.app().ui.timeline.audio_track_h);
    d.set_view(1., 160.);
    let original = heights(&mut d);
    let view = d.view();
    wheel(&mut d, "timeline.track.V1.target", egui::vec2(0., 40.), egui::Modifiers::SHIFT);
    assert_eq!(heights(&mut d), (original.0 + 12., original.1));
    wheel(&mut d, "timeline.track.A1.target", egui::vec2(-40., 0.), egui::Modifiers::SHIFT);
    assert_eq!(heights(&mut d), (original.0 + 12., original.1 - 12.));
    assert_eq!(d.view(), view);
    wheel(&mut d, "timeline.tracks", egui::vec2(0., -40.), egui::Modifiers::SHIFT);
    assert!(d.view().0 > view.0);
    assert_eq!(heights(&mut d), (original.0 + 12., original.1 - 12.));
}

#[test]
fn native_horizontal_wheel_scrolls_time_under_both_preferences() {
    let mut d = Driver::demo();
    for mode in ["vertical", "horizontal"] {
        d.app().session.prefs.timeline.mouse_scrolling = mode.into();
        d.set_view(2., 160.);
        wheel(&mut d, "timeline.tracks", egui::vec2(-40., 0.), egui::Modifiers::NONE);
        assert!(d.view().0 > 2., "{mode}");
        assert_eq!(d.view().1, 160.);
    }
}

#[test]
fn shift_wheel_is_scoped_to_the_native_timeline_window() {
    let mut d = Driver::demo();
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let input_events = events.clone();
    let opened = std::sync::Arc::new(std::sync::Mutex::new(None));
    let record = opened.clone();
    egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
        let size = viewport.builder.inner_size.unwrap_or(egui::vec2(900., 600.));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let info = egui::ViewportInfo { inner_rect: Some(screen), focused: Some(true), ..Default::default() };
        let id = viewport.ids.this;
        *record.lock().unwrap() = Some((id, info.clone()));
        let input = egui::RawInput {
            viewport_id: id,
            viewports: std::iter::once((id, info)).collect(),
            screen_rect: Some(screen),
            events: std::mem::take(&mut *input_events.lock().unwrap()),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| (viewport.viewport_ui_cb)(ui)).textures_delta.clear();
    });
    d.harness.ctx.set_embed_viewports(false);
    d.harness.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().outer_rect =
        Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600., 1000.)));
    d.ok("ui.menu.invoke", json!({"id":"window.floatPanel","params":{"panel":"Timeline","rect":[0,0,900,600]}}));
    d.frames(4);
    let (id, info) = opened.lock().unwrap().clone().expect("native window opened");
    d.harness.input_mut().viewports.insert(id, info);
    d.set_view(2., 160.);
    let row = d.app().tl.rows.iter().find(|r| r.kind == craft::timeline::TrackKind::Video && r.visible.is_positive()).unwrap();
    let pos = egui::pos2(row.lane_left - 10., row.visible.center().y);
    let before = d.app().ui.timeline.video_track_h;
    let view = d.view();
    let turn = [
        egui::Event::PointerMoved(pos),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., 40.),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::SHIFT,
        },
    ];
    d.harness.input_mut().events.extend(turn.clone());
    d.frames(2);
    assert_eq!(d.app().ui.timeline.video_track_h, before);
    events.lock().unwrap().extend(turn);
    d.frames(3);
    assert_eq!(d.app().ui.timeline.video_track_h, before + 12.);
    assert_eq!(d.view(), view);
}

/// Over the ruler the plain wheel moves in time as over the tracks; Alt+wheel still zooms, and so does the plain wheel
/// when it is set to scroll the tracks.
#[test]
fn the_plain_wheel_over_the_ruler_moves_without_zooming() {
    let mut d = Driver::demo();
    let down = egui::vec2(0., -40.);
    let mut moved = Vec::new();
    for target in ["timeline.tracks", "timeline.ruler"] {
        d.app().session.prefs.timeline.mouse_scrolling = "horizontal".into();
        d.set_view(2., 160.);
        wheel(&mut d, target, down, egui::Modifiers::NONE);
        d.frames(20);
        assert_eq!(d.view().1, 160., "{target}");
        moved.push(d.view().0);
    }
    assert!(moved[0] > 2. && moved[0] == moved[1], "{moved:?}");
    wheel(&mut d, "timeline.ruler", down, egui::Modifiers::ALT);
    assert!(d.view().1 < 160., "Alt+wheel zooms");
    d.app().session.prefs.timeline.mouse_scrolling = "vertical".into();
    d.set_view(2., 160.);
    wheel(&mut d, "timeline.ruler", down, egui::Modifiers::NONE);
    assert!(d.view().1 < 160.);
}

/// Zoomed far in, the zoom bar's thumb is at its shortest: held anywhere it moves the view and never zooms or jumps.
#[test]
fn the_shortest_zoom_bar_thumb_moves_wherever_it_is_held() {
    let mut d = Driver::demo();
    // Check the minimum against a still tighter zoom, independently of the size of the grips.
    d.set_view(200., 800.);
    d.frames(30);
    let [_, _, min_width, height] = d.rect("timeline.zoomBar");
    let held = |d: &mut Driver, share: f32, by: f32| {
        d.set_view(200., 400.);
        d.frames(30);
        let [x, y, w, h] = d.rect("timeline.zoomBar");
        assert_eq!((w, h), (min_width, height), "the thumb is already at its minimum size");
        let from = egui::pos2(x + w * share, y + h / 2.);
        d.ok("ui.drag", json!({"from": {"x": from.x, "y": from.y}, "to": {"x": from.x + by, "y": from.y}, "steps": 8}));
        d.frames(4);
        d.view()
    };
    let there = held(&mut d, 0.5, 60.);
    assert!(there.0 > 220., "{there:?}");
    // the first and last are beside the thumb, which is small to hit
    for share in [-0.6, 0.03, 0.2, 0.35, 0.65, 0.8, 0.97, 1.6] {
        let here = held(&mut d, share, 60.);
        assert!((here.0 - there.0).abs() < 0.001 && here.1 == there.1, "held at {share}: {here:?}, not {there:?}");
    }
    assert!(held(&mut d, 0.9, -60.).0 < 180.);
    // A longer thumb keeps its zoom handles.
    d.set_view(0., 5.);
    d.frames(30);
    let [x, y, w, h] = d.rect("timeline.zoomBar");
    assert!(w > 80., "{w}");
    d.ok("ui.drag", json!({"from": {"x": x + w - 4., "y": y + h / 2.}, "to": {"x": x + w + 60., "y": y + h / 2.}, "steps": 8}));
    d.frames(30);
    assert!(d.view().1 < 5.);
}

/// A drag with the wheel button only moves the Timeline, wherever it starts: on a clip, a cut, the line between two
/// tracks, the divider, the ruler or a header. It changes no height, no zoom and no clip.
#[test]
fn a_drag_with_the_wheel_button_moves_the_timeline_from_anywhere() {
    let mut d = Driver::demo();
    let project = d.app().session.project.clone();
    d.set_view(4., 60.);
    let (v1, a1, ruler) = (d.rect("timeline.track.V1"), d.rect("timeline.track.A1"), d.rect("timeline.ruler"));
    let lane = d.rect("timeline.tracks")[0];
    let edge = d.app().session.active_sequence().unwrap().video_tracks[0].items[1].start.seconds();
    let cut = lane + ((edge - 4.) * 60.) as f32;
    let x = lane + 300.;
    let shape = |d: &mut Driver| {
        let t = &d.app().ui.timeline;
        (t.video_track_h, t.audio_track_h, t.split, t.header_w, t.time.points_per_second)
    };
    let before = shape(&mut d);
    let mut places = vec![("clip", x, v1[1] + 20.), ("cut", cut, v1[1] + 20.), ("ruler", x, ruler[1] + 40.), ("header", lane - 20., v1[1] + 20.)];
    places.extend([-3., -1., 0., 1.].map(|by| ("line above V1", x, v1[1] + by)));
    places.extend([-3., 0., 2.].map(|by| ("line below V1", x, v1[1] + v1[3] + by)));
    places.extend([-2., 0., 2.].map(|by| ("line above A1", x, a1[1] + by)));
    places.extend([-2., 0.].map(|by| ("line below A1", lane - 20., a1[1] + a1[3] + by)));
    for (place, x, y) in places {
        d.set_view(4., 60.);
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Middle, pressed, modifiers: egui::Modifiers::NONE };
        let from = egui::pos2(x, y);
        d.harness.input_mut().events.push(egui::Event::PointerMoved(from));
        d.frames(1);
        d.harness.input_mut().events.push(button(from, true));
        d.frames(1);
        for step in 1..=6 {
            d.harness.input_mut().events.push(egui::Event::PointerMoved(from - egui::vec2(10. * step as f32, 0.)));
            d.frames(1);
        }
        d.harness.input_mut().events.push(button(from - egui::vec2(60., 0.), false));
        d.frames(3);
        assert!((d.view().0 - 5.).abs() < 0.001, "{place} at {x},{y}: 60 points are a second, {:?}", d.view());
        assert_eq!(shape(&mut d), before, "{place} at {x},{y}");
        let start = d.view();
        d.harness.input_mut().events.push(egui::Event::PointerMoved(from));
        d.frames(2);
        assert_eq!(d.view(), start, "{place}: it ends with the button");
    }
    assert!(std::sync::Arc::ptr_eq(&project, &d.app().session.project), "no clip changed");
}
