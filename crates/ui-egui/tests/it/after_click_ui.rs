//! What a person does right after a click on the Timeline: Space plays, and Ripple Delete closes the gap on the clip's
//! own track even when another track has a clip at the same time.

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
fn space_in_a_time_field_ends_the_typing_and_plays() {
    let mut d = Driver::open(demo_session(), with_snapshots(builder()));
    d.press("timeline.toggle.snap");
    let space = |d: &mut Driver| {
        d.harness.input_mut().events.push(egui::Event::Text(" ".into()));
        d.key(Key::Space);
        d.frames(5);
    };
    for id in ["program.timecode", "timeline.timecode"] {
        d.exec("playhead.set", json!({"frame": 24}));
        d.press(id);
        // the text emptied, which is no time: as in the red field a click left behind
        d.key(Key::Backspace);
        assert!(d.harness.ctx.text_edit_focused(), "{id}: in edit");
        space(&mut d);
        assert!(d.app().playback.playing, "{id}: Space plays");
        assert!(!d.harness.ctx.text_edit_focused(), "{id}: out of the field");
        space(&mut d);
        assert!(!d.app().playback.playing, "{id}: Space stops");
    }
    // a time that was typed is taken
    d.press("program.timecode");
    d.harness.input_mut().events.push(egui::Event::Text("500".into()));
    d.frames(2);
    space(&mut d);
    assert!(d.app().playback.playing);
    let at = d.app().session.playhead().seconds();
    assert!(at >= 4.9, "{at}");
}

#[test]
fn space_types_in_a_clicked_field() {
    let mut d = Driver::open(demo_session(), with_snapshots(builder()));
    d.press("project.search");
    d.key(Key::Space);
    assert!(!d.app().playback.playing);
}

#[test]
fn ripple_delete_closes_the_gap_on_the_clips_own_track_and_leaves_the_others() {
    for command in ["edit.rippleDelete", "timeline.delete"] {
        let mut d = Driver::open(demo_session(), with_snapshots(builder()));
        let clip = d.first_clip();
        // the picture without its sound, as after an unlink: the sound is in the way
        d.exec("timeline.select", json!({"clips": [clip], "linked": false}));
        d.exec("clip.link", json!({}));
        d.exec("timeline.select", json!({"clips": [clip], "linked": false}));
        let project = d.app().session.project.clone();
        let before = d.app().session.active_sequence().unwrap().clone();
        let id = filmcraft_project::ClipId(clip);
        let (track, gone) = before.find_item(id).map(|(track, item)| (track, item.range())).unwrap();
        if command == "timeline.delete" {
            let ctx = d.harness.ctx.clone();
            filmcraft_ui_egui::menus::invoke(d.app(), &ctx, command, json!({"ripple": true})).unwrap();
        } else {
            d.menu(command);
        }
        d.frames(2);
        let after = d.app().session.active_sequence().unwrap().clone();
        assert!(after.find_item(id).is_none(), "{command}: deleted at once, with no question");
        for (was, is) in before.all_tracks().zip(after.all_tracks()) {
            if was.id != track {
                assert_eq!(was.items, is.items, "{command}: the other tracks stay where they are");
                continue;
            }
            let expected: Vec<_> =
                was.items.iter().filter(|i| i.id != id).map(|i| (i.id, if i.start >= gone.end() { i.start - gone.duration } else { i.start })).collect();
            assert!(!expected.is_empty(), "something follows the deleted clip");
            assert_eq!(is.items.iter().map(|i| (i.id, i.start)).collect::<Vec<_>>(), expected, "{command}: the gap closed");
        }
        d.exec("edit.undo", json!({}));
        assert_eq!(d.app().session.project, project, "{command}: one undo step");
    }
}
