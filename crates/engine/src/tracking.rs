//! PhotoMesa: motion tracking, the `tracking.*` commands.
//!
//! A tracker ([`Tracker`]) lives on a video clip. `tracking.start` measures where its region is in
//! each frame, in a background job whose results land in the project as they come (one undo step
//! per run). `tracking.apply` turns the measurement into ordinary keyframes: on another clip's
//! Motion, so that it follows, or on a mask, which is how an effect follows. The keyframes are a
//! copy; after a correction the tracker is applied again.
//!
//! Commands address a tracker with `clip` and `tracker` (its id); both default to the selected
//! tracker, and `clip` then to the first selected video clip. A new tracker goes on a moving picture
//! only: a selected image is what is going to follow, so the video under the region is taken
//! ([`video_at`]).

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use filmcraft_geom::{Affine, Vec2};
use filmcraft_project::{ClipId, ItemId, Mask, MaskPath, Param, ParamValue, Project, Sequence, TrackItem, TrackKind, TrackMethod, TrackSample, Tracker};
use filmcraft_render::follow::{Expect, Followed, Look, Palette, compare, follow};
use filmcraft_time::Tick;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, bad, bool_p, clip_p, f64_p, has_seq, str_p, time_p, u64_p};
use crate::{EngineError, Result, Session};

/// Longest side of the frames that are measured, unless the region is then too small to recognise;
/// results are in clip pixels.
const MAX_WIDTH: f64 = 960.0;
/// The short side a region should have in the frames that are measured.
const FINE: f64 = 96.0;
/// How long the object may be out of sight, in seconds and in frames at least, before a run ends.
const DOUBTFUL: (f64, usize) = (1.5, 8);
/// How often the look of the object that the next frames must still have is taken anew.
const REFRESH: (f64, usize) = (0.5, 12);
const DEFAULT_CONFIDENCE: f64 = 0.25;
/// How many looks of the object are kept to know it by.
const LOOKS: usize = 5;
/// How alike two frames in a row are while nothing passes in front of the object.
const SMOOTH: f64 = 0.8;
/// What it takes to know it again after it was out of sight.
const AGAIN: f64 = 0.5;
/// What it takes to go on in another place than expected, or to become one of the looks.
const SURE: f64 = 0.7;
const LABEL: &str = "Track Motion";

/// The tracker shown on the Program monitor and used by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerSel {
    pub clip: ClipId,
    pub tracker: u64,
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec =
        |id, label, params, run, journal| CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: has_seq, run, journal, named: NamedKeys::NONE };
    vec![
        spec(
            "tracking.add",
            "Add Tracker",
            r#"{"clip":id?,"name":str?,"center":[x,y]?,"size":[w,h]?,"space":"clip"|"sequence"?,"ellipse":bool?}"#,
            add as fn(&mut Session, &Value) -> _,
            true,
        ),
        spec(
            "tracking.set",
            "Change Tracker",
            r#"{"clip":id?,"tracker":id?,"name":str?,"center":[x,y]?,"size":[w,h]?,"ellipse":bool?,"method":"position|positionRotation|positionScaleRotation"?,"smoothing":pct?,"merge":key?,"begin":bool?}"#,
            set,
            true,
        ),
        spec("tracking.remove", "Delete Tracker", r#"{"clip":id?,"tracker":id?}"#, remove, true),
        spec("tracking.clear", "Clear Tracking", r#"{"clip":id?,"tracker":id?}"#, clear, true),
        spec("tracking.select", "Select Tracker", r#"{"clip":id,"tracker":id}|{"none":true}"#, select, true),
        spec(
            "tracking.start",
            "Track Motion",
            r#"{"clip":id?,"tracker":id?,"direction":"forward"|"backward"?,"from":"playhead"|"last"?,"frames":n?,"minConfidence":0..1?,"wait":bool?}"#,
            start,
            true,
        ),
        spec("tracking.stop", "Stop Tracking", r#"{"clip":id?,"tracker":id?,"discard":bool?}"#, stop, false),
        spec("tracking.correct", "Correct Tracking", r#"{"clip":id?,"tracker":id?,"center":[x,y],"time":ticks?,"merge":key?}"#, correct, true),
        spec(
            "tracking.apply",
            "Link to Tracker",
            r#"{"clip":id?,"tracker":id?,"target":id,"effect":index?,"mask":n?,"position":bool?=true,"scale":bool?=false,"rotation":bool?=false,"time":ticks?}"#,
            apply,
            true,
        ),
        spec("tracking.censor", "Censor Tracked Region", r#"{"clip":id?,"tracker":id?,"style":"mosaic"|"blur"?,"amount":pct?}"#, censor, true),
        spec("tracking.list", "List Trackers", r#"{"clip":id?,"samples":bool?}"#, list, false),
    ]
}

fn point(p: &Value, key: &str, id: &str) -> Result<Option<Vec2>> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let n = |i: usize| v.get(i).and_then(Value::as_f64).filter(|n| n.is_finite());
    match (n(0), n(1)) {
        (Some(x), Some(y)) => Ok(Some(Vec2::new(x, y))),
        _ => Err(bad(id, format!("`{key}` is [x, y] in clip pixels"))),
    }
}

fn size_of(p: &Value, id: &str) -> Result<Option<Vec2>> {
    match point(p, "size", id)? {
        Some(s) if s.x < 4.0 || s.y < 4.0 => Err(bad(id, "the region is at least 4 × 4 pixels")),
        s => Ok(s),
    }
}

fn target_clip(s: &Session, p: &Value, id: &str) -> Result<ClipId> {
    if p.get("clip").is_some_and(|v| !v.is_null()) {
        return clip_p(p, "clip").ok_or_else(|| bad(id, "`clip` must be an integer clip id"));
    }
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let video = |c: ClipId| seq.find_item(c).and_then(|(t, _)| seq.track(t)).is_some_and(|t| t.kind == TrackKind::Video);
    let chosen = s.state.selected_tracker.map(|t| t.clip).filter(|c| video(*c));
    chosen.or_else(|| s.state.selection.iter().copied().find(|c| video(*c))).ok_or_else(|| bad(id, "select a video clip (or pass `clip`)"))
}

fn target(s: &Session, p: &Value, id: &str) -> Result<TrackerSel> {
    let clip = target_clip(s, p, id)?;
    let tracker = if p.get("tracker").is_some_and(|v| !v.is_null()) {
        u64_p(p, "tracker").ok_or_else(|| bad(id, "`tracker` must be an integer tracker id"))?
    } else {
        s.state.selected_tracker.filter(|t| t.clip == clip).map(|t| t.tracker).ok_or_else(|| bad(id, "select a tracker (or pass `tracker`)"))?
    };
    find(s.active_sequence().ok_or(EngineError::NoSequence)?, TrackerSel { clip, tracker })
        .ok_or_else(|| bad(id, format!("no tracker {tracker} on clip {}", clip.0)))?;
    Ok(TrackerSel { clip, tracker })
}

fn find(seq: &Sequence, sel: TrackerSel) -> Option<(&TrackItem, &Tracker)> {
    let (_, it) = seq.find_item(sel.clip)?;
    Some((it, it.trackers.iter().find(|t| t.id == sel.tracker)?))
}

fn find_mut(p: &mut Project, seq: ItemId, sel: TrackerSel) -> Result<&mut Tracker> {
    let (_, it) = p.sequence_mut(seq).ok_or(EngineError::NoSequence)?.find_item_mut(sel.clip).ok_or(filmcraft_edit::EditError::NoItem(sel.clip))?;
    it.trackers.iter_mut().find(|t| t.id == sel.tracker).ok_or_else(|| bad("tracking", "the tracker is gone"))
}

/// Edit one tracker as an undo step, folded with the last one of the same `merge` key.
fn edit(s: &mut Session, p: &Value, label: &str, sel: TrackerSel, f: impl FnOnce(&mut Tracker)) -> Result<()> {
    let seq = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let run = |pr: &mut Project, _: &mut crate::EditorState| {
        f(find_mut(pr, seq, sel)?);
        Ok(())
    };
    if bool_p(p, "begin") == Some(true) {
        s.history.merge_key = None;
    }
    match str_p(p, "merge") {
        Some(key) => s.edit_merged(label, key, run),
        None => s.edit(label, run),
    }
}

/// The time of the media frame shown at timeline time `t`: what is measured belongs to whole frames.
fn frame_time(project: &Project, it: &TrackItem, t: Tick) -> Tick {
    let rate = project.item_rate(it.item);
    rate.tick_of(rate.frame_at(it.source_time_at(t.clamp(it.start, it.end() - Tick(1)))))
}

/// Where the region of tracker `sel` is at timeline time `t`, for the overlay.
pub fn place(s: &Session, sel: TrackerSel, t: Tick) -> Option<TrackSample> {
    let (it, tr) = find(s.active_sequence()?, sel)?;
    Some(tr.place_at(frame_time(&s.project, it, t)))
}

/// The matrix from the tracked clip's pixels to the sequence's at timeline time `t`.
pub fn clip_matrix(s: &Session, clip: ClipId, t: Tick) -> Option<Affine> {
    let seq = s.active_sequence()?;
    let (_, it) = seq.find_item(clip)?;
    matrix(&s.project, seq, it, t)
}

fn matrix(p: &Project, seq: &Sequence, it: &TrackItem, t: Tick) -> Option<Affine> {
    let size = filmcraft_render::source_size(p, it.item)?;
    Some(filmcraft_render::motion_matrix(seq, it, size, filmcraft_render::source_par(p, it.item), it.effect_time_at(t)))
}

/// Whether the clip shows a file that moves: there is nothing to track in an image.
pub fn moves(p: &Project, it: &TrackItem) -> bool {
    p.item(it.item).and_then(|i| i.as_media()).is_some_and(|m| m.info.video.is_some() && !matches!(m.info.kind, filmcraft_media::MediaKind::Still))
}

/// The videos seen at timeline time `t`, the topmost first.
pub fn videos_at(s: &Session, t: Tick) -> impl Iterator<Item = &TrackItem> {
    let tracks = s.active_sequence().map(|q| q.video_tracks.as_slice()).unwrap_or_default();
    tracks.iter().rev().filter(|tr| tr.enabled).filter_map(move |tr| tr.item_at(t)).filter(move |it| {
        let opacity = it.effect("opacity").filter(|e| e.enabled).map_or(100.0, |e| e.f64_at("opacity", it.effect_time_at(t)));
        it.enabled && moves(&s.project, it) && opacity > 0.0
    })
}

/// The video a region around `at` (sequence pixels) belongs to: a selected one that is there, else
/// the topmost.
pub fn video_at(s: &Session, at: Vec2, t: Tick) -> Option<ClipId> {
    let seq = s.active_sequence()?;
    let there = |it: &&TrackItem| {
        let Some((w, h)) = filmcraft_render::source_size(&s.project, it.item) else { return false };
        let q = matrix(&s.project, seq, it, t).and_then(|m| m.inverse()).map(|m| m.apply(at));
        q.is_some_and(|q| q.x >= 0.0 && q.y >= 0.0 && q.x <= f64::from(w) && q.y <= f64::from(h))
    };
    let picked = videos_at(s, t).filter(there).find(|it| s.state.selection.contains(&it.id));
    picked.or_else(|| videos_at(s, t).find(there)).map(|it| it.id)
}

const IMAGE: &str = "an image does not move, so there is nothing to track in it; track the video under it and link the image to that";

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "tracking.add";
    let in_sequence = match str_p(p, "space").unwrap_or("clip") {
        "clip" => false,
        "sequence" => true,
        o => return Err(bad(ID, format!("space `{o}`: clip or sequence"))),
    };
    let ph = s.playhead();
    let frame = s.active_sequence().map(|q| Vec2::new(f64::from(q.settings.width), f64::from(q.settings.height))).ok_or(EngineError::NoSequence)?;
    let clip = if p.get("clip").is_some_and(|v| !v.is_null()) {
        target_clip(s, p, ID)?
    } else {
        // a place in the sequence says which video; without one, a selected video
        let picked = || {
            let q = s.active_sequence()?;
            s.state.selection.iter().copied().find(|c| q.find_item(*c).is_some_and(|(_, it)| moves(&s.project, it)))
        };
        let at = if in_sequence { point(p, "center", ID)? } else { None };
        at.is_none()
            .then(picked)
            .flatten()
            .or_else(|| video_at(s, at.unwrap_or(frame * 0.5), ph))
            .ok_or_else(|| bad(ID, "there is no video there at the playhead"))?
    };
    let seq_id = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let (item, still) = s
        .active_sequence()
        .and_then(|q| q.find_item(clip))
        .map(|(_, it)| (it.item, s.project.item(it.item).is_some_and(|i| i.as_media().is_some()) && !moves(&s.project, it)))
        .ok_or_else(|| bad(ID, "no such clip"))?;
    if still {
        return Err(bad(ID, IMAGE));
    }
    if s.source(item).is_none() {
        return Err(bad(ID, "only a clip with a video file can be tracked"));
    }
    let (w, h) =
        filmcraft_render::source_size(&s.project, item).map(|(w, h)| (f64::from(w), f64::from(h))).ok_or_else(|| bad(ID, "the clip has no picture"))?;
    let (mut center, mut size) = (point(p, "center", ID)?, size_of(p, ID)?);
    let mut side = w.min(h) * 0.2;
    if in_sequence {
        let m = clip_matrix(s, clip, ph).ok_or_else(|| bad(ID, "the clip has no picture"))?;
        let back = m.inverse().ok_or_else(|| bad(ID, "the clip is scaled to nothing"))?;
        let (sx, sy) = (m.a.hypot(m.b), m.c.hypot(m.d));
        center = center.map(|c| back.apply(c));
        size = size.map(|z| Vec2::new((z.x / sx).max(4.0), (z.y / sy).max(4.0)));
        side = (frame.x.min(frame.y) * 0.12 / sx.min(sy)).clamp(4.0, w.min(h));
    }
    let center = center.unwrap_or(Vec2::new(w / 2.0, h / 2.0));
    let size = size.unwrap_or(Vec2::new(side, side));
    let ellipse = bool_p(p, "ellipse").unwrap_or(false);
    let name = str_p(p, "name").map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned);
    let id = s.edit("Add Tracker", move |pr, st| {
        let (_, it) = pr.sequence_mut(seq_id).ok_or(EngineError::NoSequence)?.find_item_mut(clip).ok_or(filmcraft_edit::EditError::NoItem(clip))?;
        let id = it.trackers.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        it.trackers.push(Tracker {
            id,
            name: name.unwrap_or_else(|| format!("Tracker {id}")),
            center,
            size,
            ellipse,
            method: TrackMethod::default(),
            smoothing: 0.0,
            samples: Vec::new(),
        });
        st.selected_tracker = Some(TrackerSel { clip, tracker: id });
        Ok(id)
    })?;
    Ok(json!({"clip": clip.0, "tracker": id}))
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "tracking.set";
    let sel = target(s, p, ID)?;
    let (center, size) = (point(p, "center", ID)?, size_of(p, ID)?);
    let method = match str_p(p, "method") {
        Some(m) => Some(TrackMethod::from_name(m).ok_or_else(|| bad(ID, format!("unknown method `{m}`")))?),
        None => None,
    };
    let smoothing = match f64_p(p, "smoothing") {
        Some(v) if !(0.0..=100.0).contains(&v) => return Err(bad(ID, "`smoothing` is 0 to 100")),
        v => v,
    };
    let measured = s.active_sequence().and_then(|q| find(q, sel)).is_some_and(|(_, t)| !t.samples.is_empty());
    if center.is_some() && measured {
        return Err(bad(ID, "the region was tracked: move it with tracking.correct, or clear the tracking first"));
    }
    let (ellipse, name) = (bool_p(p, "ellipse"), str_p(p, "name").map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned));
    edit(s, p, "Change Tracker", sel, move |t| {
        t.center = center.unwrap_or(t.center);
        t.size = size.unwrap_or(t.size);
        t.ellipse = ellipse.unwrap_or(t.ellipse);
        t.method = method.unwrap_or(t.method);
        t.smoothing = smoothing.unwrap_or(t.smoothing);
        if let Some(name) = name {
            t.name = name;
        }
    })?;
    Ok(Value::Null)
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let sel = target(s, p, "tracking.remove")?;
    let seq_id = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    drop_job(s, sel);
    s.edit("Delete Tracker", move |pr, st| {
        let (_, it) = pr.sequence_mut(seq_id).ok_or(EngineError::NoSequence)?.find_item_mut(sel.clip).ok_or(filmcraft_edit::EditError::NoItem(sel.clip))?;
        it.trackers.retain(|t| t.id != sel.tracker);
        st.selected_tracker = it.trackers.last().map(|t| TrackerSel { clip: sel.clip, tracker: t.id });
        Ok(())
    })?;
    Ok(Value::Null)
}

/// Forget what was measured; the region stays where it is at the playhead.
fn clear(s: &mut Session, p: &Value) -> Result<Value> {
    let sel = target(s, p, "tracking.clear")?;
    drop_job(s, sel);
    let at = place(s, sel, s.playhead());
    edit(s, p, "Clear Tracking", sel, move |t| {
        if let Some(at) = at {
            t.center = at.center;
        }
        t.samples.clear();
    })?;
    Ok(Value::Null)
}

fn select(s: &mut Session, p: &Value) -> Result<Value> {
    if bool_p(p, "none") == Some(true) {
        s.state.selected_tracker = None;
        return Ok(Value::Null);
    }
    s.state.selected_tracker = Some(target(s, p, "tracking.select")?);
    Ok(Value::Null)
}

fn correct(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "tracking.correct";
    let sel = target(s, p, ID)?;
    let center = point(p, "center", ID)?.ok_or_else(|| bad(ID, "need `center`"))?;
    let t = time_p(s, p, "").unwrap_or(s.playhead());
    let (it, _) = s.active_sequence().and_then(|q| find(q, sel)).ok_or(EngineError::NoSequence)?;
    if t < it.start || t >= it.end() {
        return Err(bad(ID, "the playhead is not on the tracked clip"));
    }
    let time = frame_time(&s.project, it, t);
    edit(s, p, "Correct Tracking", sel, move |t| t.correct(time, center))?;
    Ok(Value::Null)
}

// ---------------------------------------------------------------- the job

/// How a run ended: the frames measured and, when the object was lost, why (an interface text).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Tracked(u64),
    Stopped(u64),
    Lost(u64, &'static str),
}

/// The most something seen at these places moved within `gap` frames.
fn went(seen: &std::collections::VecDeque<(i64, Vec2)>, gap: i64) -> f64 {
    let (Some(first), Some(last)) = (seen.front(), seen.back()) else { return 0.0 };
    // seen for less long than that: as if it went on
    let span = (last.0 - first.0).min(gap).max(1);
    let mut from = 0;
    let mut most = 0.0f64;
    for (n, c) in seen {
        while seen.get(from + 1).is_some_and(|(m, _)| n - m >= span) {
            from += 1;
        }
        if let Some((_, was)) = seen.get(from).filter(|(m, _)| n - m >= span) {
            most = most.max((*c - *was).length());
        }
    }
    most * gap as f64 / span as f64
}

/// A running measurement.
pub struct PendingTracking {
    pub job: u64,
    pub target: TrackerSel,
    seq: ItemId,
    samples: Arc<Mutex<Vec<TrackSample>>>,
    outcome: Arc<Mutex<Option<Outcome>>>,
    applied: usize,
    /// The last frame written, to replace older measurements up to the next one.
    last: Option<Tick>,
    epoch: u64,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn start(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "tracking.start";
    let sel = target(s, p, ID)?;
    let seq_id = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let (it, tracker) = s.active_sequence().and_then(|q| find(q, sel)).map(|(i, t)| (i.clone(), t.clone())).ok_or(EngineError::NoSequence)?;
    if s.tracking_jobs.iter().any(|j| j.target == sel) {
        return Err(bad(ID, "this tracker is already running"));
    }
    if !moves(&s.project, &it) && s.project.item(it.item).is_some_and(|i| i.as_media().is_some()) {
        return Err(bad(ID, IMAGE));
    }
    if it.frame_hold.is_some() {
        return Err(bad(ID, "the clip is a held frame: there is no movement to track"));
    }
    let backward = match str_p(p, "direction").unwrap_or("forward") {
        "forward" => false,
        "backward" => true,
        d => return Err(bad(ID, format!("direction `{d}`: forward or backward"))),
    };
    let min_confidence = f64_p(p, "minConfidence").unwrap_or(DEFAULT_CONFIDENCE).clamp(0.0, 1.0);
    let rate = s.project.item_rate(it.item);
    let frame = |t: Tick| rate.frame_at(it.source_time_at(t));
    let (a, b) = (frame(it.start), frame(it.end() - Tick(1)));
    // forward is forward in the timeline, which is backward in the media of a reversed clip
    let back = backward != it.reverse;
    let (lo, hi) = (a.min(b), a.max(b));
    let from = match str_p(p, "from").unwrap_or("playhead") {
        "playhead" => {
            let t = time_p(s, p, "").unwrap_or(s.playhead());
            if t < it.start || t >= it.end() {
                return Err(bad(ID, "the playhead is not on the tracked clip"));
            }
            frame(t)
        }
        "last" => {
            let end = if back { tracker.samples.first() } else { tracker.samples.last() };
            end.map(|e| rate.frame_at(e.time)).ok_or_else(|| bad(ID, "nothing was tracked yet"))?
        }
        f => return Err(bad(ID, format!("from `{f}`: playhead or last"))),
    };
    let room = (if back { from - lo } else { hi - from }).max(0) as u64;
    let steps = u64_p(p, "frames").map_or(room, |n| n.min(room));
    if steps == 0 {
        return Err(bad(ID, if backward { "already at the clip's first frame" } else { "already at the clip's last frame" }));
    }
    let src = s.source(it.item).ok_or_else(|| bad(ID, "the clip has no media to track"))?;
    let (w, h) = filmcraft_render::source_size(&s.project, it.item)
        .map(|(w, h)| (f64::from(w.max(1)), f64::from(h.max(1))))
        .ok_or_else(|| bad(ID, "the clip has no picture"))?;

    let id = s.next_job_id();
    let job = crate::Job::new(id, format!("Track {} ({})", tracker.name, if backward { "backward" } else { "forward" }), crate::JobKind::Other);
    job.progress.total.store(steps, Ordering::Relaxed);
    let samples: Arc<Mutex<Vec<TrackSample>>> = Arc::default();
    let outcome: Arc<Mutex<Option<Outcome>>> = Arc::default();
    let (prog, res, out, end) = (job.progress.clone(), job.result.clone(), samples.clone(), outcome.clone());
    let first = TrackSample { time: rate.tick_of(from), ..tracker.place_at(rate.tick_of(from)) };
    let (outline, method) = (tracker.outline().flatten(0.5), tracker.method);
    let short = (tracker.size.x.min(tracker.size.y) * first.scale).max(1.0);
    let scale = (MAX_WIDTH / w.max(h)).max(FINE / short).min(1.0) as f32;
    let run = move || {
        let t0 = web_time::Instant::now();
        let read = |n: i64| -> Option<(Look, f64)> {
            // the middle of the frame, clear of a neighbour's rounding
            let time = rate.tick_of(n) + Tick(rate.frame_duration().0 / 2);
            let f = src.video_frame(filmcraft_media::FrameRequest { time, scale }).ok()?;
            Some((Look::from_rgba8(f.width as usize, f.height as usize, &f.to_rgba8()), f64::from(f.width) / w))
        };
        let fps = 1.0 / (rate.frame_duration().0 as f64 / filmcraft_time::TICKS_PER_SECOND as f64).max(1e-6);
        let frames = |(seconds, least): (f64, usize)| ((seconds * fps).round() as usize).max(least);
        let (doubtful, refresh) = (frames(DOUBTFUL), frames(REFRESH));
        // from a sighting of the object in one frame to where it is in the next, and how sure that is
        let shape = |k: f64, s: &TrackSample| -> Vec<Vec2> {
            let m = Affine::scale(k, k).then_apply(&s.matrix());
            outline.iter().map(|q| m.apply(*q)).collect()
        };
        let measure = |(a, ka): (&Look, f64), was: &TrackSample, (b, kb): (&Look, f64), t: Tick, to: Vec2, reach: f64| -> Option<TrackSample> {
            let e = Expect { shift: (to - was.center) * kb, reach: reach * kb };
            let Followed { transform, confidence } = follow(a, b, &shape(ka, was), method, e)?;
            let m = Affine::scale(1.0 / kb, 1.0 / kb).then_apply(&transform).then_apply(&Affine::scale(ka, ka));
            Some(TrackSample {
                time: t,
                center: m.apply(was.center),
                scale: was.scale * m.determinant().abs().sqrt(),
                rotation: was.rotation + m.b.atan2(m.a).to_degrees(),
                confidence,
                manual: false,
            })
        };
        // the colours the region was drawn around: whatever its pose, the object keeps most of them
        let mut colours: Option<Palette> = None;
        // clip pixels per frame, once it was seen moving
        let mut speed: Option<Vec2> = None;
        // the frames it was surely seen in lately, and where: what sways in its place does not turn up
        // elsewhere because something passed in front of it
        let mut seen_at: std::collections::VecDeque<(i64, Vec2)> = std::collections::VecDeque::new();
        let (memory, moment) = ((2.0 * fps).ceil() as usize, ((0.07 * fps).round() as i64).max(1));
        let mut done = 0u64;
        let mut stopped = false;
        let mut lost = None;
        // frames in which the object was not recognised, since the last one in which it was
        let mut missed: Vec<Tick> = Vec::new();
        // the last frame the object was seen in, which every new frame is measured against: measuring
        // against a frame in which it is covered would go on with what covers it
        let mut at = first;
        // how it looked when the region was drawn, and the sure looks since: against changing over to
        // something else little by little
        let mut looks: Vec<(Look, f64, TrackSample)> = Vec::new();
        let mut age = 0usize;
        let mut steady = 0usize;
        let mut prev = read(from);
        if prev.is_none() {
            lost = Some("a frame can't be read");
        } else {
            colours = prev.as_ref().map(|(a, k)| a.palette(&shape(*k, &first)));
            looks.extend(read(from).map(|(a, k)| (a, k, first)));
            lock(&out).push(first);
        }
        for step in 1..=steps as i64 {
            let Some((a, ka)) = prev.as_ref() else { break };
            let ka = *ka;
            if prog.cancel.load(Ordering::Relaxed) {
                stopped = true;
                break;
            }
            let n = if back { from - step } else { from + step };
            let Some((b, kb)) = read(n) else {
                lost = Some("a frame can't be read");
                break;
            };
            let (gap, t) = ((missed.len() + 1) as f64, rate.tick_of(n));
            let side = tracker.size.x.max(tracker.size.y) * at.scale;
            // out of sight it goes on as it did, for a moment
            let coast = 0.15 * fps;
            let expected = at.center + speed.unwrap_or(Vec2::ZERO) * (1.0 + coast * (1.0 - (-(gap - 1.0) / coast).exp()));
            // it may be further from there the longer it was out of sight
            let near = if speed.is_some() { (side * 0.6).max(w * 0.06 * (45.0 / fps).min(1.0)) } else { side.max(w * 0.12 * (30.0 / fps).min(1.0)) };
            let reach = (near + w * 0.3 * (gap - 1.0) / fps).min(near.max(w * 0.2));
            // as far as it can have gone, by what was seen of it
            let free = side * 0.35 + 1.5 * went(&seen_at, gap as i64);
            let reach = if missed.is_empty() { reach } else { reach.min(free + (expected - at.center).length()) };
            // it must still look as it did
            let check = |mut x: TrackSample| {
                let to = Affine::scale(kb, kb).then_apply(&x.matrix());
                let like = |(o, ko, was): &(Look, f64, TrackSample)| {
                    let from = Affine::scale(*ko, *ko).then_apply(&was.matrix());
                    from.inverse().and_then(|i| compare(o, &b, &shape(*ko, was), &to.then_apply(&i))).unwrap_or(0.0)
                };
                let like = looks.iter().map(like).fold(0.0, f64::max);
                x.confidence = x.confidence.min(((like - 0.25) / 0.35).clamp(0.0, 1.0));
                if let Some(c) = &colours {
                    let shared = c.shared(&b.palette(&shape(kb, &x)));
                    x.confidence *= ((shared - 0.15) / 0.25).clamp(0.0, 1.0);
                }
                // somewhere it is not expected: never after it was out of sight, else only when there is little doubt
                let off = (x.center - at.center).length();
                // and the further from where it was seen, the surer
                let need = min_confidence + (AGAIN - min_confidence).max(0.0) * (off / (side * 0.35)).min(1.0);
                if (off > free && (!missed.is_empty() || x.confidence < SURE)) || (!missed.is_empty() && x.confidence < need) {
                    x.confidence = 0.0;
                }
                x
            };
            let seen_on = measure((a, ka), &at, (&b, kb), t, expected, reach);
            // frames in a row that went on from the one before without a break
            steady = if seen_on.is_some_and(|x| x.confidence >= SMOOTH) { steady + 1 } else { 0 };
            let mut next = seen_on.map(check);
            // what covers it may already be in its last sighting: go by the looks before that
            for (o, ko, was) in looks.iter().rev() {
                if next.is_some_and(|x| x.confidence >= min_confidence) {
                    break;
                }
                if let Some(x) = measure((o, *ko), was, (&b, kb), t, expected, reach).map(check)
                    && next.is_none_or(|y| x.confidence > y.confidence)
                {
                    next = Some(x);
                }
            }
            if next.is_none() && step == 1 {
                lost = Some("not enough detail inside the region");
                break;
            }
            let next = next.unwrap_or(TrackSample { time: t, confidence: 0.0, manual: false, ..at });
            let sure = next.confidence >= min_confidence;
            if sure && (next.center.x < 0.0 || next.center.y < 0.0 || next.center.x > w || next.center.y > h) {
                lost = Some("it left the picture");
                break;
            }
            if sure {
                let mut out = lock(&out);
                // between two sightings it went, as far as anyone can tell, straight
                for t in missed.drain(..) {
                    let u = (t - at.time).0 as f64 / (next.time - at.time).0 as f64;
                    out.push(TrackSample { time: t, confidence: 0.0, ..at.toward(&next, u) });
                    done += 1;
                }
                out.push(next);
                done += 1;
            } else {
                missed.push(next.time);
                if missed.len() >= doubtful || step == steps as i64 {
                    lost = Some("it was covered or changed too much");
                    break;
                }
            }
            prog.done.store(step as u64, Ordering::Relaxed);
            *lock(&prog.status) = format!("Frame {step} of {steps} · {:.0}% sure", next.confidence * 100.0);
            if sure {
                if seen_at.is_empty() {
                    seen_at.push_back((0, at.center));
                }
                seen_at.push_back((step, next.center));
                if seen_at.len() > memory {
                    seen_at.pop_front();
                }
                let since = seen_at.iter().rev().find(|(n, _)| step - n >= moment).or(seen_at.front());
                speed = since.map(|(n, c)| (next.center - *c) * (1.0 / (step - n).max(1) as f64));
                let seen = prev.replace((b, kb));
                age += 1;
                // a new look when it is the known object without a doubt, or when it changed its pose little by little
                let known = age >= refresh && at.confidence >= SURE;
                let posed = age >= refresh / 4 && steady > refresh / 4 && at.confidence < SURE;
                if (known || posed)
                    && let Some((a, ka)) = seen
                {
                    // the first one stays, the oldest of the others makes room
                    if looks.len() >= LOOKS {
                        looks.remove(1);
                    }
                    looks.push((a, ka, at));
                    age = 0;
                }
                at = next;
            }
        }
        let seconds = t0.elapsed().as_secs_f64();
        *lock(&prog.status) = match (&lost, stopped) {
            (Some(why), _) => format!("Lost after {done} frame(s): {why}"),
            (None, true) => format!("Stopped after {done} frame(s)"),
            (None, false) => format!("Tracked {done} frame(s) in {seconds:.1}s"),
        };
        *lock(&end) = Some(match (lost, stopped) {
            (Some(why), _) => Outcome::Lost(done, why),
            (None, true) => Outcome::Stopped(done),
            (None, false) => Outcome::Tracked(done),
        });
        *lock(&res) = Some(match lost {
            Some(why) => Err(format!("Lost after {done} frame(s): {why}")),
            None => Ok(filmcraft_export::Report { frames: done, seconds, render_fps: done as f64 / seconds.max(1e-6), ..Default::default() }),
        });
        prog.finished.store(true, Ordering::Relaxed);
    };
    let run = crate::export_tools::guard_job(job.progress.clone(), job.result.clone(), run);
    s.jobs.push(job);
    s.tracking_notes.retain(|(t, _)| *t != sel);
    s.tracking_jobs.push(PendingTracking { job: id, target: sel, seq: seq_id, samples, outcome, applied: 0, last: None, epoch: s.document_epoch });
    if bool_p(p, "wait").unwrap_or(false) || cfg!(target_arch = "wasm32") {
        run();
        poll(s);
    } else {
        crate::export_tools::spawn_job(s, id, "photomesa-tracking", run)?;
    }
    let status = s.jobs.iter().find(|j| j.id == id).map_or(Value::Null, crate::Job::to_json);
    Ok(json!({"job": id, "frames": steps, "status": status}))
}

fn cancel(s: &Session, job: u64) {
    if let Some(j) = s.jobs.iter().find(|j| j.id == job) {
        j.progress.cancel.store(true, Ordering::Relaxed);
    }
}

/// End the run of `sel` without taking anything more from it.
fn drop_job(s: &mut Session, sel: TrackerSel) -> Option<PendingTracking> {
    let i = s.tracking_jobs.iter().position(|j| j.target == sel)?;
    let j = s.tracking_jobs.remove(i);
    cancel(s, j.job);
    Some(j)
}

/// Stop a run. What was measured stays, and `"from": "last"` goes on from there; `discard` takes it back.
fn stop(s: &mut Session, p: &Value) -> Result<Value> {
    let sel = target(s, p, "tracking.stop")?;
    poll(s);
    let Some(i) = s.tracking_jobs.iter().position(|j| j.target == sel) else { return Ok(json!({"stopped": false})) };
    if bool_p(p, "discard") == Some(true) {
        let key = key(s.tracking_jobs[i].job);
        drop_job(s, sel);
        // the run's own step is undone while nothing else was edited since
        if s.history.merge_key.as_deref() == Some(key.as_str()) {
            s.undo();
        } else {
            return Err(bad("tracking.stop", "stopped; the project was edited meanwhile, so use Undo to take the tracking back"));
        }
    } else {
        cancel(s, s.tracking_jobs[i].job);
    }
    Ok(json!({"stopped": true}))
}

fn key(job: u64) -> String {
    format!("tracking-{job}")
}

/// Cancel and forget every run: the project is being replaced.
pub fn discard_jobs(s: &mut Session) {
    for j in std::mem::take(&mut s.tracking_jobs) {
        cancel(s, j.job);
    }
}

/// Write new measurements into the project (one undo step per run) and forget finished runs. Called
/// with [`crate::masks::poll`].
pub fn poll(s: &mut Session) {
    let mut i = 0;
    while i < s.tracking_jobs.len() {
        let j = &s.tracking_jobs[i];
        let (id, sel, seq, last) = (j.job, j.target, j.seq, j.last);
        // before the samples are read: a run that ends in between is seen as ended next time
        let finished = s.jobs.iter().find(|j| j.id == id).is_none_or(|j| j.progress.finished.load(Ordering::Relaxed));
        let new = lock(&j.samples).get(j.applied..).unwrap_or_default().to_vec();
        // an Undo during the run takes back what it wrote: that ends it
        let kept = last
            .is_none_or(|t| s.project.sequence(seq).and_then(|q| find(q, sel)).is_some_and(|(_, tr)| tr.samples.binary_search_by_key(&t, |x| x.time).is_ok()));
        if j.epoch != s.document_epoch || !kept {
            cancel(s, id);
            s.tracking_jobs.remove(i);
            continue;
        }
        if let Some(newest) = new.last().map(|x| x.time) {
            let count = new.len();
            let r = s.edit_merged(LABEL, &key(id), move |pr, _| {
                let t = find_mut(pr, seq, sel)?;
                let (a, b) = (last.unwrap_or(new[0].time), newest);
                t.samples.retain(|x| x.time < a.min(b) || x.time > a.max(b) || Some(x.time) == last);
                for x in new {
                    t.put(x);
                }
                Ok(())
            });
            if r.is_err() {
                cancel(s, id);
                s.tracking_jobs.remove(i);
                continue;
            }
            let j = &mut s.tracking_jobs[i];
            j.applied += count;
            j.last = Some(newest);
        }
        if finished {
            let j = s.tracking_jobs.remove(i);
            if let Some(o) = *lock(&j.outcome) {
                s.tracking_notes.push((j.target, o));
            }
        } else {
            i += 1;
        }
    }
}

// ---------------------------------------------------------------- using it

/// The frames to keep so that straight lines between them stay within `tolerance` of all of `values`.
fn thin(times: &[Tick], values: &[[f64; 4]], tolerance: [f64; 4]) -> Vec<usize> {
    let n = times.len();
    if n < 3 {
        return (0..n).collect();
    }
    let mut keep = vec![false; n];
    (keep[0], keep[n - 1]) = (true, true);
    let mut spans = vec![(0, n - 1)];
    while let Some((a, b)) = spans.pop() {
        let whole = (times[b] - times[a]).0 as f64;
        let mut worst = (1.0, 0);
        for i in a + 1..b {
            let u = if whole == 0.0 { 0.0 } else { (times[i] - times[a]).0 as f64 / whole };
            for k in 0..4 {
                let off = (values[a][k] + (values[b][k] - values[a][k]) * u - values[i][k]).abs() / tolerance[k];
                if off > worst.0 {
                    worst = (off, i);
                }
            }
        }
        if worst.1 != 0 {
            keep[worst.1] = true;
            spans.extend([(a, worst.1), (worst.1, b)]);
        }
    }
    (0..n).filter(|i| keep[*i]).collect()
}

/// How the tracked region moves in the sequence against where it is at `reference`: per frame, a
/// place, a size and a turn.
struct Path {
    /// Timeline times, one per sequence frame.
    times: Vec<Tick>,
    /// x, y (sequence pixels), size (1 at the reference), turn (degrees, 0 at the reference).
    values: Vec<[f64; 4]>,
    reference: usize,
}

#[derive(Clone, Copy)]
struct Follow {
    position: bool,
    scale: bool,
    rotation: bool,
}

impl Path {
    /// Over the part of the sequence where the tracked clip, its measurement and `target` all are.
    fn new(p: &Project, seq: &Sequence, sel: TrackerSel, target: &TrackItem, reference: Tick, id: &str) -> Result<Path> {
        let (it, tracker) = find(seq, sel).ok_or_else(|| bad(id, "no such tracker"))?;
        let (Some(first), Some(last)) = (tracker.samples.first(), tracker.samples.last()) else { return Err(bad(id, "track the region first")) };
        if tracker.samples.len() < 2 {
            return Err(bad(id, "track the region first"));
        }
        let (first, last) = (first.time, last.time);
        let tracker = tracker.smoothed();
        let rate = seq.settings.frame_rate;
        let (from, to) = (it.start.max(target.start), it.end().min(target.end()));
        let mut out = Path { times: Vec::new(), values: Vec::new(), reference: 0 };
        let mut turn = 0.0f64;
        for n in rate.frame_at(from)..=rate.frame_at((to - Tick(1)).max(from)) {
            let t = rate.tick_of(n).max(from);
            if t >= to {
                break;
            }
            let mt = frame_time(p, it, t);
            if mt < first || mt > last {
                continue;
            }
            let (Some(m), Some(sample)) = (matrix(p, seq, it, t), tracker.sample_at(mt)) else { continue };
            let m = m.then_apply(&sample.matrix());
            let mut r = m.b.atan2(m.a).to_degrees();
            r += ((turn - r) / 360.0).round() * 360.0;
            turn = r;
            if t <= reference {
                out.reference = out.times.len();
            }
            out.times.push(t);
            out.values.push([m.e, m.f, m.determinant().abs().sqrt(), r]);
        }
        let Some([_, _, size, turn]) = out.values.get(out.reference).copied() else {
            return Err(bad(id, "the tracked part and the clip to link are not at the same time in the timeline"));
        };
        for v in &mut out.values {
            v[2] /= size.max(1e-9);
            v[3] -= turn;
        }
        Ok(out)
    }

    /// The movement since the reference at frame `i`, in sequence pixels.
    fn since(&self, i: usize, f: Follow) -> Affine {
        let ([x0, y0, ..], [x, y, size, turn]) = (self.values[self.reference], self.values[i]);
        let (origin, at) = (Vec2::new(x0, y0), Vec2::new(x, y));
        let size = if f.scale { size } else { 1.0 };
        Affine::motion(if f.position { at } else { origin }, Vec2::new(size, size), if f.rotation { turn } else { 0.0 }, origin)
    }
}

/// Replace what `param` does with `values` at the frames that matter.
fn write(param: &mut Param, times: &[Tick], values: &[[f64; 4]], tolerance: [f64; 4], make: impl Fn(usize) -> ParamValue) -> usize {
    let keep = thin(times, values, tolerance);
    param.keyframes.clear();
    // one keyframe says it all when nothing moves
    let still = keep.len() == 2 && values[keep[0]].iter().zip(&values[keep[1]]).zip(tolerance).all(|((a, b), t)| (a - b).abs() <= t);
    let count = if still { 1 } else { keep.len() };
    for i in keep.into_iter().take(count) {
        param.put_keyframe(times[i], make(i));
    }
    if let Some(k) = param.keyframes.first() {
        param.value = k.value.clone();
    }
    count
}

fn write_motion(path: &Path, seq: &Sequence, target: &TrackItem, f: Follow, id: &str) -> Result<(filmcraft_project::EffectInstance, usize)> {
    let motion = target.effect("motion").ok_or_else(|| bad(id, "the clip to link has no Motion"))?;
    let times: Vec<Tick> = path.times.iter().map(|t| target.effect_time_at(*t)).collect();
    if times.len() > 1 && times[0] == times[times.len() - 1] {
        return Err(bad(id, "the clip to link holds its animation still (Hold Filters)"));
    }
    let t0 = times[path.reference];
    let mut out = motion.clone();
    out.enabled = true;
    let mut p0 = motion.vec2_at("position", t0);
    if !p0.x.is_finite() || !p0.y.is_finite() {
        p0 = Vec2::new(f64::from(seq.settings.width) / 2.0, f64::from(seq.settings.height) / 2.0);
    }
    let mut keys = 0;
    let mut put = |name: &str, tolerance: f64, value: &dyn Fn(usize) -> Vec2, point: bool| {
        let values: Vec<[f64; 4]> = (0..times.len()).map(value).map(|v| [v.x, v.y, 0.0, 0.0]).collect();
        if let Some(param) = out.param_mut(name) {
            keys += write(param, &times, &values, [tolerance, tolerance, 1.0, 1.0], |i| {
                let v = value(i);
                if point { ParamValue::Vec2(v) } else { ParamValue::Float(v.x) }
            });
        }
    };
    if f.position || f.scale || f.rotation {
        // a clip that turns or grows does so around the object, not around itself
        put("position", 0.15, &|i| path.since(i, f).apply(p0), true);
    }
    if f.scale {
        for name in ["scale", "scale_width"] {
            let s0 = motion.f64_at(name, t0);
            if s0.is_finite() {
                put(name, 0.05, &|i| Vec2::new(s0 * path.values[i][2], 0.0), false);
            }
        }
    }
    if f.rotation {
        let r0 = motion.f64_at("rotation", t0);
        let r0 = if r0.is_finite() { r0 } else { 0.0 };
        put("rotation", 0.05, &|i| Vec2::new(r0 + path.values[i][3], 0.0), false);
    }
    Ok((out, keys))
}

fn write_mask(p: &Project, seq: &Sequence, path: &Path, target: &TrackItem, mask: &mut Mask, f: Follow, id: &str) -> Result<usize> {
    let times: Vec<Tick> = path.times.iter().map(|t| target.effect_time_at(*t)).collect();
    let place = |i: usize| matrix(p, seq, target, path.times[i]).ok_or_else(|| bad(id, "the clip has no picture"));
    let drawn = mask.path_at(times[path.reference]).transformed(&place(path.reference)?);
    let mut shapes: Vec<MaskPath> = Vec::with_capacity(times.len());
    for i in 0..times.len() {
        let back = place(i)?.inverse().ok_or_else(|| bad(id, "the clip is scaled to nothing"))?;
        shapes.push(drawn.transformed(&back.then_apply(&path.since(i, f))));
    }
    // two far points of a shape that only moves, turns and grows say where all of it is
    let values: Vec<[f64; 4]> = shapes
        .iter()
        .map(|s| {
            let at = |i: usize| s.vertices.get(i).map_or(Vec2::ZERO, |v| v.p);
            let (a, b) = (at(0), at(s.vertices.len() / 2));
            [a.x, a.y, b.x, b.y]
        })
        .collect();
    Ok(write(&mut mask.path, &times, &values, [0.25; 4], |i| ParamValue::Path(shapes[i].clone())))
}

fn reference_time(s: &Session, p: &Value) -> Tick {
    time_p(s, p, "").unwrap_or(s.playhead())
}

/// Make a clip, or a mask, follow the tracked region from where it is at the playhead.
fn apply(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "tracking.apply";
    let sel = target(s, p, ID)?;
    let to = clip_p(p, "target").ok_or_else(|| bad(ID, "need `target`, the clip to link"))?;
    let on = |k: &str, default: bool| bool_p(p, k).unwrap_or(default);
    let f = Follow { position: on("position", true), scale: on("scale", false), rotation: on("rotation", false) };
    if !(f.position || f.scale || f.rotation) {
        return Err(bad(ID, "choose position, scale or rotation"));
    }
    let seq_id = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let project = s.project.clone();
    let seq = project.sequence(seq_id).ok_or(EngineError::NoSequence)?;
    let (track, item) = seq.find_item(to).ok_or_else(|| bad(ID, "no such clip to link"))?;
    if seq.track(track).is_none_or(|t| t.kind != TrackKind::Video) {
        return Err(bad(ID, "only a video, image, text or graphic clip can follow"));
    }
    let path = Path::new(&project, seq, sel, item, reference_time(s, p), ID)?;
    let (effect, instance, keys) = if let Some(m) = u64_p(p, "mask") {
        let e =
            u64_p(p, "effect").and_then(|e| usize::try_from(e).ok()).filter(|e| *e < item.effects.len()).ok_or_else(|| bad(ID, "`mask` needs its `effect`"))?;
        let mut instance = item.effects[e].clone();
        let mask = usize::try_from(m).ok().and_then(|m| instance.masks.get_mut(m)).ok_or_else(|| bad(ID, "no such mask"))?;
        let keys = write_mask(&project, seq, &path, item, mask, f, ID)?;
        (e, instance, keys)
    } else {
        if to == sel.clip {
            return Err(bad(ID, "the tracked clip can't follow itself; choose a clip above it"));
        }
        let e = item.effects.iter().position(|e| e.effect == "motion").ok_or_else(|| bad(ID, "the clip to link has no Motion"))?;
        let (instance, keys) = write_motion(&path, seq, item, f, ID)?;
        (e, instance, keys)
    };
    s.edit("Link to Tracker", move |pr, _| {
        let (_, it) = pr.sequence_mut(seq_id).ok_or(EngineError::NoSequence)?.find_item_mut(to).ok_or(filmcraft_edit::EditError::NoItem(to))?;
        it.effects[effect] = instance;
        Ok(())
    })?;
    Ok(json!({"target": to.0, "frames": path.times.len(), "keyframes": keys}))
}

/// Hide the tracked region under a mosaic or a blur whose mask follows it.
fn censor(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "tracking.censor";
    let sel = target(s, p, ID)?;
    let amount = f64_p(p, "amount").unwrap_or(50.0).clamp(1.0, 100.0) / 100.0;
    let style = str_p(p, "style").unwrap_or("mosaic");
    let effect = match style {
        "mosaic" => "mosaic",
        "blur" => "gaussian_blur",
        o => return Err(bad(ID, format!("style `{o}`: mosaic or blur"))),
    };
    let seq_id = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let project = s.project.clone();
    let seq = project.sequence(seq_id).ok_or(EngineError::NoSequence)?;
    let (item, tracker) = find(seq, sel).ok_or_else(|| bad(ID, "no such tracker"))?;
    let path = Path::new(&project, seq, sel, item, reference_time(s, p), ID)?;
    let (w, h) = filmcraft_render::source_size(&project, item.item).ok_or_else(|| bad(ID, "the clip has no picture"))?;
    let mut instance = filmcraft_project::find_effect(effect).ok_or_else(|| bad(ID, "the effect is missing"))?.instance();
    filmcraft_project::resolve_auto_points(&mut instance, (w, h), (w, h));
    let small = tracker.size.x.min(tracker.size.y);
    let mut set = |id: &str, v: ParamValue| {
        if let Some(param) = instance.param_mut(id) {
            param.value = v;
        }
    };
    if style == "mosaic" {
        // blocks from a tenth to half of the region
        let block = (small * (0.1 + 0.4 * amount)).max(2.0);
        set("horizontal", ParamValue::Float((f64::from(w) / block).round().max(1.0)));
        set("vertical", ParamValue::Float((f64::from(h) / block).round().max(1.0)));
    } else {
        set("blurriness", ParamValue::Float((small * (0.1 + 0.9 * amount)).round()));
        set("repeat_edge", ParamValue::Bool(true));
    }
    // a little wider than the region, so no edge of it shows; drawn at the reference frame, where the region is measured
    let at =
        path.times.get(path.reference).map(|t| tracker.smoothed().place_at(frame_time(&project, item, *t))).ok_or_else(|| bad(ID, "track the region first"))?;
    let mut mask = Mask::new(tracker.name.clone(), tracker.outline().transformed(&at.matrix().then_apply(&Affine::scale(1.06, 1.06))));
    let all = Follow { position: true, scale: true, rotation: true };
    let keys = write_mask(&project, seq, &path, item, &mut mask, all, ID)?;
    instance.masks.push(mask);
    let clip = sel.clip;
    let index = s.edit("Censor Tracked Region", move |pr, _| {
        let (_, it) = pr.sequence_mut(seq_id).ok_or(EngineError::NoSequence)?.find_item_mut(clip).ok_or(filmcraft_edit::EditError::NoItem(clip))?;
        it.effects.push(instance);
        Ok(it.effects.len() - 1)
    })?;
    Ok(json!({"clip": clip.0, "effect": index, "frames": path.times.len(), "keyframes": keys}))
}

/// The trackers of a clip, or of the whole sequence.
fn list(s: &mut Session, p: &Value) -> Result<Value> {
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let (only, samples, now) = (clip_p(p, "clip"), bool_p(p, "samples") == Some(true), s.playhead());
    let mut out = Vec::new();
    for it in seq.video_tracks.iter().flat_map(|t| &t.items).filter(|i| only.is_none_or(|c| c == i.id)) {
        for t in &it.trackers {
            let sel = TrackerSel { clip: it.id, tracker: t.id };
            let at = t.place_at(frame_time(&s.project, it, now));
            let job = s.tracking_jobs.iter().find(|j| j.target == sel).and_then(|j| s.jobs.iter().find(|x| x.id == j.job));
            let mut v = json!({
                "clip": it.id.0, "tracker": t.id, "name": t.name, "size": [t.size.x, t.size.y], "ellipse": t.ellipse,
                "method": t.method.label(), "smoothing": t.smoothing, "frames": t.samples.len(),
                "from": t.samples.first().map(|x| x.time.0), "to": t.samples.last().map(|x| x.time.0),
                "center": [at.center.x, at.center.y], "scale": at.scale, "rotation": at.rotation, "confidence": at.confidence,
                "selected": s.state.selected_tracker == Some(sel),
                "running": job.map(crate::Job::to_json),
            });
            if samples {
                v["samples"] = json!(t.samples);
            }
            out.push(v);
        }
    }
    Ok(json!({"trackers": out}))
}
