//! PhotoMesa: the Motion Tracking panel. Draw a region on the Program monitor, measure where it
//! goes, correct it by dragging it, then link a clip or a mask to it or hide it under a mosaic.
//!
//! Everything it does is a `tracking.*` command; the region itself is drawn and dragged in
//! [`super::tracking_monitor`]. Automation ids: `tracking.<control>`.

use craft::ui::buttons::Button;
use craft::ui::choice::{Segmented, Switch};
use craft::ui::contract::{Bind, Entry, Gap, Pad, Props as _, RowAlign, Scroll, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Divider, Progress, Shade, Text};
use craft::ui::form::{FieldDecimals, SliderField, SliderFieldLayout};
use craft::ui::layout_components::{Row, Stack};
use craft::ui::pickers::Select;
use filmcraft_engine::tracking::{Outcome, TrackerSel, moves, videos_at};
use filmcraft_project::{ClipId, TrackMethod, Tracker};
use serde_json::{Value, json};

use super::tracking_monitor::{DOUBTFUL, RegionTool};
use crate::FilmcraftApp;

/// What the panel remembers while the program is open.
pub(crate) struct TrackingUi {
    pub(crate) tool: RegionTool,
    /// The frame the panel was last shown in.
    pub(crate) seen: Option<u64>,
    link: Option<Link>,
    /// The selection `link` was chosen under: picking something else in the timeline proposes that.
    picked: Vec<ClipId>,
    /// Why the last thing asked for was not done.
    note: Option<String>,
    scale: bool,
    rotation: bool,
    blur: bool,
    amount: f64,
}

impl Default for TrackingUi {
    fn default() -> Self {
        Self { tool: RegionTool::default(), seen: None, link: None, picked: Vec::new(), note: None, scale: false, rotation: false, blur: false, amount: 50.0 }
    }
}

/// What can follow a tracker: a clip, or a mask of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Link {
    clip: u64,
    mask: Option<(usize, usize)>,
}

/// Shows why something was not done, in the panel and in the status bar; `None` when it was.
pub(crate) fn say(app: &mut FilmcraftApp, problem: Option<String>) {
    if let Some(e) = &problem {
        app.ui.status.clone_from(e);
    }
    app.tracking.note = problem;
}

/// A clip's name, cut so that what comes after it still shows.
fn short(name: &str) -> String {
    const MOST: usize = 26;
    if name.chars().count() <= MOST { name.to_owned() } else { name.chars().take(MOST - 1).chain(['…']).collect() }
}

/// Every tracker of the sequence and what to call it, the ones at the playhead first.
fn trackers(app: &FilmcraftApp) -> Vec<(TrackerSel, String)> {
    let Some(seq) = app.session.active_sequence() else { return Vec::new() };
    let ph = app.session.playhead();
    let mut out: Vec<(bool, TrackerSel, String)> = Vec::new();
    for it in seq.video_tracks.iter().flat_map(|t| &t.items) {
        let s = (it.start.0 / filmcraft_time::TICKS_PER_SECOND).max(0);
        for t in &it.trackers {
            let name = format!("{} · {}:{:02} · {}", t.name, s / 60, s % 60, short(&it.name));
            out.push((ph < it.start || ph >= it.end(), TrackerSel { clip: it.id, tracker: t.id }, name));
        }
    }
    out.sort_by_key(|(away, ..)| *away);
    out.into_iter().map(|(_, sel, name)| (sel, name)).collect()
}

/// The clips and masks that are in the timeline at the same time as `clip`.
fn links(app: &FilmcraftApp, clip: ClipId) -> Vec<(Link, String)> {
    let Some(seq) = app.session.active_sequence() else { return Vec::new() };
    let Some((_, tracked)) = seq.find_item(clip) else { return Vec::new() };
    let mut out = Vec::new();
    for (n, track) in seq.video_tracks.iter().enumerate() {
        for it in track.items.iter().filter(|i| i.start < tracked.end() && i.end() > tracked.start) {
            if it.id != clip {
                out.push((Link { clip: it.id.0, mask: None }, format!("V{} · {}", n + 1, short(&it.name))));
            }
            for (e, effect) in it.effects.iter().enumerate() {
                for (m, mask) in effect.masks.iter().enumerate() {
                    let name = effect.def().map_or(effect.effect.as_str(), |d| d.name);
                    out.push((
                        Link { clip: it.id.0, mask: Some((e, m)) },
                        format!("V{} · {} · {} · {}", n + 1, short(&it.name), crate::i18n::t(name), mask.name),
                    ));
                }
            }
        }
    }
    // the clips picked in the timeline first, the topmost first among the rest
    out.reverse();
    out.sort_by_key(|(l, _)| (!app.session.state.selection.contains(&ClipId(l.clip)), l.mask.is_some()));
    out
}

fn button(ui: &mut egui::Ui, key: &str, label: &str, enabled: bool) -> bool {
    Button::new(label.to_owned()).enabled(enabled).automation_key(format!("tracking.{key}")).show(ui).clicked()
}

fn slider(ui: &mut egui::Ui, key: &str, label: &str, value: f64) -> Vec<craft::behavior::EditEvent<f64>> {
    SliderField::new(label.to_owned(), Bind::given(value), 0.0..=100.0)
        .step(1.0)
        .unit("%")
        .layout(SliderFieldLayout::Stacked)
        .field_decimals(FieldDecimals::Step)
        .field_sizing(Sizing::Content)
        .automation_key(format!("tracking.{key}"))
        .show(ui)
        .edit
        .events
        .into_iter()
        .collect()
}

fn eta(left: Option<std::time::Duration>) -> String {
    left.map(|d| d.as_secs()).map_or_else(String::new, |s| {
        if s >= 60 { tlf!("{m} min {s} s left", m = s / 60, s = s % 60).to_string() } else { tlf!("{s} s left", s = s).to_string() }
    })
}

/// How the last run of the tracker ended.
fn outcome(o: &Outcome) -> String {
    match o {
        Outcome::Tracked(n) => tlf!("Tracked {n} frame(s).", n = n).to_string(),
        Outcome::Stopped(n) => tlf!("Stopped after {n} frame(s).", n = n).to_string(),
        Outcome::Lost(0, why) => {
            tlf!("Could not follow it: {why}. Draw the box a little larger, around something with edges or colours of its own.", why = crate::i18n::t(why))
                .to_string()
        }
        Outcome::Lost(n, why) => {
            tlf!("Lost after {n} frame(s): {why}. Go to the last frame, drag the region onto the object and track again.", n = n, why = crate::i18n::t(why))
                .to_string()
        }
    }
}

/// Shows the Motion Tracking panel.
pub(crate) fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    app.tracking.seen = Some(ui.ctx().cumulative_frame_nr());
    ui.ctx().allow_widget_id_changes_in(ui.max_rect().expand(40.0));
    let mut run: Vec<(&'static str, Value)> = Vec::new();
    let mut smoothing = Vec::new();
    if app.tracking.picked != app.session.state.selection {
        app.tracking.picked.clone_from(&app.session.state.selection);
        app.tracking.link = None;
    }
    Stack::new().fill().pad(Pad::Regular).gap(Gap::Item).scroll(Scroll::vertical()).show(ui, |ui, _| {
        let ph = app.session.playhead();
        let some_video = videos_at(&app.session, ph).next().is_some();
        if button(ui, "new", tl!("New Tracker"), some_video || app.tracking.tool.drawing) {
            app.tracking.tool.drawing = !app.tracking.tool.drawing;
            app.tracking.note = None;
        }
        let list = trackers(app);
        let sel = app.session.state.selected_tracker.filter(|s| list.iter().any(|(x, _)| x == s));
        if app.tracking.tool.drawing {
            Text::new(tl!("Drag a box around the object on the Program monitor, or click on it.")).automation_key("tracking.hint").show(ui);
        } else if !some_video {
            Text::new(tl!("Put the playhead on a video to track something in it.")).shade(Shade::Muted).automation_key("tracking.hint").show(ui);
        } else if list.is_empty() {
            Text::new(tl!("Click New Tracker, then draw a box on the picture around what you want to follow. It is measured in the video, whatever is selected: select the image or text that is going to follow it."))
                .shade(Shade::Muted)
                .automation_key("tracking.hint")
                .show(ui);
        }
        if let Some(note) = &app.tracking.note {
            Text::new(note.clone()).automation_key("tracking.note").show(ui);
        }
        if list.is_empty() {
            return;
        }
        let entries: Vec<_> = list.iter().enumerate().map(|(i, (_, name))| Entry::new(i, name.clone())).collect();
        let now = sel.and_then(|s| list.iter().position(|(x, _)| *x == s)).unwrap_or(usize::MAX);
        let picked = Select::new(tl!("Tracker"), Bind::given(now), &entries).placeholder(tl!("Choose a tracker")).sizing(Sizing::FillWidth).automation_key("tracking.which").show(ui);
        if let Some((s, _)) = picked.events.landed().and_then(|i| list.get(*i)) {
            run.push(("tracking.select", json!({"clip": s.clip.0, "tracker": s.tracker})));
        }
        let Some(sel) = sel else { return };
        let Some(item) = app.session.active_sequence().and_then(|q| q.find_item(sel.clip)).map(|(_, it)| it) else { return };
        let Some(tracker) = item.trackers.iter().find(|t| t.id == sel.tracker).cloned() else { return };
        let on_clip = ph >= item.start && ph < item.end();
        let name = item.name.clone();
        if !moves(&app.session.project, item) {
            Text::new(tl!("This tracker is on an image, which does not move by itself. Delete it, click New Tracker and draw the box on the video.")).automation_key("tracking.target").show(ui);
            if button(ui, "remove", tl!("Delete Tracker"), true) {
                run.push(("tracking.remove", json!({"clip": sel.clip.0, "tracker": sel.tracker})));
            }
            return;
        }
        Text::new(tlf!("Measured in the video: {name}", name = name)).shade(Shade::Muted).automation_key("tracking.target").show(ui);
        if !on_clip {
            Text::new(tl!("Put the playhead on the clip to see and move the region.")).shade(Shade::Faint).show(ui);
        }
        with_tracker(app, ui, sel, &tracker, on_clip, &mut run, &mut smoothing);
    });
    for event in smoothing {
        if let Some(sel) = app.session.state.selected_tracker {
            let v = event.value().copied().unwrap_or(0.0);
            let p = json!({"clip": sel.clip.0, "tracker": sel.tracker, "smoothing": v});
            if let Err(e) = crate::value_edit::run(app, &event, "tracking.set", p, "tracking.panel") {
                app.ui.status = e;
            }
        }
    }
    for (command, params) in run {
        let done = app.session.execute(command, params);
        say(app, done.as_ref().err().map(|e| e.to_string()));
        match done {
            Ok(v) if command == "tracking.apply" => app.ui.status = tlf!("Linked: {n} keyframe(s).", n = v["keyframes"].as_u64().unwrap_or(0)).to_string(),
            Ok(_) => {}
            Err(_) => break,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn with_tracker(
    app: &mut FilmcraftApp,
    ui: &mut egui::Ui,
    sel: TrackerSel,
    tracker: &Tracker,
    on_clip: bool,
    run: &mut Vec<(&'static str, Value)>,
    smoothing: &mut Vec<craft::behavior::EditEvent<f64>>,
) {
    let with = |more: Value| {
        let mut p = json!({"clip": sel.clip.0, "tracker": sel.tracker});
        if let (Some(p), Value::Object(more)) = (p.as_object_mut(), more) {
            p.extend(more);
        }
        p
    };
    let job = app.session.tracking_jobs.iter().find(|j| j.target == sel).and_then(|j| app.session.jobs.iter().find(|x| x.id == j.job));
    let running = job.is_some();
    let entries = [Entry::new(false, tl!("Rectangle").to_owned()), Entry::new(true, tl!("Ellipse").to_owned())];
    if let Some(v) = Segmented::new(tl!("Shape"), Bind::given(tracker.ellipse), &entries).automation_key("tracking.shape").show(ui).events.landed() {
        run.push(("tracking.set", with(json!({"ellipse": v}))));
    }
    let entries: Vec<_> = TrackMethod::ALL.iter().enumerate().map(|(i, m)| Entry::new(i, crate::i18n::t(m.label()).to_owned())).collect();
    let now = TrackMethod::ALL.iter().position(|m| *m == tracker.method).unwrap_or(0);
    let out =
        Select::new(tl!("What to measure"), Bind::given(now), &entries).sizing(Sizing::FillWidth).enabled(!running).automation_key("tracking.method").show(ui);
    if let Some(m) = out.events.landed().and_then(|i| TrackMethod::ALL.get(*i)) {
        run.push(("tracking.set", with(json!({"method": m.label()}))));
    }

    if let Some(job) = job {
        let (fraction, left) = (job.progress.fraction(), job.progress.eta());
        let done = job.progress.done.load(std::sync::atomic::Ordering::Relaxed);
        let total = job.progress.total.load(std::sync::atomic::Ordering::Relaxed);
        Progress::new(fraction).automation_key("tracking.progress").show(ui);
        Text::new(format!("{} · {}", tlf!("Frame {n} of {total}", n = done, total = total), eta(left))).automation_key("tracking.status").show(ui);
        Row::new().wrap(true).show(ui, |ui, _| {
            if button(ui, "pause", tl!("Pause"), true) {
                run.push(("tracking.stop", with(json!({}))));
            }
            if button(ui, "cancel", tl!("Cancel and Discard"), true) {
                run.push(("tracking.stop", with(json!({"discard": true}))));
            }
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
    } else {
        Row::new().wrap(true).show(ui, |ui, _| {
            for (key, label, p) in [
                ("back", tl!("◀ Track Back"), json!({"direction": "backward"})),
                ("backOne", tl!("◀ 1 Frame"), json!({"direction": "backward", "frames": 1})),
                ("forwardOne", tl!("1 Frame ▶"), json!({"frames": 1})),
                ("forward", tl!("Track Forward ▶"), json!({})),
            ] {
                if button(ui, key, label, on_clip) {
                    run.push(("tracking.start", with(p.clone())));
                    if p.get("frames").is_some() {
                        // see each step where it lands
                        run.push((if key == "backOne" { "playhead.stepBack" } else { "playhead.stepForward" }, json!({})));
                    }
                }
            }
        });
        if !tracker.samples.is_empty() && button(ui, "continue", tl!("Continue From the Last Frame"), true) {
            run.push(("tracking.start", with(json!({"from": "last"}))));
        }
        if let Some((_, o)) = app.session.tracking_notes.iter().find(|(s, _)| *s == sel) {
            Text::new(outcome(o)).shade(Shade::Muted).automation_key("tracking.status").show(ui);
        }
    }
    if tracker.samples.is_empty() {
        return;
    }
    Divider::horizontal().show(ui);

    let doubtful = tracker.samples.iter().filter(|s| s.confidence < DOUBTFUL).count();
    let here = filmcraft_engine::tracking::place(&app.session, sel, app.session.playhead()).map_or(0.0, |s| s.confidence);
    Text::new(tlf!("Confidence here: {here}%. Doubtful frames: {n} of {total}.", here = (here * 100.0).round(), n = doubtful, total = tracker.samples.len()))
        .automation_key("tracking.confidence")
        .show(ui);
    Row::new().wrap(true).show(ui, |ui, _| {
        if button(ui, "weakest", tl!("Go to the Least Sure Frame"), true)
            && let Some(t) = weakest(app, sel, tracker)
        {
            run.push(("playhead.set", json!({"time": t.0})));
        }
        if button(ui, "clear", tl!("Clear Tracking"), true) {
            run.push(("tracking.clear", with(json!({}))));
        }
    });
    Text::new(tl!("Wrong place? Drag the region on the picture to where it should be: the frames around it follow.")).shade(Shade::Faint).show(ui);
    smoothing.extend(slider(ui, "smoothing", tl!("Smoothing"), tracker.smoothing));
    Divider::horizontal().show(ui);

    let links = links(app, sel.clip);
    if links.is_empty() {
        Text::new(tl!("To link something, put a text, image or video on a track above, at the same time.")).shade(Shade::Faint).show(ui);
    } else {
        let now = app.tracking.link.and_then(|l| links.iter().position(|(x, _)| *x == l)).unwrap_or(0);
        let entries: Vec<_> = links.iter().enumerate().map(|(i, (_, name))| Entry::new(i, name.clone())).collect();
        Text::new(tl!("What follows it")).show(ui);
        if let Some(i) =
            Select::new(tl!("What follows it"), Bind::given(now), &entries).sizing(Sizing::FillWidth).automation_key("tracking.link").show(ui).events.landed()
        {
            app.tracking.link = links.get(*i).map(|l| l.0);
        }
        Row::new().wrap(true).align(RowAlign::Center).show(ui, |ui, _| {
            for (key, label, on) in [("linkScale", tl!("Size too"), &mut app.tracking.scale), ("linkRotation", tl!("Rotation too"), &mut app.tracking.rotation)]
            {
                if let Some(v) = Switch::new(Bind::given(*on)).label(label.to_owned()).automation_key(format!("tracking.{key}")).show(ui).events.landed() {
                    *on = *v;
                }
            }
        });
        if button(ui, "apply", tl!("Link From This Frame"), !running)
            && let Some((link, _)) = links.get(now)
        {
            let mut p = with(json!({"target": link.clip, "scale": app.tracking.scale, "rotation": app.tracking.rotation}));
            if let Some((effect, mask)) = link.mask {
                p["effect"] = json!(effect);
                p["mask"] = json!(mask);
            }
            run.push(("tracking.apply", p));
        }
        Text::new(tl!("It keeps the place it has now against the object. This writes keyframes over its old ones; after a correction, link again."))
            .shade(Shade::Faint)
            .show(ui);
    }
    Divider::horizontal().show(ui);

    let entries = [Entry::new(false, tl!("Mosaic").to_owned()), Entry::new(true, tl!("Blur").to_owned())];
    if let Some(v) = Segmented::new(tl!("Hide with"), Bind::given(app.tracking.blur), &entries).automation_key("tracking.style").show(ui).events.landed() {
        app.tracking.blur = *v;
    }
    for e in slider(ui, "amount", tl!("Strength"), app.tracking.amount) {
        app.tracking.amount = e.value().copied().unwrap_or(app.tracking.amount);
    }
    Row::new().wrap(true).show(ui, |ui, _| {
        if button(ui, "censor", tl!("Hide the Region"), !running) {
            let style = if app.tracking.blur { "blur" } else { "mosaic" };
            run.push(("tracking.censor", with(json!({"style": style, "amount": app.tracking.amount}))));
        }
        if button(ui, "remove", tl!("Delete Tracker"), true) {
            run.push(("tracking.remove", with(json!({}))));
        }
    });
}

/// The time in the timeline of the least sure measurement the clip shows.
fn weakest(app: &FilmcraftApp, sel: TrackerSel, tracker: &Tracker) -> Option<filmcraft_time::Tick> {
    let seq = app.session.active_sequence()?;
    let (_, it) = seq.find_item(sel.clip)?;
    let rate = seq.settings.frame_rate;
    (rate.frame_at(it.start)..=rate.frame_at(it.end() - filmcraft_time::Tick(1)))
        .map(|n| rate.tick_of(n).max(it.start))
        .filter(|t| {
            let m = it.source_time_at(*t);
            tracker.samples.first().is_some_and(|s| m >= s.time) && tracker.samples.last().is_some_and(|s| m <= s.time)
        })
        .filter_map(|t| Some((t, filmcraft_engine::tracking::place(&app.session, sel, t)?.confidence)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(t, _)| t)
}
