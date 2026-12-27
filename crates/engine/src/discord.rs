//! PhotoMesa: whether the program shows as an activity on the user's Discord profile.
//!
//! | Id | What |
//! |---|---|
//! | `discord.set` | turns the activity on or off and stores the Application ID it shows under |
//!
//! Discord names an activity after an application registered on its site, so nothing shows until the user gives the
//! ID of theirs. The ID is public (no token or secret is ever asked for) and stays in `discord.json` in the data
//! directory, out of projects and out of the source code.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, always, bad, bool_p};
use crate::{Result, Session};

const FILE: &str = "discord.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiscordState {
    #[serde(skip)]
    dir: Option<PathBuf>,
    pub enabled: bool,
    pub application_id: String,
}

impl Default for DiscordState {
    fn default() -> Self {
        Self { dir: None, enabled: true, application_id: String::new() }
    }
}

/// Whether `id` can be an Application ID: Discord's are 64-bit numbers of 17 digits or more.
pub fn valid_id(id: &str) -> bool {
    (17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

impl DiscordState {
    pub fn set_dir(&mut self, data_dir: &Path) {
        use std::io::Read as _;
        let mut bytes = Vec::new();
        let read = std::fs::File::open(data_dir.join(FILE)).and_then(|f| f.take(4096).read_to_end(&mut bytes));
        *self = read.ok().and_then(|_| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        self.dir = Some(data_dir.to_path_buf());
    }

    /// The application to show the activity under, when it is on and complete.
    pub fn active(&self) -> Option<&str> {
        (self.enabled && valid_id(&self.application_id)).then_some(self.application_id.as_str())
    }

    fn save(&self) -> std::result::Result<(), String> {
        let Some(dir) = &self.dir else { return Ok(()) };
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let _ = std::fs::create_dir_all(dir);
        filmcraft_format::atomic_write(&dir.join(FILE), &bytes).map_err(|e| e.to_string())
    }
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let mut next = s.discord.clone();
    next.enabled = bool_p(p, "enabled").unwrap_or(next.enabled);
    if let Some(id) = p.get("applicationId").and_then(Value::as_str) {
        let id = id.trim();
        if !id.is_empty() && !valid_id(id) {
            return Err(bad("discord.set", "the Application ID is a number of 17 to 20 digits"));
        }
        next.application_id = id.to_owned();
    }
    next.save().map_err(|e| bad("discord.set", e))?;
    s.discord = next;
    Ok(json!({"enabled": s.discord.enabled, "applicationId": s.discord.application_id, "shows": s.discord.active().is_some()}))
}

pub fn commands() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "discord.set",
        label: "Discord Activity Settings",
        menu: &[],
        shortcut: None,
        params: r#"{"enabled":bool?,"applicationId":str?}"#,
        enabled: always,
        run: set,
        journal: false,
        named: NamedKeys::NONE,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_shows_only_with_a_real_id_and_while_on() {
        let mut s = Session::default();
        assert!(s.discord.active().is_none(), "no ID yet");
        for wrong in ["PhotoMesa", "123", "12345678901234567x", "MTIzNDU2Nzg5MDEyMzQ1Njc4.abc.def"] {
            assert!(s.execute("discord.set", json!({"applicationId": wrong})).is_err(), "{wrong}");
        }
        s.execute("discord.set", json!({"applicationId": " 123456789012345678 "})).unwrap();
        assert_eq!(s.discord.active(), Some("123456789012345678"));
        s.execute("discord.set", json!({"enabled": false})).unwrap();
        assert!(s.discord.active().is_none());
    }
}
