//! PhotoMesa: the Motion panel's commands. Curves ([`MotionCurve`]) shape the pace between
//! keyframes; paths ([`MotionPath`]) bend the route of a point parameter.
//!
//! | Id | What |
//! |---|---|
//! | `motion.curves` | built-in and saved curves, favourites, and the curve new keyframes take |
//! | `motion.apply` | a curve on the given keyframes, or on every animation of the clips |
//! | `motion.copyCurve` / `motion.pasteCurve` | carry a keyframe's curve to other animations |
//! | `motion.setPath` | smooth, arc or straight route for an animated point |
//! | `motion.saveCurve` / `deleteCurve` / `favorite` / `setDefault` | the user's library |
//! | `motion.importCurves` / `exportCurves` | the library as a JSON file |
//!
//! The library is `motion-curves.json` in the data directory. A session without one (tests, a bare
//! engine) keeps the stock Linear for new keyframes.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use filmcraft_geom::Vec2;
use filmcraft_project::motion_curve::builtin_curves;
use filmcraft_project::{ClipId, EffectInstance, EffectKind, Interpolation, Keyframe, MotionCurve, MotionPath, Param, ParamValue, TrackItem};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, always, bad, bool_p, clip_p, f64_p, has_seq, merge_key_p, str_p};
use crate::keyframe_move::{Key, keys_p, param_mut};
use crate::{Result, Session};

const FILE: &str = "motion-curves.json";
const FORMAT: &str = "photomesa.motion-curves";
const MAX_FILE: u64 = 4 * 1024 * 1024;
const MAX_CURVES: usize = 2000;
/// The curve new keyframes take until the user picks another.
const FIRST_DEFAULT: &str = "Smooth";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LibraryFile {
    format: String,
    version: u32,
    #[serde(default)]
    curves: Vec<MotionCurve>,
    #[serde(default)]
    favorites: BTreeSet<String>,
    #[serde(default)]
    default_curve: Option<String>,
}

/// The user's curves, favourites and default, and the copied curve.
#[derive(Clone, Debug, Default)]
pub struct MotionLibrary {
    dir: Option<PathBuf>,
    /// The file on disk did not read: it is kept, and nothing is written over it.
    unreadable: bool,
    pub user: Vec<MotionCurve>,
    pub favorites: BTreeSet<String>,
    /// Name of the curve new keyframes take; `None` is the stock behaviour (Linear).
    pub default_curve: Option<String>,
    pub copied: Option<MotionCurve>,
}

fn parse(bytes: &[u8]) -> std::result::Result<LibraryFile, String> {
    let mut f: LibraryFile = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if f.format != FORMAT {
        return Err("not a Motion curves file".into());
    }
    if f.version > 1 {
        return Err(format!("Motion curves version {} is newer than this build reads", f.version));
    }
    if f.curves.len() > MAX_CURVES {
        return Err("too many curves".into());
    }
    f.curves.retain(|c| !c.name.trim().is_empty() && c.name.len() <= 128);
    f.curves = f.curves.into_iter().map(MotionCurve::sane).collect();
    Ok(f)
}

fn read(path: &Path) -> std::result::Result<LibraryFile, String> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("the file is too large".into());
    }
    parse(&bytes)
}

impl MotionLibrary {
    pub fn set_dir(&mut self, data_dir: &Path) {
        let path = data_dir.join(FILE);
        self.dir = Some(data_dir.to_path_buf());
        if !path.exists() {
            self.default_curve = Some(FIRST_DEFAULT.into());
            return;
        }
        match read(&path) {
            Ok(f) => (self.user, self.favorites, self.default_curve) = (f.curves, f.favorites, f.default_curve),
            Err(e) => {
                log::warn!("{}: {e}", path.display());
                self.unreadable = true;
                self.default_curve = Some(FIRST_DEFAULT.into());
            }
        }
    }

    fn file(&self, curves: Vec<MotionCurve>) -> LibraryFile {
        LibraryFile { format: FORMAT.into(), version: 1, curves, favorites: self.favorites.clone(), default_curve: self.default_curve.clone() }
    }

    fn persist(&self) -> Result<()> {
        let Some(dir) = &self.dir else { return Ok(()) };
        if self.unreadable {
            return Err(bad("motion", format!("{FILE} in the data folder could not be read, so it was left as it is; repair or remove it first")));
        }
        let bytes = serde_json::to_vec_pretty(&self.file(self.user.clone())).map_err(|e| bad("motion", e.to_string()))?;
        let _ = std::fs::create_dir_all(dir);
        filmcraft_format::atomic_write(&dir.join(FILE), &bytes).map_err(|e| bad("motion", e.to_string()))
    }

    pub fn find(&self, name: &str) -> Option<MotionCurve> {
        self.user.iter().find(|c| c.name == name).cloned().or_else(|| builtin_curves().into_iter().find(|c| c.name.eq_ignore_ascii_case(name)))
    }

    /// The curve a new keyframe takes, if the user has one.
    pub fn for_new_keyframes(&self) -> Option<MotionCurve> {
        self.default_curve.as_deref().and_then(|n| self.find(n))
    }

    /// Changes the library and saves it; a failed save changes nothing.
    fn change(&mut self, f: impl FnOnce(&mut Self)) -> Result<()> {
        let mut next = self.clone();
        f(&mut next);
        next.persist()?;
        *self = next;
        Ok(())
    }
}

/// Gives the keyframe just added to `param` at index `i` its curve: the one before it goes on, else
/// `default`. Hold keeps holding, and sound parameters keep their plain ramps.
pub(crate) fn dress_new_key(param: &mut Param, i: usize, video: bool, default: Option<&MotionCurve>) {
    if !video {
        return;
    }
    let before = i.checked_sub(1).and_then(|j| param.keyframes.get(j)).map(|k| (k.interp, k.curve.clone()));
    let Some(key) = param.keyframes.get_mut(i).filter(|k| k.value.interpolates()) else { return };
    match before {
        Some((Interpolation::Hold, _)) => {}
        Some((_, Some(curve))) => key.set_curve(curve),
        // keyframes set up plain (an older project, a chosen interpolation) go on as they are
        Some((interp, None)) if interp != Interpolation::Linear => {}
        Some(_) | None => {
            if let Some(curve) = default {
                key.set_curve(curve.clone());
            }
        }
    }
}

pub(crate) fn is_video(e: &EffectInstance) -> bool {
    e.def().is_none_or(|d| matches!(d.kind, EffectKind::Video))
}

fn curves(s: &mut Session, _: &Value) -> Result<Value> {
    let row = |c: &MotionCurve, builtin: bool| json!({"name": c.name, "builtin": builtin, "favorite": s.motion.favorites.contains(&c.name), "curve": c});
    let all: Vec<Value> = builtin_curves().iter().map(|c| row(c, true)).chain(s.motion.user.iter().map(|c| row(c, false))).collect();
    Ok(json!({"curves": all, "default": s.motion.default_curve, "copied": s.motion.copied}))
}

/// The curve the parameters ask for: `curve` in full or `preset` by name, then the overrides.
fn curve_p(s: &Session, p: &Value, cmd: &str) -> Result<MotionCurve> {
    let mut c = match (p.get("curve").filter(|v| !v.is_null()), str_p(p, "preset")) {
        (Some(v), _) => serde_json::from_value(v.clone()).map_err(|e| bad(cmd, format!("`curve`: {e}")))?,
        (None, Some(name)) => s.motion.find(name).ok_or_else(|| bad(cmd, format!("no curve named `{name}`; motion.curves lists them")))?,
        (None, None) => return Err(bad(cmd, "need `preset` or `curve`")),
    };
    if let Some(v) = f64_p(p, "intensity") {
        c.intensity = v;
    }
    if let Some(v) = bool_p(p, "reversed") {
        c.reversed = v;
    }
    if let Some(v) = bool_p(p, "mirrored") {
        c.mirrored = v;
    }
    Ok(c.sane())
}

fn clips_p(s: &Session, p: &Value, cmd: &str) -> Result<Vec<ClipId>> {
    let clips = clip_p(p, "clip").map_or_else(|| s.state.selection.clone(), |c| vec![c]);
    if clips.is_empty() { Err(bad(cmd, "select an animated clip, or name one with `clip`")) } else { Ok(clips) }
}

/// Runs `f` on every video parameter of `it` with at least two keyframes that `only` names (all when empty).
fn animated(it: &mut TrackItem, only: &[String], mut f: impl FnMut(&mut Param)) {
    for e in it.effects.iter_mut().filter(|e| is_video(e)) {
        let own = e.params.iter_mut().map(|(id, p)| (id.as_str(), p));
        for (id, p) in own {
            if p.keyframes.len() > 1 && p.value.interpolates() && (only.is_empty() || only.iter().any(|o| o == id)) {
                f(p);
            }
        }
    }
}

fn put_curve(s: &mut Session, p: &Value, cmd: &str, label: &str, curve: MotionCurve) -> Result<Value> {
    let merge = merge_key_p(p, || "motion.apply".to_owned());
    if bool_p(p, "begin").unwrap_or(false) {
        s.history.merge_key = None;
    }
    let name = curve.name.clone();
    let mut changed = 0usize;
    if p.get("keyframes").is_some() {
        let keys: Vec<Key> = keys_p(p, cmd)?;
        s.edit_sequence_as(label, merge.as_deref(), |q, _, _| {
            for key in &keys {
                let param = param_mut(q, &key.lane(), cmd)?;
                let k = param.keyframes.iter_mut().find(|k| k.time == key.time).ok_or_else(|| bad(cmd, "keyframe does not exist"))?;
                if !k.value.interpolates() {
                    return Err(bad(cmd, format!("`{}` jumps between its values, so it takes no curve", key.param)));
                }
                k.set_curve(curve.clone());
                changed += 1;
            }
            Ok(())
        })?;
        return Ok(json!({"keyframes": changed, "curve": name}));
    }
    let clips = clips_p(s, p, cmd)?;
    let only: Vec<String> =
        p.get("params").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default();
    s.edit_sequence_as(label, merge.as_deref(), |q, _, _| {
        for c in &clips {
            let (_, it) = q.find_item_mut(*c).ok_or(filmcraft_edit::EditError::NoItem(*c))?;
            animated(it, &only, |param| {
                for k in &mut param.keyframes {
                    k.set_curve(curve.clone());
                    changed += 1;
                }
            });
        }
        if changed == 0 { Err(bad(cmd, "nothing here is animated yet: a parameter needs two keyframes")) } else { Ok(()) }
    })?;
    Ok(json!({"keyframes": changed, "curve": name}))
}

fn apply(s: &mut Session, p: &Value) -> Result<Value> {
    let curve = curve_p(s, p, "motion.apply")?;
    put_curve(s, p, "motion.apply", "Apply Motion Curve", curve)
}

/// The curve of a keyframe as [`MotionCurve`], a plain interpolation as the Bézier it plays.
pub fn curve_of(k: &Keyframe) -> MotionCurve {
    use filmcraft_project::CurveShape::Bezier;
    k.curve.clone().unwrap_or_else(|| {
        let third = 1.0 / 3.0;
        let eases = matches!(k.interp, Interpolation::Bezier | Interpolation::AutoBezier | Interpolation::ContinuousBezier);
        let (x1, y1) = if eases || k.interp == Interpolation::EaseOut { (k.out_influence, 0.0) } else { (third, third) };
        let (x2, y2) = if eases { (1.0 - third, 1.0) } else { (1.0 - third, 1.0 - third) };
        MotionCurve::new("", Bezier([x1, y1, x2, y2])).sane()
    })
}

fn copy_curve(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "motion.copyCurve";
    let key = keys_p(p, CMD)?.into_iter().next().ok_or_else(|| bad(CMD, "need `keyframes`"))?;
    let q = s.active_sequence().ok_or(crate::EngineError::NoSequence)?;
    let (_, it) = q.find_item(ClipId(key.clip)).ok_or_else(|| bad(CMD, "clip does not exist"))?;
    let e = it.effects.get(key.effect).ok_or_else(|| bad(CMD, "effect does not exist"))?;
    let param = key.mask.map_or_else(|| e.params.get(&key.param), |m| e.masks.get(m).and_then(|m| m.param(&key.param)));
    let k = param.and_then(|p| p.keyframes.iter().find(|k| k.time == key.time)).ok_or_else(|| bad(CMD, "keyframe does not exist"))?;
    let c = curve_of(k);
    s.motion.copied = Some(c.clone());
    Ok(json!({"curve": c}))
}

fn paste_curve(s: &mut Session, p: &Value) -> Result<Value> {
    let c = s.motion.copied.clone().ok_or_else(|| bad("motion.pasteCurve", "copy a curve first"))?;
    put_curve(s, p, "motion.pasteCurve", "Paste Motion Curve", c)
}

/// The bends of a route through `pts` for `mode`; one per segment.
fn route(pts: &[Vec2], mode: &str, bend: f64) -> Vec<Option<MotionPath>> {
    let n = pts.len();
    (0..n.saturating_sub(1))
        .map(|i| {
            let (a, b) = (pts[i], pts[i + 1]);
            let d = b - a;
            match mode {
                "arc" => {
                    let side = Vec2::new(-d.y, d.x) * bend;
                    let (o, t) = (d * 0.25 + side, d * -0.25 + side);
                    Some(MotionPath { out: [o.x, o.y], into: [t.x, t.y] })
                }
                "smooth" => {
                    // Catmull-Rom, scaled to this segment's length so a short leg does not loop
                    let dir = |j: usize| {
                        let v = pts[(j + 1).min(n - 1)] - pts[j.saturating_sub(1)];
                        let l = v.length();
                        if l > 1e-9 { v * (d.length() / l) } else { Vec2::ZERO }
                    };
                    let (o, t) = (dir(i) * (bend / 3.0), dir(i + 1) * (-bend / 3.0));
                    Some(MotionPath { out: [o.x, o.y], into: [t.x, t.y] })
                }
                _ => None,
            }
        })
        .collect()
}

fn set_path(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "motion.setPath";
    let mode = str_p(p, "mode").unwrap_or("smooth").to_owned();
    let normal = match mode.as_str() {
        "smooth" => 1.0,
        "arc" => 0.35,
        "straight" => 0.0,
        other => return Err(bad(CMD, format!("`mode` must be smooth, arc or straight, not `{other}`"))),
    };
    let bend = f64_p(p, "bend").unwrap_or(normal);
    if !bend.is_finite() || bend.abs() > 3.0 {
        return Err(bad(CMD, "`bend` must be between -3 and 3"));
    }
    let clips = clips_p(s, p, CMD)?;
    let param_id = str_p(p, "param").unwrap_or("position").to_owned();
    let merge = merge_key_p(p, || "motion.setPath".to_owned());
    let mut changed = 0usize;
    s.edit_sequence_as("Motion Path", merge.as_deref(), |q, _, _| {
        for c in &clips {
            let (_, it) = q.find_item_mut(*c).ok_or(filmcraft_edit::EditError::NoItem(*c))?;
            animated(it, std::slice::from_ref(&param_id), |param| {
                let pts: Option<Vec<Vec2>> = param.keyframes.iter().map(|k| k.value.as_vec2().filter(|v| v.x.is_finite() && v.y.is_finite())).collect();
                let Some(pts) = pts else { return };
                for (k, leg) in param.keyframes.iter_mut().zip(route(&pts, &mode, bend)) {
                    k.path = leg;
                    changed += 1;
                }
            });
        }
        if changed == 0 { Err(bad(CMD, format!("`{param_id}` needs two keyframes with points first"))) } else { Ok(()) }
    })?;
    Ok(json!({"segments": changed, "mode": mode}))
}

fn name_p<'a>(p: &'a Value, cmd: &str) -> Result<&'a str> {
    str_p(p, "name").map(str::trim).filter(|n| !n.is_empty() && n.len() <= 128).ok_or_else(|| bad(cmd, "need a `name` of up to 128 bytes"))
}

fn save_curve(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "motion.saveCurve";
    let name = name_p(p, CMD)?.to_owned();
    if builtin_curves().iter().any(|c| c.name.eq_ignore_ascii_case(&name)) {
        return Err(bad(CMD, format!("`{name}` is a built-in curve: pick another name")));
    }
    if s.motion.user.len() >= MAX_CURVES {
        return Err(bad(CMD, "the library is full"));
    }
    let curve = MotionCurve { name: name.clone(), ..curve_p(s, p, CMD)? };
    s.motion.change(|l| {
        l.user.retain(|c| c.name != curve.name);
        l.user.push(curve);
    })?;
    Ok(json!({"name": name}))
}

fn delete_curve(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "motion.deleteCurve";
    let name = name_p(p, CMD)?.to_owned();
    if !s.motion.user.iter().any(|c| c.name == name) {
        return Err(bad(CMD, format!("no saved curve named `{name}`")));
    }
    s.motion.change(|l| {
        l.user.retain(|c| c.name != name);
        l.favorites.remove(&name);
        if l.default_curve.as_deref() == Some(name.as_str()) {
            l.default_curve = Some(FIRST_DEFAULT.into());
        }
    })?;
    Ok(Value::Null)
}

fn favorite(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "motion.favorite";
    let name = name_p(p, CMD)?;
    let name = s.motion.find(name).ok_or_else(|| bad(CMD, format!("no curve named `{name}`")))?.name;
    let on = bool_p(p, "on").unwrap_or(!s.motion.favorites.contains(&name));
    s.motion.change(|l| {
        if on {
            l.favorites.insert(name);
        } else {
            l.favorites.remove(&name);
        }
    })?;
    Ok(json!({"favorite": on}))
}

fn set_default(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "motion.setDefault";
    let name = name_p(p, CMD)?;
    let name = s.motion.find(name).ok_or_else(|| bad(CMD, format!("no curve named `{name}`")))?.name;
    s.motion.change(|l| l.default_curve = Some(name.clone()))?;
    Ok(json!({"default": name}))
}

fn export_curves(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "motion.exportCurves";
    let path = str_p(p, "path").ok_or_else(|| bad(CMD, "need `path`"))?;
    if s.motion.user.is_empty() {
        return Err(bad(CMD, "there are no saved curves to export"));
    }
    let file = LibraryFile { favorites: BTreeSet::new(), default_curve: None, ..s.motion.file(s.motion.user.clone()) };
    let bytes = serde_json::to_vec_pretty(&file).map_err(|e| bad(CMD, e.to_string()))?;
    filmcraft_format::atomic_write(Path::new(path), &bytes).map_err(|e| bad(CMD, e.to_string()))?;
    Ok(json!({"exported": file.curves.len()}))
}

fn import_curves(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "motion.importCurves";
    let path = str_p(p, "path").ok_or_else(|| bad(CMD, "need `path`"))?;
    let found = read(Path::new(path)).map_err(|e| bad(CMD, e))?.curves;
    if s.motion.user.len() + found.len() > MAX_CURVES {
        return Err(bad(CMD, "the library has no room for these curves"));
    }
    let mut names = Vec::new();
    s.motion.change(|l| {
        for mut c in found {
            // an imported curve never replaces one the user has
            let base = c.name.clone();
            let mut n = 2;
            while l.find(&c.name).is_some() {
                c.name = format!("{base} {n}");
                n += 1;
            }
            names.push(c.name.clone());
            l.user.push(c);
        }
    })?;
    Ok(json!({"imported": names}))
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    let c =
        |id, label, params, enabled, run, journal| CommandSpec { id, label, menu: &[], shortcut: None, params, enabled, run, journal, named: NamedKeys::NONE };
    const KEYS: &str = r#"{"preset":str?,"curve":{"shape":{"bezier":[x1,y1,x2,y2]}|{"bounce":{"bounces":n}}|{"elastic":{"cycles":n}}|{"spring":{"cycles":n,"damping":n}}}?,"intensity":0..2?,"reversed":bool?,"mirrored":bool?,"keyframes":[{"clip":id,"effect":index,"param":str,"mask":n?,"time":mediaTicks}]?,"clip":id?,"params":[str]?,"merge":bool|key?,"begin":bool?} (without `keyframes`: every animation of `clip`, or of the selected clips)"#;
    vec![
        c("motion.curves", "List Motion Curves", "{}", always, curves, false),
        c("motion.apply", "Apply Motion Curve", KEYS, has_seq, apply, true),
        c(
            "motion.copyCurve",
            "Copy Motion Curve",
            r#"{"keyframes":[{"clip":id,"effect":index,"param":str,"mask":n?,"time":mediaTicks}]}"#,
            has_seq,
            copy_curve,
            false,
        ),
        c("motion.pasteCurve", "Paste Motion Curve", r#"{"keyframes":[…]?,"clip":id?,"params":[str]?}"#, has_seq, paste_curve, true),
        c(
            "motion.setPath",
            "Motion Path",
            r#"{"clip":id?,"param":"position"?,"mode":"smooth|arc|straight","bend":-3..3?,"merge":bool|key?}"#,
            has_seq,
            set_path,
            true,
        ),
        c(
            "motion.saveCurve",
            "Save Motion Curve",
            r#"{"name":str,"preset":str?,"curve":{…}?,"intensity":0..2?,"reversed":bool?,"mirrored":bool?}"#,
            always,
            save_curve,
            false,
        ),
        c("motion.deleteCurve", "Delete Motion Curve", r#"{"name":str}"#, always, delete_curve, false),
        c("motion.favorite", "Favorite Motion Curve", r#"{"name":str,"on":bool?}"#, always, favorite, false),
        c("motion.setDefault", "Set Curve for New Keyframes", r#"{"name":str}"#, always, set_default, false),
        c("motion.importCurves", "Import Motion Curves…", r#"{"path":str}"#, always, import_curves, false),
        c("motion.exportCurves", "Export Motion Curves…", r#"{"path":str}"#, always, export_curves, false),
    ]
}

#[cfg(test)]
#[path = "motion_tests.rs"]
mod tests;

/// Whether a value is a point, for the panel's path controls.
pub fn is_point(p: &Param) -> bool {
    matches!(p.value, ParamValue::Vec2(_))
}
