//! Headless UI tests of box (marquee) selection in the Timeline: Alt leaves linked partners out,
//! Escape gives back the selection the box replaced, and the box picks captions with clips.

use crate::support::{Drive, builder, demo_session, driver, egui_rect, launch, start};
use filmcraft_project::ClipId;
use serde_json::{Value, json};

driver! {
    Driver {
        modifiers: egui::Modifiers,
    }
}

impl Driver {
    fn demo() -> Self {
        let (harness, tx) = launch(demo_session(), builder());
        start(Driver { harness, tx, modifiers: egui::Modifiers::NONE })
    }

    fn rect(&mut self, id: &str) -> egui::Rect {
        egui_rect(self.expect_rect(id))
    }

    fn send(&mut self, e: egui::Event) {
        let modifiers = self.modifiers;
        self.harness.input_mut().events.extend([egui::Event::ModifiersChanged(modifiers), e]);
        self.frames(1);
    }

    fn button(&mut self, pos: egui::Pos2, pressed: bool) {
        let modifiers = self.modifiers;
        self.send(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers });
    }

    /// Move the pointer to `to` in small steps, a frame each.
    fn move_to(&mut self, from: egui::Pos2, to: egui::Pos2) {
        for k in 1..=8 {
            self.send(egui::Event::PointerMoved(from.lerp(to, k as f32 / 8.0)));
        }
    }

    fn selected(&self, clip: u64) -> bool {
        self.harness.state().session.state.selection.contains(&ClipId(clip))
    }

    /// The last two clips of Video 1, and a point on Video 1 just past the end of the sequence.
    fn setup(&mut self) -> (u64, u64, egui::Rect, egui::Rect, egui::Pos2) {
        self.ok("ui.set", json!({"focused": "Timeline"}));
        let seq = self.exec("sequence.inspect", json!({}));
        let items = seq["video"][0]["items"].as_array().unwrap().clone();
        let id = |i: &Value| i["clip"].as_u64().unwrap();
        let (a, b) = (id(&items[items.len() - 2]), id(&items[items.len() - 1]));
        let (ra, rb) = (self.rect(&format!("timeline.clip.{a}")), self.rect(&format!("timeline.clip.{b}")));
        let start = egui::pos2(rb.max.x + 12.0, rb.center().y);
        assert_eq!(self.ok("ui.timeline.hit", json!({"x": start.x, "y": start.y}))["hit"], "empty", "the drag starts on empty space");
        (a, b, ra, rb, start)
    }
}

#[test]
fn alt_box_selects_only_video_and_delete_keeps_linked_audio() {
    let mut d = Driver::demo();
    let (_, video, _, rv, start) = d.setup();
    let audio = {
        let seq = d.harness.state().session.active_sequence().unwrap();
        let link = seq.find_item(ClipId(video)).unwrap().1.link;
        seq.audio_tracks.iter().flat_map(|tr| &tr.items).find(|clip| clip.link == link).unwrap().id.0
    };
    d.exec("timeline.select", json!({"clips": []}));
    d.modifiers = egui::Modifiers::ALT;
    d.send(egui::Event::PointerMoved(start));
    d.button(start, true);
    let over = egui::pos2(rv.center().x, start.y + 2.0);
    d.move_to(start, over);
    assert!(d.selected(video));
    assert!(!d.selected(audio), "Alt excludes the linked audio during the drag");
    d.button(over, false);
    d.modifiers = egui::Modifiers::NONE;
    d.frames(2);
    assert!(d.selected(video) && !d.selected(audio), "release preserves the individual selection");
    d.exec("edit.clear", json!({}));
    let seq = d.harness.state().session.active_sequence().unwrap();
    assert!(seq.find_item(ClipId(video)).is_none());
    assert!(seq.find_item(ClipId(audio)).is_some(), "Delete leaves the unselected linked audio");
}

#[test]
fn escape_cancels_the_box_and_restores_the_selection() {
    let mut d = Driver::demo();
    let (a, b, ra, _, start) = d.setup();
    d.exec("timeline.select", json!({"clips": [a]}));
    d.send(egui::Event::PointerMoved(start));
    d.button(start, true);
    let over_a = egui::pos2(ra.center().x, start.y + 2.0);
    d.move_to(start, over_a);
    assert!(d.selected(b));
    d.send(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
    d.button(over_a, false);
    d.frames(2);
    assert!(d.selected(a) && !d.selected(b), "Escape put back the selection the drag began with");
}

/// #1912: the box also selects the captions it touches on the caption tracks above the clips.
#[test]
fn the_box_selects_captions_it_touches() {
    let mut d = Driver::demo();
    d.ok("ui.set", json!({"focused": "Timeline"}));
    let mut ids = Vec::new();
    for (i, text) in ["One", "Two", "Three"].iter().enumerate() {
        let r = d.exec("captions.add", json!({"text": text, "seconds": 1 + 4 * i, "durationSeconds": 2}));
        ids.push(r["caption"].as_u64().unwrap());
    }
    d.exec("edit.deselectAll", json!({}));
    d.frames(3);
    let rects: Vec<egui::Rect> = ids.iter().map(|id| d.rect(&format!("timeline.caption.{id}"))).collect();
    let y = rects[0].center().y;
    // from empty lane space left of the first caption to the middle of the second
    let start = egui::pos2(rects[0].min.x - 4.0, y);
    d.send(egui::Event::PointerMoved(start));
    d.button(start, true);
    let end = egui::pos2(rects[1].center().x, y);
    d.move_to(start, end);
    let sel = |d: &Driver| d.harness.state().session.state.caption_selection.clone();
    assert_eq!(sel(&d), vec![ClipId(ids[0]), ClipId(ids[1])], "live while dragging");
    d.button(end, false);
    d.frames(2);
    assert_eq!(sel(&d), vec![ClipId(ids[0]), ClipId(ids[1])], "kept on release");
    d.exec("graphics.upgradeCaption", json!({}));
    let left = d.exec("captions.list", json!({}))["tracks"][0]["captions"].as_array().unwrap().len();
    assert_eq!(left, 1, "both boxed captions became graphics");
}

/// A box over the video tracks and past the last sound in sight also takes the sounds scrolled out of sight, above and
/// below; one that stays inside the tracks in sight does not, and Escape puts everything back.
#[test]
fn the_box_takes_the_tracks_scrolled_out_of_sight() {
    let mut d = Driver::demo();
    let (_, video, _, rv, start) = d.setup();
    // Four more sounds at the time of the last clip, each on a track of its own and linked to nothing.
    d.exec("clip.link", json!({"clips": [video]}));
    d.exec("sequence.addTracks", json!({"video": 0, "audio": 4}));
    let sounds: Vec<u64> = {
        let seq = d.app().session.active_sequence().unwrap().clone();
        let source = seq.audio_tracks.iter().flat_map(|t| &t.items).next_back().unwrap().clone();
        let at = seq.find_item(ClipId(video)).unwrap().1.range();
        let active = d.app().session.state.active_sequence.unwrap();
        let mut project = (*d.app().session.project).clone();
        let q = project.sequence_mut(active).unwrap();
        let mut ids = Vec::new();
        for (n, track) in q.audio_tracks.iter_mut().enumerate() {
            let mut clip = source.clone();
            (clip.id, clip.link, clip.start, clip.duration) = (ClipId(990_000 + n as u64), None, at.start, at.duration);
            track.items = vec![clip];
            ids.push(990_000 + n as u64);
        }
        d.app().session.project = std::sync::Arc::new(project);
        ids
    };
    d.app().ui.timeline.a_scroll = 80.0;
    d.frames(4);
    let seen: Vec<bool> = {
        let app = d.app();
        let seq = app.session.active_sequence().unwrap();
        seq.audio_tracks.iter().map(|t| app.tl.rows.iter().any(|r| r.track.0 == t.id.0 && r.visible.height() >= 1.0)).collect()
    };
    assert!(!seen[0] && seen.contains(&true) && !seen[seen.len() - 1], "sounds hidden above and below: {seen:?}");
    let bottom = d.app().tl.rows.iter().map(|r| r.visible.bottom()).fold(0.0, f32::max);
    let last_seen = seen.iter().rposition(|s| *s).unwrap();
    d.exec("edit.deselectAll", json!({}));

    d.send(egui::Event::PointerMoved(start));
    d.button(start, true);
    let inside = egui::pos2(rv.center().x, bottom - 2.0);
    d.move_to(start, inside);
    let picked = |d: &Driver| sounds.iter().map(|id| d.selected(*id)).collect::<Vec<_>>();
    assert!(d.selected(video));
    let expected: Vec<bool> = (0..sounds.len()).map(|n| n <= last_seen).collect();
    assert_eq!(picked(&d), expected, "the hidden sound between is taken, those below the box are not");
    let past = egui::pos2(rv.center().x, bottom + 8.0);
    d.move_to(inside, past);
    assert_eq!(picked(&d), vec![true; sounds.len()], "past the edge: every sound");
    d.button(past, false);
    d.frames(3);
    assert_eq!(picked(&d), vec![true; sounds.len()], "kept on release");

    d.exec("edit.deselectAll", json!({}));
    d.send(egui::Event::PointerMoved(start));
    d.button(start, true);
    d.move_to(start, past);
    d.send(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
    d.button(past, false);
    d.frames(3);
    assert_eq!(picked(&d), vec![false; sounds.len()], "Escape puts back the empty selection");
}
