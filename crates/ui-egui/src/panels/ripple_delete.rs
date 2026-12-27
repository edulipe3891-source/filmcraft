//! Asks what to do with the clips of other tracks that stand in the way of a Ripple Delete, instead of refusing it in
//! the status bar.

use craft::ui::contract::{Bind, LeastWidth};
use craft::ui::patterns::form_dialogs::{DialogFields, HostedParamDialog, Param, ParamDialog, ParamKind, ParamResult};
use craft::ui::runtime::memory::{Lifetime, SaveKey};
use filmcraft_project::ClipId;
use serde_json::{Value, json};

use super::command_forms::{self, Accepted, FormOwner};
use crate::FilmcraftApp;

/// The question for `edit.rippleDelete` (or `timeline.delete` with `ripple`) from a menu or a key; `None` when nothing
/// is in the way. Scripts and agents get the engine's answer and pass `others` themselves.
pub(crate) fn route(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    let ripple = id == "edit.rippleDelete" || (id == "timeline.delete" && params.get("ripple").and_then(Value::as_bool) == Some(true));
    if !ripple {
        return None;
    }
    let (clips, tracks) = filmcraft_engine::ripple_choice::ripple_delete_conflict(&app.session, params)?;
    Some(open(app, ctx, clips, &tracks.join(", ")))
}

struct Question(Vec<ClipId>);

impl FormOwner for Question {
    fn accept(&mut self, app: &mut FilmcraftApp, ctx: &egui::Context, result: &ParamResult) -> Accepted {
        let others = result.fields.text("others").unwrap_or("cut");
        let clips: Vec<u64> = self.0.iter().map(|clip| clip.0).collect();
        match app.session.execute("edit.rippleDelete", json!({"clips": clips, "others": others})) {
            Ok(_) => result.remember(ctx),
            Err(error) => app.ui.status = error.to_string(),
        }
        Accepted::Close
    }
}

fn open(app: &mut FilmcraftApp, ctx: &egui::Context, clips: Vec<ClipId>, tracks: &str) -> Result<Value, String> {
    let why = tlf!("There are clips at the same time on {tracks}.", tracks);
    let form = HostedParamDialog::new(ctx, "rippleDelete", DialogFields::new(), move |fields| {
        let options =
            [("cut", tl!("Cut the same stretch out of every track (stays in sync)")), ("keep", tl!("Close only this track (the others stay where they are)"))];
        let rows = vec![
            Param::read_only_text("why", "", why.clone()),
            Param::new("others", "", ParamKind::radio(options.iter().map(|(id, label)| ((*id).into(), (*label).into())).collect(), Some("cut".into())))
                .stacked_options()
                .options_keyed_by_dialog(),
        ];
        ParamDialog::new("rippleDelete", tl!("Ripple Delete"), rows)
            .values(Bind::bound(fields))
            .remember(SaveKey::new("filmcraft.rippleDelete"))
            .remember_for(Lifetime::Saved)
            .accent_ok(true)
            .shaped(command_forms::width(LeastWidth::Points(420)))
    });
    command_forms::open(app, ctx, form, Box::new(Question(clips)))
}
