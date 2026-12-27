//! Help ▸ Discord Activity: the switch, the Application ID and how the connection stands.

use craft::ui::contract::{Bind, LeastWidth};
use craft::ui::patterns::form_dialogs::{DialogFields, HostedParamDialog, Param, ParamDialog, ParamKind, ParamResult};
use serde_json::{Value, json};

use super::command_forms::{self, Accepted, FormOwner};
use crate::FilmcraftApp;
use crate::presence::Link;

struct Owner;

impl FormOwner for Owner {
    fn accept(&mut self, app: &mut FilmcraftApp, _: &egui::Context, result: &ParamResult) -> Accepted {
        let id = result.fields.text("applicationId").unwrap_or_default().to_owned();
        let enabled = result.fields.bool("enabled").unwrap_or(true);
        if let Err(error) = app.session.execute("discord.set", json!({"enabled": enabled, "applicationId": id})) {
            app.ui.status = error.to_string();
        }
        Accepted::Close
    }
}

pub(crate) fn open(app: &mut FilmcraftApp, ctx: &egui::Context) -> Result<Value, String> {
    let (enabled, id) = (app.session.discord.enabled, app.session.discord.application_id.clone());
    let how = match app.presence.link() {
        _ if id.is_empty() => tl!("Create an application named PhotoMesa at discord.com/developers/applications and paste its Application ID."),
        Link::Off => tl!("Off"),
        Link::NoDiscord => tl!("Waiting for the Discord app on this computer."),
        Link::Refused => tl!("Discord does not know this Application ID."),
        Link::Shown => tl!("Showing on your profile."),
    };
    let form = HostedParamDialog::new(ctx, "discordActivity", DialogFields::new(), move |fields| {
        let rows = vec![
            Param::new("enabled", tl!("Show PhotoMesa on my Discord profile"), ParamKind::bool(enabled)).not_remembered(),
            Param::new("applicationId", tl!("Application ID"), ParamKind::text(id.clone())).not_remembered(),
            Param::read_only_text("how", "", how),
        ];
        ParamDialog::new("discordActivity", tl!("Discord Activity"), rows)
            .values(Bind::bound(fields))
            .accent_ok(true)
            .shaped(command_forms::width(LeastWidth::Points(440)))
    });
    command_forms::open(app, ctx, form, Box::new(Owner))
}
