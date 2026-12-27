//! Headless UI tests of the Motion Tracking panel: a region is drawn and dragged on the Program
//! picture, measured, and used from the panel.

use crate::support::{Drive, Launch, builder, demo_session, driver, reveal_in_panel, with_snapshots};
use serde_json::{Value, json};

driver!(Driver);

impl Driver {
    fn panel() -> (Self, u64) {
        let mut d = Self::open(demo_session(), with_snapshots(builder()));
        let clip = d.exec("sequence.inspect", json!({}))["video"][0]["items"][0]["clip"].as_u64().unwrap();
        d.exec("timeline.select", json!({"clips": [clip]}));
        d.exec("playhead.set", json!({"seconds": 1.0}));
        d.ok("ui.panel.show", json!({"panel": "Motion Tracking"}));
        d.frames(3);
        (d, clip)
    }
    fn trackers(&mut self) -> Vec<Value> {
        self.exec("tracking.list", json!({}))["trackers"].as_array().unwrap().clone()
    }
    fn push(&mut self, e: egui::Event) {
        self.harness.input_mut().events.push(e);
        self.frames(1);
    }
    fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) {
        let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        self.push(egui::Event::PointerMoved(from));
        self.push(press(from, true));
        for i in 1..=5 {
            self.push(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 5.0)));
        }
        self.push(press(to, false));
        self.frames(3);
    }
    /// A point of the picture on screen.
    fn at(&mut self, x: f32, y: f32) -> egui::Pos2 {
        let r = self.element("program.picture").expect("the picture");
        egui::pos2(r[0] + r[2] * x, r[1] + r[3] * y)
    }
}

fn pair(v: &Value) -> (f64, f64) {
    (v[0].as_f64().unwrap(), v[1].as_f64().unwrap())
}

#[test]
fn a_region_is_drawn_moved_and_resized_on_the_picture() {
    let (mut d, clip) = Driver::panel();
    d.click("tracking.new");
    let (a, b) = (d.at(0.4, 0.4), d.at(0.6, 0.6));
    d.drag(a, b);
    let t = d.trackers();
    assert_eq!((t.len(), &t[0]["clip"]), (1, &json!(clip)));
    let ((cx, cy), (w, h)) = (pair(&t[0]["center"]), pair(&t[0]["size"]));
    assert!((cx - 960.0).abs() < 60.0 && (cy - 540.0).abs() < 60.0 && w > 200.0 && h > 100.0, "{t:?}");
    assert!(d.element("program.tracker").is_some(), "the region shows on the picture");
    // dragging it moves it, by its middle; its corner makes it larger
    let (a, b) = (d.at(0.5, 0.52), d.at(0.6, 0.52));
    d.drag(a, b);
    let t = d.trackers();
    let (x, y) = pair(&t[0]["center"]);
    assert!(x > cx + 100.0 && (y - cy).abs() < 10.0, "{t:?}");
    let r = d.element("program.tracker").unwrap();
    let corner = egui::pos2(r[0] + r[2], r[1] + r[3]);
    d.drag(corner, corner + egui::vec2(20.0, 20.0));
    let bigger = pair(&d.trackers()[0]["size"]);
    assert!(bigger.0 > w && bigger.1 > h, "{bigger:?} from {w} × {h}");
    // elsewhere the picture stays the monitor's own
    let (a, b) = (d.at(0.05, 0.05), d.at(0.15, 0.1));
    let before = d.trackers();
    d.drag(a, b);
    assert_eq!(d.trackers(), before);
    d.snapshot("tracking_region", None);
}

/// The way it is used most: an image is selected, and the box is drawn around something in the video under it.
#[test]
fn with_an_image_selected_the_box_goes_on_the_video_and_the_image_follows() {
    use filmcraft_project::{ClipId, ItemKind, Label};
    let (mut d, clip) = Driver::panel();
    let image = ClipId(900_000);
    {
        let s = &mut d.app().session;
        let seq = s.state.active_sequence.unwrap();
        let p = std::sync::Arc::make_mut(&mut s.project);
        let mut over = p.sequence(seq).unwrap().find_item(ClipId(clip)).unwrap().1.clone();
        let mut media = p.item(over.item).unwrap().as_media().unwrap().clone();
        media.info.kind = filmcraft_media::MediaKind::Still;
        over.id = image;
        over.name = "an-image-with-a-very-long-name-as-they-come-from-the-internet-in-gentle-yellow-tones.webp".into();
        over.item = p.add_item("image", Label::Iris, ItemKind::Media(Box::new(media)), None);
        let q = p.sequence_mut(seq).unwrap();
        let mut track = q.video_tracks.last().unwrap().clone();
        track.items = vec![over];
        track.id = filmcraft_project::TrackId(900_001);
        q.video_tracks.push(track);
    }
    d.exec("timeline.select", json!({"clips": [image.0]}));
    d.frames(2);
    d.click("tracking.new");
    let (a, b) = (d.at(0.4, 0.4), d.at(0.6, 0.6));
    d.drag(a, b);
    let t = d.trackers();
    assert_eq!((t.len(), &t[0]["clip"]), (1, &json!(clip)), "{t:?}");
    d.exec("tracking.start", json!({"wait": true, "frames": 5}));
    d.frames(3);
    // a long name leaves the controls inside the panel
    let panel = d.element("tracking.new").unwrap()[0] + 1.0;
    let widest = d.element("tracking.link").expect("the image can follow");
    let which = d.element("tracking.which").unwrap();
    assert!(widest[0] < panel && (widest[2] - which[2]).abs() < 1.0, "{widest:?} {which:?}");
    d.snapshot("tracking_image", None);
    reveal_in_panel(&mut d, "tracking.apply");
    d.click("tracking.apply");
    let q = d.app().session.active_sequence().unwrap();
    let motion = q.find_item(image).unwrap().1.effect("motion").unwrap();
    assert!(!motion.param("position").unwrap().keyframes.is_empty(), "the selected image is what follows");
}

#[test]
fn the_panel_tracks_corrects_and_hides() {
    let (mut d, clip) = Driver::panel();
    d.exec("tracking.add", json!({"clip": clip}));
    d.frames(2);
    d.click("tracking.forward");
    let mut seen = 0;
    while seen < 600 && !d.app().session.tracking_jobs.is_empty() {
        d.frames(1);
        std::thread::sleep(std::time::Duration::from_millis(20));
        seen += 1;
    }
    d.frames(3);
    let t = d.trackers();
    let n = t[0]["frames"].as_u64().unwrap();
    assert!(n > 1, "{t:?}");
    assert!(d.element("tracking.confidence").is_some());
    let (a, b) = (d.at(0.5, 0.5), d.at(0.55, 0.5));
    let was = pair(&t[0]["center"]).0;
    d.drag(a, b);
    let t = d.trackers();
    assert!(pair(&t[0]["center"]).0 > was + 40.0, "a drag corrects it here: {t:?}");
    assert_eq!(t[0]["frames"], n);
    d.snapshot("tracking_panel", None);
    let effects = |d: &mut Driver| d.exec("masks.list", json!({}))["masks"].as_array().unwrap().len();
    assert_eq!(effects(&mut d), 0);
    d.exec("tracking.censor", json!({}));
    assert_eq!(effects(&mut d), 1);
}
