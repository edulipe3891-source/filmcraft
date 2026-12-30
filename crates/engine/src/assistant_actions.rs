//! PhotoMesa: the edits the AI assistant may make.
//!
//! The model never gets a tool. It writes the actions it wants in a fenced block of its answer
//! ([`parse`]); the program checks each one against what is listed here ([`check`]) and runs it
//! itself ([`run`]). What is not listed does not exist for it: files, export, saving, settings,
//! shortcuts, other programs and the assistant's own switches.
//!
//! The `look.*` actions only read: the clips of a stretch, one clip, the project's items, and the
//! parameters of a command.

use std::sync::Arc;

use filmcraft_project::{ClipId, ItemKind, ParamValue};
use filmcraft_time::Tick;
use serde_json::{Map, Value, json};

use crate::assistant::{file_name, secs, track_row};
use crate::commands::{CommandSpec, command_specs, find};
use crate::{EngineError, Result, Session};

/// The language tag of the block that holds actions.
pub const FENCE: &str = "```photomesa";
/// Actions of one block; the rest is refused, so an answer can't flood the edit.
pub const MAX_ACTIONS: usize = 60;
const MAX_REPLY: usize = 6000;
const MAX_LISTED: usize = 200;

const GROUPS: [&str; 19] = [
    "captions",
    "clip",
    "edit",
    "effects",
    "essentialSound",
    "graphics",
    "lumetri",
    "markers",
    "masks",
    "mixer",
    "motion",
    "multicam",
    "playhead",
    "presets",
    "sequence",
    "source",
    "timeline",
    "tracking",
    "trim",
];
/// Allowed outside those groups.
const ALSO: [&str; 18] = [
    "file.newAdjustmentLayer",
    "file.newBarsAndTone",
    "file.newBin",
    "file.newBinFromSelection",
    "file.newBlackVideo",
    "file.newColorMatte",
    "file.newCountingLeader",
    "file.newSequence",
    "file.newTransparentVideo",
    "project.delete",
    "project.moveToBin",
    "project.renameBin",
    "project.select",
    "transcript.createCaptions",
    "transcript.extract",
    "transcript.lift",
    "transcript.removeFillers",
    "transcript.removePauses",
];
/// Refused although their group is allowed: they write or open files, start another program, change
/// what is saved for every project, or need a person at the controls.
const NEVER: [&str; 34] = [
    "captions.stylePreset.delete",
    "captions.stylePreset.save",
    "clip.extractAudio",
    "edit.editOriginal",
    "edit.pasteMedia",
    "essentialSound.deletePreset",
    "essentialSound.savePreset",
    "graphics.template.export",
    "graphics.template.install",
    "graphics.template.remove",
    "graphics.template.thumbnail",
    "lumetri.exportCube",
    "lumetri.presetThumbnails",
    "mixer.recordStart",
    "mixer.recordStop",
    "mixer.release",
    "mixer.touch",
    "mixer.writeAutomation",
    "motion.deleteCurve",
    "motion.favorite",
    "motion.saveCurve",
    "motion.setDefault",
    "presets.delete",
    "presets.rename",
    "presets.save",
    "sequence.deleteRenderFiles",
    "sequence.deleteRenderFilesInToOut",
    "sequence.renderAudio",
    "sequence.renderEffectsInToOut",
    "sequence.renderInToOut",
    "sequence.renderSelection",
    "sequence.transcribe",
    "trim.shuttle",
    "trim.tick",
];
/// Listed with their parameters from the first message; the others through `look.commands`.
const CORE: [&str; 48] = [
    "captions.add",
    "captions.setText",
    "clip.audioGain",
    "clip.enable",
    "clip.frameHold",
    "clip.link",
    "clip.nest",
    "clip.rename",
    "clip.speedDuration",
    "edit.clear",
    "edit.redo",
    "edit.rippleDelete",
    "edit.undo",
    "effects.addKeyframe",
    "effects.apply",
    "effects.deleteKeyframe",
    "effects.list",
    "effects.remove",
    "effects.setInterpolation",
    "effects.setParam",
    "effects.setVolumes",
    "effects.toggleAnimation",
    "file.newAdjustmentLayer",
    "graphics.list",
    "graphics.newShape",
    "graphics.newText",
    "graphics.set",
    "graphics.setText",
    "markers.add",
    "markers.markIn",
    "markers.markOut",
    "motion.apply",
    "motion.setPath",
    "playhead.set",
    "presets.apply",
    "sequence.addTracks",
    "sequence.applyAudioTransition",
    "sequence.applyVideoTransition",
    "sequence.closeGap",
    "sequence.matchFrame",
    "sequence.setTransition",
    "source.open",
    "timeline.move",
    "timeline.place",
    "timeline.razor",
    "timeline.select",
    "timeline.setTrack",
    "timeline.trim",
];
/// Parameters that hold the user's words: read as they are, not as times or paths.
const WORDS: [&str; 7] = ["text", "name", "comment", "speaker", "description", "author", "search"];

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub id: String,
    pub params: Value,
}

/// How one action went; `reply` is what the model is told.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub id: String,
    pub ok: bool,
    pub reply: Value,
}

/// The answer without its action blocks, and the actions, or why a block can't be read.
pub fn parse(answer: &str) -> (String, std::result::Result<Vec<Action>, String>) {
    let (mut words, mut actions, mut rest) = (String::new(), Vec::new(), answer);
    let mut wrong = None;
    while let Some(at) = rest.find(FENCE) {
        words.push_str(&rest[..at]);
        let block = &rest[at + FENCE.len()..];
        let Some(end) = block.find("```") else {
            wrong = Some("the block has no closing fence".to_owned());
            rest = "";
            break;
        };
        // the tag may go on ("photomesa-actions", "photomesa json"): the list starts at its bracket
        let body = &block[..end];
        match body.find(['[', '{']).map(|i| serde_json::from_str::<Value>(&body[i..])) {
            Some(Ok(v)) => match listed(v) {
                Ok(more) => actions.extend(more),
                Err(e) => wrong = Some(e),
            },
            Some(Err(e)) => wrong = Some(format!("the block is not JSON: {e}")),
            None => wrong = Some("the block is empty".to_owned()),
        }
        rest = &block[end + 3..];
    }
    words.push_str(rest);
    if actions.len() > MAX_ACTIONS {
        wrong = Some(format!("at most {MAX_ACTIONS} actions at a time"));
    }
    // all or nothing: half of a plan is a broken edit
    (words.trim().to_owned(), wrong.map_or(Ok(actions), Err))
}

fn listed(v: Value) -> std::result::Result<Vec<Action>, String> {
    let list = match v {
        Value::Array(a) => a,
        one => vec![one],
    };
    list.into_iter()
        .map(|a| {
            let id = a["id"].as_str().ok_or("each action needs an \"id\"")?.to_owned();
            let params = match a.get("params") {
                None | Some(Value::Null) => json!({}),
                Some(p @ Value::Object(_)) => p.clone(),
                Some(_) => return Err(format!("{id}: \"params\" must be an object")),
            };
            Ok(Action { id, params })
        })
        .collect()
}

/// Whether the command takes a file or a folder.
fn takes_a_file(c: &CommandSpec) -> bool {
    ["\"path\":str", "\"paths\":", "\"dir\":", "\"folder\":str"].iter().any(|k| c.params.contains(k))
}

fn allowed(c: &CommandSpec) -> bool {
    let group = c.id.split('.').next().unwrap_or_default();
    (GROUPS.contains(&group) || ALSO.contains(&c.id)) && !NEVER.contains(&c.id) && (!takes_a_file(c) || c.id == "lumetri.presets")
}

fn is_path(s: &str) -> bool {
    let s = s.trim();
    let drive = s.as_bytes().get(1) == Some(&b':') && s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic);
    drive || s.starts_with(['/', '\\', '~']) || s.contains("..") || s.contains('\\') || s.contains("://")
}

/// A path anywhere in `v`, outside the user's words.
fn path_in(v: &Value) -> Option<&str> {
    match v {
        Value::String(s) => is_path(s).then_some(s),
        Value::Array(a) => a.iter().find_map(path_in),
        Value::Object(o) => o.iter().filter(|(k, _)| !WORDS.contains(&k.as_str())).find_map(|(_, v)| path_in(v)),
        _ => None,
    }
}

/// Whether the model may have `action` run, and why not.
pub fn check(action: &Action) -> std::result::Result<(), String> {
    let id = action.id.as_str();
    if !id.starts_with("look.") && !find(id).is_some_and(allowed) {
        return Err(format!("`{id}` is not one of your actions"));
    }
    path_in(&action.params).map_or(Ok(()), |_| Err("a file or folder can't be named".into()))
}

/// `"12.5s"` anywhere in the parameters becomes that time in ticks, on a frame of the sequence.
fn times(s: &Session, v: &mut Value) {
    match v {
        Value::String(t) => {
            let seconds = t.strip_suffix('s').filter(|n| n.starts_with(|c: char| c.is_ascii_digit() || c == '-')).and_then(|n| n.parse::<f64>().ok());
            if let Some(n) = seconds.filter(|n| n.is_finite() && n.abs() < 1e6) {
                let rate = s.sequence_rate();
                let frame = (n * rate.as_f64()).round();
                *v = json!(rate.tick_of(frame as i64).0);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|v| times(s, v)),
        Value::Object(o) => o.iter_mut().filter(|(k, _)| !WORDS.contains(&k.as_str())).for_each(|(_, v)| times(s, v)),
        _ => {}
    }
}

/// `v` as the model may read it: no folder in it, and no longer than it needs.
fn told(mut v: Value) -> Value {
    fn clean(v: &mut Value) {
        match v {
            Value::String(s) if is_path(s) => *s = file_name(s),
            Value::Array(a) => a.iter_mut().for_each(clean),
            Value::Object(o) => o.values_mut().for_each(clean),
            _ => {}
        }
    }
    clean(&mut v);
    let text = v.to_string();
    if text.len() <= MAX_REPLY { v } else { json!({"cutShort": text.chars().take(MAX_REPLY).collect::<String>()}) }
}

fn number(p: &Value, key: &str) -> Option<f64> {
    // "12.5s" is how every other time is written
    p[key].as_f64().or_else(|| p[key].as_str()?.trim_end_matches('s').parse().ok())
}

fn look_timeline(s: &Session, p: &Value) -> Result<Value> {
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let (from, to) = (number(p, "from").unwrap_or(0.0), number(p, "to").unwrap_or(f64::MAX));
    let only = p["track"].as_str();
    let mut room = MAX_LISTED;
    let mut left_out = 0;
    let mut tracks = Vec::new();
    for (letter, list) in [("V", &seq.video_tracks), ("A", &seq.audio_tracks)] {
        for (i, t) in list.iter().enumerate() {
            let label = format!("{letter}{}", i + 1);
            if only.is_some_and(|o| !o.eq_ignore_ascii_case(&label)) {
                continue;
            }
            let within: Vec<_> = t.items.iter().filter(|it| secs(it.end()) > from && secs(it.start) < to).collect();
            let shown = within.len().min(room);
            room -= shown;
            left_out += within.len() - shown;
            tracks.push(json!({"track": label, "clips": within[..shown].iter().map(|it| track_row(s, it)).collect::<Vec<_>>()}));
        }
    }
    Ok(json!({"tracks": tracks, "clipsNotListed": left_out}))
}

fn look_clip(s: &Session, p: &Value) -> Result<Value> {
    let id = p["clip"].as_u64().map(ClipId).ok_or_else(|| EngineError::Other("need `clip` (its id)".into()))?;
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let (_, it) = seq.find_item(id).ok_or_else(|| EngineError::Other(format!("no clip {}", id.0)))?;
    let effects: Vec<Value> = it
        .effects
        .iter()
        .enumerate()
        .map(|(index, e)| {
            let params: Map<String, Value> = e
                .params
                .iter()
                .map(|(name, p)| {
                    let value = match &p.value {
                        ParamValue::Text(t) => json!(t.chars().take(300).collect::<String>()),
                        v => serde_json::to_value(v).unwrap_or_default(),
                    };
                    let keys: Vec<Value> = p
                        .keyframes
                        .iter()
                        .take(60)
                        .map(|k| json!({"mediaTime": k.time.0, "clipSeconds": secs(k.time - it.source_in), "value": k.value}))
                        .collect();
                    let v = if keys.is_empty() { value } else { json!({"value": value, "keyframes": keys}) };
                    (name.to_string(), v)
                })
                .collect();
            json!({"index": index, "effect": e.effect, "on": e.enabled, "params": params})
        })
        .collect();
    let mut row = track_row(s, it);
    row["sourceInSeconds"] = json!(secs(it.source_in));
    row["effects"] = json!(effects);
    Ok(row)
}

fn look_items(s: &Session, _: &Value) -> Value {
    let kind = |k: &ItemKind| match k {
        ItemKind::Media(_) => "media",
        ItemKind::Sequence(_) => "sequence",
        ItemKind::Subclip { .. } => "subclip",
        ItemKind::Graphic { .. } => "graphic",
        _ => "other",
    };
    let items: Vec<Value> =
        s.project.items.values().take(MAX_LISTED).map(|i| json!({"item": i.id.0, "name": file_name(&i.name), "kind": kind(&i.kind)})).collect();
    json!({"items": items, "notListed": s.project.items.len().saturating_sub(MAX_LISTED)})
}

fn look_commands(p: &Value) -> Value {
    let words: Vec<String> = p["search"].as_str().unwrap_or_default().to_lowercase().split_whitespace().map(str::to_owned).collect();
    let hit = |c: &&CommandSpec| {
        let text = format!("{} {}", c.id, c.label).to_lowercase();
        allowed(c) && words.iter().all(|w| text.contains(w.as_str()))
    };
    json!(command_specs().iter().filter(hit).take(40).map(|c| json!({"id": c.id, "label": c.label, "params": c.params})).collect::<Vec<_>>())
}

fn one(s: &mut Session, a: &Action) -> Result<Value> {
    match a.id.as_str() {
        "look.timeline" => look_timeline(s, &a.params),
        "look.clip" => look_clip(s, &a.params),
        "look.items" => Ok(look_items(s, &a.params)),
        "look.commands" => Ok(look_commands(&a.params)),
        id => {
            let mut params = a.params.clone();
            times(s, &mut params);
            // the interface must not stand still while a long job runs
            if find(id).is_some_and(|c| c.params.contains("\"wait\":bool")) {
                params["wait"] = json!(false);
            }
            s.execute(id, params)
        }
    }
}

/// Runs `actions` in order as one undo step, up to the first that fails: what follows was planned
/// on its success.
pub fn run(s: &mut Session, actions: &[Action]) -> Vec<Outcome> {
    fn all(s: &mut Session, actions: &[Action]) -> Vec<Outcome> {
        let mut out = Vec::new();
        for a in actions {
            let r = check(a).map_err(EngineError::Other).and_then(|()| one(s, a));
            let ok = r.is_ok();
            let reply = r.map_or_else(|e| json!({"error": file_free(&e.to_string())}), told);
            out.push(Outcome { id: a.id.clone(), ok, reply });
            if !ok {
                break;
            }
        }
        out
    }
    // undo and redo walk the history, so they can't be inside a step of it
    if actions.iter().any(|a| matches!(a.id.as_str(), "edit.undo" | "edit.redo")) {
        return all(s, actions);
    }
    let label = actions.iter().filter_map(|a| find(&a.id)).map(|c| c.label).next().unwrap_or("Edit");
    s.one_undo_step(&format!("Gemini: {label}"), |s| all(s, actions))
}

/// An error's words without folders.
fn file_free(text: &str) -> String {
    text.split(' ').map(|w| if is_path(w.trim_matches(['`', '"', '\'', '(', ':'])) { file_name(w) } else { w.to_owned() }).collect::<Vec<_>>().join(" ")
}

/// Takes back up to `steps` undo steps.
pub fn take_back(s: &mut Session, steps: usize) -> Result<()> {
    for _ in 0..steps {
        s.execute("edit.undo", json!({}))?;
    }
    Ok(())
}

/// Whether the project is still the one `after` was taken from.
pub fn untouched(s: &Session, after: &Arc<filmcraft_project::Project>) -> bool {
    Arc::ptr_eq(&s.project, after)
}

/// The actions as the model reads them: the usual ones with parameters, then every other name.
pub fn reference() -> String {
    let mut out = String::from(
        "look.timeline {\"from\":seconds?,\"to\":seconds?,\"track\":\"V1\"?} (the clips there, with their ids)\n\
         look.clip {\"clip\":id} (its effects, parameters, values and keyframes)\n\
         look.items {} (what is in the Project panel, with ids)\n\
         look.commands {\"search\":words} (the parameters of the actions whose name has those words)\n",
    );
    let (core, rest): (Vec<_>, Vec<_>) = command_specs().iter().filter(|c| allowed(c)).partition(|c| CORE.contains(&c.id));
    for c in core {
        out.push_str(&format!("{} {} ({})\n", c.id, c.params, c.label));
    }
    out.push_str("Also, look their parameters up before the first use: ");
    // the variants of one command would fill the list without saying anything new
    let plain = |id: &str| !id.contains(".add.") && !id.contains(".label.") && !id.contains("toggleTarget") && !id.ends_with(|c: char| c.is_ascii_digit());
    out.push_str(&rest.iter().map(|c| c.id).filter(|id| plain(id)).collect::<Vec<_>>().join(" "));
    out.push('\n');
    out
}

/// A tick count in the parameters, for tests and callers that need one.
pub fn at_seconds(s: &Session, seconds: f64) -> Tick {
    let mut v = json!(format!("{seconds}s"));
    times(s, &mut v);
    Tick(v.as_i64().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(id: &str, params: Value) -> Action {
        Action { id: id.into(), params }
    }
    fn demo() -> Session {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        s
    }

    #[test]
    fn an_answer_splits_into_words_and_actions() {
        let (words, a) = parse("Vou cortar.\n```photomesa\n[{\"id\":\"timeline.razor\",\"params\":{\"time\":\"2s\"}},{\"id\":\"edit.undo\"}]\n```\nPronto.");
        assert_eq!(words, "Vou cortar.\n\nPronto.");
        assert_eq!(a.unwrap(), [act("timeline.razor", json!({"time": "2s"})), act("edit.undo", json!({}))]);
        assert_eq!(parse("só texto ```rust\nx\n```").1.unwrap(), []);
        for bad in [
            "```photomesa\n[{",
            "```photomesa\n[{]\n```",
            "```photomesa\n```",
            "```photomesa\n[{\"params\":{}}]\n```",
            "```photomesa\n[{\"id\":\"a\",\"params\":[1]}]\n```",
        ] {
            assert!(parse(bad).1.is_err(), "{bad}");
        }
        let many = format!("```photomesa\n[{}]\n```", vec!["{\"id\":\"edit.undo\"}"; MAX_ACTIONS + 1].join(","));
        assert!(parse(&many).1.is_err());
    }

    #[test]
    fn files_settings_and_other_programs_are_out_of_reach() {
        for id in [
            "file.open",
            "file.save",
            "file.saveAs",
            "file.exportMedia",
            "file.import",
            "file.projectManager",
            "file.exportFrame",
            "file.newProject",
            "prefs.set",
            "prefs.get",
            "shortcuts.set",
            "assistant.set",
            "assistant.context",
            "discord.set",
            "media.relink",
            "media.search",
            "mediaBrowser.list",
            "export.quick",
            "export.queue.add",
            "lut.import",
            "captions.import",
            "captions.export",
            "clip.extractAudio",
            "edit.editOriginal",
            "edit.pasteMedia",
            "graphics.newFromFile",
            "graphics.template.install",
            "markers.exportCsv",
            "motion.exportCurves",
            "presets.import",
            "presets.export",
            "tts.create",
            "audio.voiceover.start",
            "transcript.export",
            "help.systemReport",
            "events.list",
            "state.inspect",
            "command.list",
            "project.inspect",
            "lumetri.exportCube",
            "lumetri.setLook",
            "not.a.command",
            "app.quit",
        ] {
            assert!(check(&act(id, json!({}))).is_err(), "{id}");
        }
        for id in NEVER.iter().chain(&ALSO).chain(&CORE) {
            assert!(find(id).is_some(), "{id} is no command: the list is out of date");
        }
        for id in CORE.iter().chain(&ALSO) {
            assert!(find(id).is_some_and(allowed), "{id}");
        }
        for p in
            [json!({"value": "C:\\Users\\x\\a.cube"}), json!({"a": [{"b": "/etc/passwd"}]}), json!({"value": "../x"}), json!({"template": "\\\\server\\x"})]
        {
            assert!(check(&act("effects.setParam", p.clone())).is_err(), "{p}");
        }
        check(&act("graphics.newText", json!({"text": "C:\\ é só um texto / título"}))).unwrap();
    }

    #[test]
    fn a_batch_is_one_undo_step_and_stops_at_the_first_failure() {
        let mut s = demo();
        let (before, steps) = (s.project.clone(), s.history.undo.len());
        let out = run(
            &mut s,
            &[
                act("graphics.newText", json!({"text": "Oi", "newClip": true, "time": "1s"})),
                act("markers.add", json!({"time": "2s", "name": "aqui"})),
                act("prefs.set", json!({})),
                act("markers.add", json!({"time": "3s"})),
            ],
        );
        assert_eq!(out.iter().map(|o| o.ok).collect::<Vec<_>>(), [true, true, false]);
        assert_eq!(s.history.undo.len(), steps + 1);
        let at = at_seconds(&s, 2.0);
        assert!(s.active_sequence().unwrap().markers.iter().any(|m| m.start == at && m.name == "aqui"), "the time is on its frame");
        take_back(&mut s, 1).unwrap();
        assert_eq!(s.project.items, before.items);
    }

    #[test]
    fn looking_shows_ids_and_values_and_changes_nothing() {
        let mut s = demo();
        let before = s.project.clone();
        let out = run(&mut s, &[act("look.timeline", json!({"track": "v1", "from": 0, "to": "4s"}))]);
        let clip = out[0].reply["tracks"][0]["clips"][0]["id"].as_u64().unwrap();
        assert_eq!(out[0].reply["tracks"].as_array().unwrap().len(), 1);
        let out = run(&mut s, &[act("look.clip", json!({"clip": clip})), act("look.items", json!({})), act("look.commands", json!({"search": "razor"}))]);
        assert!(out.iter().all(|o| o.ok), "{out:?}");
        assert!(out[0].reply["effects"].as_array().unwrap().iter().any(|e| e["effect"] == "motion" && !e["params"]["scale"].is_null()), "{}", out[0].reply);
        assert!(out[2].reply.to_string().contains("timeline.razor"));
        assert!(untouched(&s, &before));
        assert!(run(&mut s, &[act("look.clip", json!({"clip": 999_999}))]).iter().all(|o| !o.ok));
    }

    #[test]
    fn replies_carry_no_folder_and_stay_short() {
        let v = told(json!({"a": r"C:\Users\someone\Private\trip.mp4", "b": ["/home/me/x.png"]}));
        assert_eq!(v, json!({"a": "trip.mp4", "b": ["x.png"]}));
        assert!(told(json!(vec!["abcdefgh"; 5000])).to_string().len() < MAX_REPLY * 2);
        assert!(!file_free(r"can't open C:\Users\someone\x.mp4").contains("someone"));
        assert!(reference().len() < 40_000, "{}", reference().len());
    }
}
