//! What a person does right after a click on the Timeline: Space plays, and Ripple Delete asks about the other tracks
//! in the way instead of doing nothing they can see.

use crate::support::{Drive, Launch, builder, demo_session, driver, with_snapshots};
use egui::{Key, Modifiers};
use serde_json::json;

driver!(Driver);

impl Driver {
    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.harness.input_mut().events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
            self.frames(2);
        }
    }
    /// A pointer press on the element, as a person's click.
    fn press(&mut self, id: &str) {
        self.ok("ui.click", json!({"id": id, "fx": 0.5, "fy": 0.5}));
        self.frames(3);
    }
    fn first_clip(&mut self) -> u64 {
        self.exec("sequence.inspect", json!({}))["video"][0]["items"][0]["clip"].as_u64().unwrap()
    }
}

#[test]
fn space_plays_and_stops_after_a_click_but_belongs_to_a_control_reached_with_tab() {
    let mut d = Driver::open(demo_session(), with_snapshots(builder()));
    let clip = format!("timeline.clip.{}", d.first_clip());
    d.press(&clip);
    assert!(d.harness.ctx.memory(|m| m.focused()).is_some(), "the click leaves the keyboard on the clip");
    for id in [clip.as_str(), "timeline.track.V1.target", "timeline.toggle.snap"] {
        d.press(id);
        d.key(Key::Space);
        assert!(d.app().playback.playing, "{id}: Space plays");
        d.key(Key::Space);
        assert!(!d.app().playback.playing, "{id}: Space stops");
    }
    for _ in 0..4 {
        d.key(Key::Tab);
    }
    d.key(Key::Space);
    assert!(!d.app().playback.playing, "Space is the focused control's");
}

#[test]
fn space_types_in_a_clicked_field() {
    let mut d = Driver::open(demo_session(), with_snapshots(builder()));
    d.press("project.search");
    d.key(Key::Space);
    assert!(!d.app().playback.playing);
}

#[test]
fn ripple_delete_asks_when_another_track_is_in_the_way() {
    let mut d = Driver::open(demo_session(), with_snapshots(builder()));
    let clip = d.first_clip();
    // the picture without its sound, as after an unlink
    d.exec("timeline.select", json!({"clips": [clip], "linked": false}));
    d.exec("clip.link", json!({}));
    d.exec("timeline.select", json!({"clips": [clip], "linked": false}));
    let project = d.app().session.project.clone();
    d.menu("edit.rippleDelete");
    assert_eq!(d.app().session.project, project, "nothing changes before the answer");
    d.snapshot("ripple-delete-question", None);
    d.click("rippleDelete.cancel");
    assert_eq!(d.app().session.project, project);
    let end = d.app().session.active_sequence().unwrap().duration();
    d.menu("edit.rippleDelete");
    d.click("rippleDelete.cut");
    d.click("rippleDelete.ok");
    d.frames(2);
    let seq = d.app().session.active_sequence().unwrap();
    assert!(seq.find_item(filmcraft_project::ClipId(clip)).is_none() && seq.duration() < end, "the gap closed on every track");
    d.exec("edit.undo", json!({}));
    assert_eq!(d.app().session.project, project, "one undo step");
}
