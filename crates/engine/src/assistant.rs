//! PhotoMesa: what the AI assistant remembers and what it may know of the project.
//!
//! | Id | What |
//! |---|---|
//! | `assistant.context` | the summary of the edit a question carries, exactly as it is sent |
//! | `assistant.set` | turns the assistant on or off, lets it edit or not, and picks quick or thorough answers |
//! | `assistant.clear` | forgets the conversation |
//!
//! The assistant is off until the user turns it on, and only talks until the user lets it edit; what
//! it may do then is in [`crate::assistant_actions`]. The summary holds what the user allowed: the
//! structure of the edit, its titles and captions, file names without their folders, and the
//! sequence's settings. No picture, sound or path is ever in it.
//!
//! The choice and the conversation are `assistant.json` in the data directory, not in the project,
//! so a project handed to someone else carries no chat.

use std::path::{Path, PathBuf};

use filmcraft_project::{EffectInstance, ItemId, ItemKind, ParamValue, Track, TrackItem};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, always, bad, bool_p};
use crate::{Result, Session};

const FILE: &str = "assistant.json";
const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_MESSAGES: usize = 200;
/// Clips and captions the summary lists before it only counts.
const MAX_CLIPS: usize = 150;
const MAX_CAPTIONS: usize = 80;
const MAX_TEXT: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Who {
    User,
    Assistant,
    /// A note of the program itself: a failure or a stop.
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub who: Who,
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssistantState {
    #[serde(skip)]
    dir: Option<PathBuf>,
    pub enabled: bool,
    pub thorough: bool,
    /// It may edit the project, through `assistant_actions` only.
    pub edits: bool,
    pub messages: Vec<Message>,
    /// The provider's id of the conversation these messages are.
    pub conversation: Option<String>,
    /// Which instructions that conversation started with; others are sent again.
    pub briefed: Option<String>,
}

impl AssistantState {
    pub fn set_dir(&mut self, data_dir: &Path) {
        use std::io::Read as _;
        let mut bytes = Vec::new();
        let read = std::fs::File::open(data_dir.join(FILE)).and_then(|f| f.take(MAX_FILE).read_to_end(&mut bytes));
        // unreadable means off and empty: never on by accident
        *self = read.ok().and_then(|_| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        self.dir = Some(data_dir.to_path_buf());
    }

    pub fn save(&self) -> std::result::Result<(), String> {
        let Some(dir) = &self.dir else { return Ok(()) };
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let _ = std::fs::create_dir_all(dir);
        filmcraft_format::atomic_write(&dir.join(FILE), &bytes).map_err(|e| e.to_string())
    }

    pub fn say(&mut self, who: Who, text: impl Into<String>) {
        self.messages.push(Message { who, text: text.into() });
        let over = self.messages.len().saturating_sub(MAX_MESSAGES);
        self.messages.drain(..over);
    }
}

/// `s` without any folder: a clip can be named after the path it came from.
pub(crate) fn file_name(s: &str) -> String {
    let last = s.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default();
    // "and/or" is a title, not a path
    let path = s.contains(":\\") || s.contains(":/") || s.starts_with(['/', '\\', '~']) || s.matches(['/', '\\']).count() > 1;
    short(if path { last } else { s })
}

fn short(s: &str) -> String {
    let mut out: String = s.chars().take(MAX_TEXT).collect();
    if out.len() < s.len() {
        out.push('…');
    }
    out
}

pub(crate) fn secs(t: filmcraft_time::Tick) -> f64 {
    (t.seconds() * 1000.0).round() / 1000.0
}

fn effect(e: &EffectInstance, it: &TrackItem) -> Option<Value> {
    let animated: Vec<Value> = e
        .params
        .iter()
        .filter(|(_, p)| !p.keyframes.is_empty())
        .map(|(id, p)| {
            // on the clip's own clock, as the user counts
            let at: Vec<f64> = p.keyframes.iter().take(40).map(|k| secs(k.time - it.source_in)).collect();
            let curves: std::collections::BTreeSet<&str> = p.keyframes.iter().filter_map(|k| k.curve.as_ref()).map(|c| c.name.as_str()).collect();
            json!({"parameter": id, "keyframes": p.keyframes.len(), "clipSeconds": at, "curves": curves})
        })
        .collect();
    let text = match e.params.get("text").map(|p| &p.value) {
        Some(ParamValue::Text(t)) if !t.trim().is_empty() => Some(short(t)),
        _ => None,
    };
    let stock = matches!(e.effect.as_str(), "motion" | "opacity" | "time_remap" | "volume" | "channel_volume" | "panner");
    if stock && animated.is_empty() {
        return None;
    }
    let mut v = json!({"effect": e.def().map_or(e.effect.as_str(), |d| d.name)});
    if !e.enabled {
        v["off"] = json!(true);
    }
    if !animated.is_empty() {
        v["animated"] = json!(animated);
    }
    if let Some(t) = text {
        v["text"] = json!(t);
    }
    Some(v)
}

fn kind_of(s: &Session, id: ItemId) -> &'static str {
    match s.project.item(id).map(|i| &i.kind) {
        Some(ItemKind::Media(_)) => "media",
        Some(ItemKind::Sequence(_)) => "nested sequence",
        Some(ItemKind::Subclip { .. }) => "subclip",
        _ => "other",
    }
}

/// One clip as the assistant reads it.
pub(crate) fn track_row(s: &Session, it: &TrackItem) -> Value {
    let mut v = json!({
        "id": it.id.0,
        "name": file_name(&it.name),
        "kind": kind_of(s, it.item),
        "start": secs(it.start),
        "seconds": secs(it.duration),
    });
    if s.state.selection.contains(&it.id) {
        v["selected"] = json!(true);
    }
    if (it.speed - 1.0).abs() > 1e-9 {
        v["speed"] = json!(it.speed);
    }
    if !it.enabled {
        v["off"] = json!(true);
    }
    let effects: Vec<Value> = it.effects.iter().filter_map(|e| effect(e, it)).collect();
    if !effects.is_empty() {
        v["effects"] = json!(effects);
    }
    v
}

fn track(s: &Session, t: &Track, room: &mut usize) -> Value {
    let taken = t.items.len().min(*room);
    *room -= taken;
    let clips: Vec<Value> = t.items[..taken].iter().map(|it| track_row(s, it)).collect();
    let mut v = json!({"track": file_name(&t.name), "clips": clips});
    if taken < t.items.len() {
        v["clipsNotListed"] = json!(t.items.len() - taken);
    }
    v
}

/// The summary of the edit that goes with a question.
pub fn context(s: &Session) -> Value {
    let sequences: Vec<String> = s.project.items.values().filter(|i| matches!(i.kind, ItemKind::Sequence(_))).take(60).map(|i| file_name(&i.name)).collect();
    let mut out = json!({
        "project": file_name(&s.project.name),
        "sequences": sequences,
        "keyframesTakeCurve": s.motion.default_curve,
    });
    let Some(seq) = s.active_sequence() else { return out };
    let mut room = MAX_CLIPS;
    let captions: Vec<Value> = seq
        .caption_tracks
        .iter()
        .flat_map(|t| &t.captions)
        .take(MAX_CAPTIONS)
        .map(|c| json!({"start": secs(c.start), "seconds": secs(c.duration), "text": short(&c.text)}))
        .collect();
    out["openSequence"] = json!({
        "name": s.state.active_sequence.and_then(|id| s.project.item(id)).map(|i| file_name(&i.name)),
        "width": seq.settings.width,
        "height": seq.settings.height,
        "framesPerSecond": seq.settings.frame_rate.as_f64(),
        "seconds": secs(seq.duration()),
        "playheadSeconds": secs(s.playhead()),
        "video": seq.video_tracks.iter().map(|t| track(s, t, &mut room)).collect::<Vec<_>>(),
        "audio": seq.audio_tracks.iter().map(|t| track(s, t, &mut room)).collect::<Vec<_>>(),
        "captions": captions,
    });
    out
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let mut next = s.assistant.clone();
    next.enabled = bool_p(p, "enabled").unwrap_or(next.enabled);
    next.thorough = bool_p(p, "thorough").unwrap_or(next.thorough);
    next.edits = bool_p(p, "edits").unwrap_or(next.edits);
    next.save().map_err(|e| bad("assistant.set", e))?;
    s.assistant = next;
    Ok(json!({"enabled": s.assistant.enabled, "thorough": s.assistant.thorough, "edits": s.assistant.edits}))
}

fn clear(s: &mut Session, _: &Value) -> Result<Value> {
    let mut next = s.assistant.clone();
    next.messages.clear();
    next.conversation = None;
    next.briefed = None;
    next.save().map_err(|e| bad("assistant.clear", e))?;
    s.assistant = next;
    Ok(json!({}))
}

pub fn commands() -> Vec<CommandSpec> {
    let c = |id, label, params, run| CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: always, run, journal: false, named: NamedKeys::NONE };
    vec![
        c("assistant.context", "What the Assistant Sees", "{}", |s, _| Ok(context(s))),
        c("assistant.set", "AI Assistant Settings", r#"{"enabled":bool?,"thorough":bool?,"edits":bool?}"#, set),
        c("assistant.clear", "New Assistant Conversation", "{}", clear),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_names_the_edit_and_never_a_folder() {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        s.execute("graphics.newText", json!({"text": "Olá do título", "newClip": true, "track": 1, "time": 0, "seconds": 2})).unwrap();
        let clip = s.active_sequence().unwrap().video_tracks[0].items[0].id;
        s.execute("timeline.select", json!({"clips": [clip.0]})).unwrap();
        s.execute("effects.setParam", json!({"clip": clip.0, "effect": "motion", "param": "scale", "value": 50, "keyframe": true})).unwrap();
        let id = s.state.active_sequence.unwrap();
        let seq = std::sync::Arc::make_mut(&mut s.project).sequence_mut(id).unwrap();
        seq.video_tracks[0].items[0].name = r"C:\Users\someone\Private\trip.mp4".into();
        let v = context(&s);
        let text = v.to_string();
        assert!(text.contains("trip.mp4") && !text.contains("Private") && !text.contains("someone"), "{text}");
        assert!(text.contains("Olá do título"));
        let first = &v["openSequence"]["video"][0]["clips"][0];
        assert_eq!((&first["selected"], &first["effects"][0]["animated"][0]["parameter"]), (&json!(true), &json!("scale")));
    }

    #[test]
    fn only_paths_lose_their_front() {
        for (given, want) in [("/home/a/b.mov", "b.mov"), (r"\\server\share\c.wav", "c.wav"), ("~/x.png", "x.png"), ("Sim e/ou não", "Sim e/ou não")] {
            assert_eq!(file_name(given), want);
        }
    }

    #[test]
    fn it_starts_off_and_remembers_the_choice() {
        let dir = std::env::temp_dir().join(format!("photomesa-assistant-state-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut a = AssistantState::default();
        a.set_dir(&dir);
        assert!(!a.enabled);
        a.enabled = true;
        a.say(Who::User, "oi");
        a.save().unwrap();
        let mut b = AssistantState::default();
        b.set_dir(&dir);
        assert!(b.enabled && b.messages.len() == 1);
        std::fs::write(dir.join(FILE), "{damaged").unwrap();
        b.set_dir(&dir);
        assert!(!b.enabled, "a damaged file leaves it off");
        std::fs::remove_file(dir.join(FILE)).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
