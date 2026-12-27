//! What stands in the way of a Ripple Delete, so the interface can ask what to do with it.

use filmcraft_project::ClipId;
use serde_json::Value;

use crate::Session;

/// The clips `edit.rippleDelete` with `params` would delete and the sync-locked tracks (`A2`) whose clips make it
/// refuse. `None` when it can run, names what to do already (`others`) or cannot run for another reason.
pub fn ripple_delete_conflict(session: &Session, params: &Value) -> Option<(Vec<ClipId>, Vec<String>)> {
    if params.get("others").is_some_and(|others| !others.is_null()) {
        return None;
    }
    let clips = match crate::commands::target_clips_p(session, params, "edit.rippleDelete").ok()? {
        Some(clips) => crate::commands::with_links(session, &clips),
        None => session.state.selection.clone(),
    };
    if clips.is_empty() {
        return None;
    }
    let tracks = filmcraft_edit::ripple_delete_blockers(session.active_sequence()?, &clips);
    (!tracks.is_empty()).then_some((clips, tracks))
}
