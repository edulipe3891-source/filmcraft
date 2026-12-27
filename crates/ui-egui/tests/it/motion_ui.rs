//! Headless UI tests of the Motion panel: one click puts a curve on the selected animation, the
//! editor's handles and sliders change it as one undo step, and favourites and saved curves show.

use crate::support::{Drive, Launch, builder, demo_session, driver, with_snapshots};
use serde_json::{Value, json};

driver!(Driver);

impl Driver {
    /// The demo with an animated Scale and Position on its first clip, selected, and the panel open.
    fn animated() -> (Self, u64) {
        let mut d = Self::open(demo_session(), with_snapshots(builder()));
        let clip = d.exec("sequence.inspect", json!({}))["video"][0]["items"][0]["clip"].as_u64().unwrap();
        d.exec("timeline.select", json!({"clips": [clip]}));
        for (secs, scale, at) in [(0.5, 60.0, [300, 300]), (1.5, 120.0, [1500, 700])] {
            d.exec("playhead.set", json!({"seconds": secs}));
            d.exec("effects.setParam", json!({"clip": clip, "effect": "motion", "param": "scale", "value": scale, "keyframe": true}));
            d.exec("effects.setParam", json!({"clip": clip, "effect": "motion", "param": "position", "value": at, "keyframe": true}));
        }
        d.ok("ui.panel.show", json!({"panel": "Motion"}));
        d.frames(3);
        (d, clip)
    }
    fn undo_steps(&mut self) -> usize {
        self.app().session.history.undo.len()
    }
    fn curve(&mut self) -> Value {
        let seq = self.app().session.active_sequence().unwrap();
        let key = seq.video_tracks[0].items[0].effect("motion").unwrap().param("scale").unwrap().keyframes[0].clone();
        json!(key.curve)
    }
    /// Scroll the panel until `id` is in view.
    fn reach(&mut self, id: &str) {
        for _ in 0..40 {
            let r = self.element(id).unwrap_or_else(|| panic!("no element {id}"));
            let panel = self.element("panel.Motion").expect("the panel");
            if r[1] + r[3] < panel[1] + panel[3] - 4.0 {
                return;
            }
            self.ok("ui.scroll", json!({"x": panel[0] + panel[2] / 2.0, "y": panel[1] + panel[3] - 40.0, "dy": -60.0}));
            self.frames(4);
        }
        panic!("{id} never came into view");
    }
    fn drag(&mut self, id: &str, by: egui::Vec2) {
        let r = self.element(id).unwrap_or_else(|| panic!("no element {id}"));
        let mut p = egui::pos2(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let push = |d: &mut Self, e: egui::Event| d.harness.input_mut().events.push(e);
        let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        push(self, egui::Event::PointerMoved(p));
        self.frames(1);
        push(self, press(p, true));
        self.frames(1);
        for _ in 0..5 {
            p += by / 5.0;
            push(self, egui::Event::PointerMoved(p));
            self.frames(1);
        }
        push(self, press(p, false));
        self.frames(2);
    }
}

#[test]
fn a_card_applies_its_curve_and_the_editor_changes_it() {
    let (mut d, _) = Driver::animated();
    let steps = d.undo_steps();
    d.click("motion.card.Ease In Out");
    assert_eq!(d.curve()["name"], "Ease In Out");
    assert_eq!(d.undo_steps(), steps + 1);
    d.drag("motion.handle.out", egui::vec2(25.0, -30.0));
    let bent = d.curve()["shape"]["bezier"].clone();
    assert!(bent[0].as_f64().unwrap() > 0.42 && bent[1].as_f64().unwrap() > 0.05, "{bent}");
    assert_eq!(d.undo_steps(), steps + 2, "a drag is one step");
    d.reach("motion.reverse");
    d.click("motion.reverse");
    assert_eq!(d.curve()["reversed"], true);
    d.exec("edit.undo", json!({}));
    d.exec("edit.undo", json!({}));
    d.frames(2);
    assert_eq!(d.curve()["name"], "Ease In Out");
}

#[test]
fn stars_filter_the_library_and_paths_and_blur_switch_from_the_panel() {
    let (mut d, _) = Driver::animated();
    d.reach("motion.star.Elastic");
    d.click("motion.star.Elastic");
    assert!(d.app().session.motion.favorites.contains("Elastic"));
    assert_ne!(d.curve()["name"], "Elastic", "the star does not apply the curve");
    let has_path = |d: &mut Driver| {
        d.app().session.active_sequence().unwrap().video_tracks[0].items[0].effect("motion").unwrap().param("position").unwrap().keyframes[0].path.is_some()
    };
    d.reach("motion.blur");
    d.click("motion.path.arc");
    assert!(has_path(&mut d));
    d.click("motion.blur");
    d.frames(2);
    assert!(d.app().session.active_sequence().unwrap().video_tracks[0].items[0].effects.iter().any(|e| e.effect == "motion_blur"));
    d.snapshot("motion-panel", Some("motion."));
}
