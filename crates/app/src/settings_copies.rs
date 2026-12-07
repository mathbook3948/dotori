//! Keeps the settings that mean the same on every PC the same on all of them: the model, Slack,
//! Telegram, Discord, memory search, the assistant's name and icon, the owner's instructions, and
//! the language. What
//! belongs to one machine, such as how other PCs reach it, its browser, its coding agent and its
//! MCP servers, stays with it. Each of the parts goes by its own time, and the one changed last
//! wins. The daemon follows the settings, so a part taken from another PC applies as a
//! change made here does.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::instructions;
use crate::language::Language;
use crate::main_session::Linked;
use crate::settings::AssistantSettings;
use crate::settings::DiscordSettings;
use crate::settings::MemorySettings;
use crate::settings::ModelSettings;
use crate::settings::Settings;
use crate::settings::SlackSettings;
use crate::settings::TelegramSettings;
use crate::settings::UNCHOSEN_MS;
use crate::settings::now_ms;

const LOOK_EVERY: Duration = Duration::from_secs(5);
const FUTURE_TAKEN: i64 = 24 * 60 * 60 * 1000;

/// The settings every PC shares.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Shared {
    #[serde(default)]
    pub(crate) model: ModelSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) slack: Option<SlackSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) memory: Option<MemorySettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) telegram: Option<TelegramSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) discord: Option<DiscordSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) assistant: Option<AssistantSettings>,
    #[serde(
        default,
        deserialize_with = "crate::instructions::from_json",
        skip_serializing_if = "String::is_empty"
    )]
    pub(crate) instructions: String,
    #[serde(
        default,
        deserialize_with = "crate::language::lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) language: Option<Language>,
}

/// When each shared part last changed, in milliseconds since the Unix epoch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Times {
    #[serde(default)]
    pub(crate) model: i64,
    #[serde(default)]
    pub(crate) slack: i64,
    #[serde(default)]
    pub(crate) memory: i64,
    #[serde(default)]
    pub(crate) telegram: i64,
    #[serde(default)]
    pub(crate) discord: i64,
    #[serde(default)]
    pub(crate) assistant: i64,
    #[serde(default)]
    pub(crate) instructions: i64,
    #[serde(default)]
    pub(crate) language: i64,
}

impl Times {
    fn of(kept: &BTreeMap<String, i64>) -> Self {
        let time = |part: &str| kept.get(part).copied().unwrap_or(0);
        Self {
            model: time("model"),
            slack: time("slack"),
            memory: time("memory"),
            telegram: time("telegram"),
            discord: time("discord"),
            assistant: time("assistant"),
            instructions: time(instructions::PART),
            language: time("language"),
        }
    }

    fn changed_here(self) -> Self {
        let changed = |time: i64| if time > UNCHOSEN_MS { time } else { 0 };
        Self {
            model: changed(self.model),
            slack: changed(self.slack),
            memory: changed(self.memory),
            telegram: changed(self.telegram),
            discord: changed(self.discord),
            assistant: changed(self.assistant),
            instructions: changed(self.instructions),
            language: changed(self.language),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Stamped {
    times: Times,
    shared: Shared,
}

impl Shared {
    pub(crate) fn of(settings: &Settings) -> Self {
        Self {
            model: settings.model.clone(),
            slack: settings.slack.clone(),
            memory: settings.memory.clone(),
            telegram: settings.telegram.clone(),
            discord: settings.discord.clone(),
            assistant: settings.assistant.clone(),
            instructions: settings.instructions.clone(),
            language: settings.language,
        }
    }
}

/// Shares this PC's settings and takes in newer ones from the others. Each part's time is kept
/// in the settings file with its value.
#[derive(Debug)]
pub(crate) struct SettingsCopies {
    settings: PathBuf,
}

impl SettingsCopies {
    pub(crate) fn new(settings: PathBuf) -> Self {
        Self { settings }
    }

    fn read(&self) -> Result<(Settings, Stamped), String> {
        let (settings, kept) = Settings::load_timed(&self.settings)?;
        let stamped = Stamped {
            times: Times::of(&kept),
            shared: Shared::of(&settings),
        };
        Ok((settings, stamped))
    }

    fn current(&self) -> Option<Stamped> {
        self.read().ok().map(|(_, stamped)| stamped)
    }

    /// Takes the parts of another PC's settings that changed later than these. A PC `joining`
    /// the others before its first run is done also takes the parts it never changed here, whatever
    /// their times, but keeps what its owner set since. Two languages of the same time, such as
    /// the system languages two PCs saved on their own, settle on the one whose code sorts first,
    /// so every PC ends with one. Says whether any changed.
    ///
    /// The whole copy wins, not each change, on purpose. dotori serves one person, who changes
    /// these from one PC at a time, so two PCs changing them in the same moment does not happen
    /// in practice. Merging change by change would add a log and conflict rules for a case that
    /// does not occur.
    pub(crate) fn take(&self, times: Times, shared: Shared, joining: bool) -> Result<bool, String> {
        Settings::take_parts(&self.settings, |settings, kept| {
            let here = Times::of(kept);
            let mine = if joining { here.changed_here() } else { here };
            let mut taken = Vec::new();
            if times.model > mine.model && shared.model != settings.model {
                settings.model = shared.model;
                taken.push(("model", times.model));
            }
            if times.slack > mine.slack && shared.slack != settings.slack {
                settings.slack = shared.slack;
                taken.push(("slack", times.slack));
            }
            if times.memory > mine.memory && shared.memory != settings.memory {
                settings.memory = shared.memory;
                taken.push(("memory", times.memory));
            }
            if times.telegram > mine.telegram && shared.telegram != settings.telegram {
                settings.telegram = shared.telegram;
                taken.push(("telegram", times.telegram));
            }
            if times.discord > mine.discord && shared.discord != settings.discord {
                settings.discord = shared.discord;
                taken.push(("discord", times.discord));
            }
            if times.assistant > mine.assistant && shared.assistant != settings.assistant {
                settings.assistant = shared.assistant;
                taken.push(("assistant", times.assistant));
            }
            if times.instructions > mine.instructions
                && shared.instructions != settings.instructions
            {
                settings.instructions = shared.instructions;
                taken.push((instructions::PART, times.instructions));
            }
            let first = |language: Option<Language>| language.map(Language::code);
            let language_later = times.language > mine.language
                || (times.language == mine.language
                    && first(shared.language) < first(settings.language));
            if language_later && shared.language.is_some() && shared.language != settings.language {
                settings.language = shared.language;
                taken.push(("language", times.language));
            }
            taken
        })
    }

    fn message(&self) -> Option<Value> {
        let stamped = self.current()?;
        Some(json!({
            "kind": "settings",
            "times": stamped.times,
            "shared": stamped.shared,
        }))
    }

    /// Sends this PC's settings to a PC that just linked.
    pub(crate) fn hear(&self, linked: &Linked, heard: &Heard) {
        if heard.message.get("kind").and_then(Value::as_str) == Some("linked")
            && let Some(message) = self.message()
        {
            linked.hub.send(&heard.public_key, message);
        }
    }

    /// Takes the settings another PC sent, if `heard` is them, as `take` does. Says whether it
    /// was.
    pub(crate) fn take_heard(&self, heard: &Heard, joining: bool) -> bool {
        if heard.message.get("kind").and_then(Value::as_str) != Some("settings") {
            return false;
        }
        let times = heard
            .message
            .get("times")
            .and_then(|times| serde_json::from_value::<Times>(times.clone()).ok());
        let shared = heard
            .message
            .get("shared")
            .and_then(|shared| serde_json::from_value::<Shared>(shared.clone()).ok());
        let (Some(times), Some(shared)) = (times, shared) else {
            eprintln!(
                "dotori: settings from {} do not read here; is it a newer dotori?",
                heard.device
            );
            return true;
        };
        let latest = now_ms().saturating_add(FUTURE_TAKEN);
        if [
            times.model,
            times.slack,
            times.memory,
            times.telegram,
            times.discord,
            times.assistant,
            times.instructions,
            times.language,
        ]
        .iter()
        .any(|time| *time > latest)
        {
            eprintln!(
                "dotori: settings from {} are dated too far ahead",
                heard.device
            );
            return true;
        }
        match self.take(times, shared, joining) {
            Ok(true) => eprintln!(
                "dotori: took newer settings from {}; they take effect when dotori starts again",
                heard.device
            ),
            Ok(false) => {}
            Err(error) => eprintln!(
                "dotori: settings from {} were not taken: {error}",
                heard.device
            ),
        }
        true
    }

    /// Looks at the settings every few seconds and sends them out when they changed here.
    pub(crate) async fn share(&self, linked: Linked) {
        let mut sent = self.current().map(|stamped| stamped.times);
        let mut every = time::interval(LOOK_EVERY);
        loop {
            every.tick().await;
            let Some(stamped) = self.current() else {
                continue;
            };
            if sent != Some(stamped.times)
                && let Some(message) = self.message()
            {
                linked.hub.broadcast(&message);
                sent = Some(stamped.times);
            }
        }
    }
}

#[cfg(test)]
#[path = "settings_copies.test.rs"]
mod tests;
