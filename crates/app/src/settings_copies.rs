//! Keeps the settings that mean the same on every PC the same on all of them: the model and the
//! kind of coding agent that carries the conversation, whether commands ask first, Slack,
//! Telegram, Discord, memory search, the assistant's name and icon, the owner's instructions, the
//! language, and the connectors. What belongs to one machine, such as how other PCs reach it, its
//! browser, its coding agent, and a connector started as a program or reached on that PC, stays
//! with it. Each of the parts goes by its own time, and the one changed last wins. Connectors go
//! one by one, each by its own time, so connectors added on two PCs end up on both. The daemon
//! follows the settings, so a part taken from another PC applies as a change made here does.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_core::clock::now_ms;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::instructions;
use crate::language::Language;
use crate::main_session::Linked;
use crate::settings::Ask;
use crate::settings::AssistantSettings;
use crate::settings::COMMANDS_ASK;
use crate::settings::DiscordSettings;
use crate::settings::MemorySettings;
use crate::settings::ModelSettings;
use crate::settings::RelaySettings;
use crate::settings::RunnerKind;
use crate::settings::Settings;
use crate::settings::SlackSettings;
use crate::settings::TelegramSettings;
use crate::settings::UNCHOSEN_MS;
use crate::settings::connector_of_time;
use crate::settings::connector_time;

const LOOK_EVERY: Duration = Duration::from_secs(5);
const FUTURE_TAKEN: i64 = 24 * 60 * 60 * 1000;

/// The settings every PC shares.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Shared {
    #[serde(default)]
    pub(crate) model: ModelSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) chat_agent: Option<RunnerKind>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) commands_ask: bool,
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
    pub(crate) chat_agent: i64,
    #[serde(default)]
    pub(crate) commands_ask: i64,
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
            chat_agent: time("chat_agent"),
            commands_ask: time(COMMANDS_ASK),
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
            chat_agent: changed(self.chat_agent),
            commands_ask: changed(self.commands_ask),
            slack: changed(self.slack),
            memory: changed(self.memory),
            telegram: changed(self.telegram),
            discord: changed(self.discord),
            assistant: changed(self.assistant),
            instructions: changed(self.instructions),
            language: changed(self.language),
        }
    }

    fn none_after(self, latest: i64) -> Self {
        let dated = |time: i64| if time > latest { i64::MIN } else { time };
        Self {
            model: dated(self.model),
            chat_agent: dated(self.chat_agent),
            commands_ask: dated(self.commands_ask),
            slack: dated(self.slack),
            memory: dated(self.memory),
            telegram: dated(self.telegram),
            discord: dated(self.discord),
            assistant: dated(self.assistant),
            instructions: dated(self.instructions),
            language: dated(self.language),
        }
    }
}

/// One connector as a PC shares it: when it was last added, changed or taken away, and what it
/// is, or nothing once it was taken away or now stays on that PC. A dotori from before
/// `Ask::Auto` reads none of the settings beside a word it does not know, so that choice travels
/// as `Ask::Changes`, the closest one it knows, with `judged` beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SharedConnector {
    pub(crate) name: String,
    pub(crate) at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) connector: Option<RelaySettings>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) judged: bool,
}

impl SharedConnector {
    fn new(name: &str, at: i64, connector: Option<&RelaySettings>) -> Self {
        let mut connector = connector.cloned();
        let auto = connector
            .as_mut()
            .filter(|connector| connector.ask == Ask::Auto);
        let judged = auto.is_some();
        if let Some(connector) = auto {
            connector.ask = Ask::Changes;
        }
        Self {
            name: name.to_owned(),
            at,
            connector,
            judged,
        }
    }

    fn into_kept(self) -> Option<RelaySettings> {
        let ask = self.judged.then_some(Ask::Auto);
        self.connector.map(|connector| RelaySettings {
            ask: ask.unwrap_or(connector.ask),
            ..connector
        })
    }

    fn is_ours_from_before_auto(&self, ours: &RelaySettings) -> bool {
        self.judged && self.connector.as_ref() == Some(ours)
    }

    fn all_of(settings: &Settings, kept: &BTreeMap<String, i64>) -> Vec<Self> {
        let mut found: BTreeMap<&str, i64> = kept
            .iter()
            .filter_map(|(key, at)| Some((connector_of_time(key)?, *at)))
            .collect();
        for connector in settings.mcp.iter().filter(|connector| connector.shared()) {
            found.entry(&connector.name).or_insert(0);
        }
        found
            .into_iter()
            .map(|(name, at)| {
                let connector = settings
                    .mcp
                    .iter()
                    .find(|connector| connector.name == name && connector.shared());
                Self::new(name, at, connector)
            })
            .collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Stamped {
    times: Times,
    shared: Shared,
    connectors: Vec<SharedConnector>,
}

impl Shared {
    pub(crate) fn of(settings: &Settings) -> Self {
        Self {
            model: settings.model.clone(),
            chat_agent: settings.chat_agent,
            commands_ask: settings.commands_ask,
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
    told_by: Mutex<BTreeSet<String>>,
}

/// The names of the settings parts every PC shares whole. The connectors are shared one by one.
pub(crate) const SHARED_PARTS: [&str; 10] = [
    "model",
    "chat_agent",
    COMMANDS_ASK,
    "slack",
    "memory",
    "telegram",
    "discord",
    "assistant",
    instructions::PART,
    "language",
];

/// Whether `heard` carries another PC's settings.
pub(crate) fn shares(heard: &Heard) -> bool {
    heard.message.get("kind").and_then(Value::as_str) == Some("settings")
}

impl SettingsCopies {
    pub(crate) fn new(settings: PathBuf) -> Self {
        Self {
            settings,
            told_by: Mutex::default(),
        }
    }

    /// Whether the PC with `key` gave its settings since dotori started, and they were taken.
    pub(crate) fn took_from(&self, key: &str) -> bool {
        self.told_by.lock().expect("unpoisoned").contains(key)
    }

    fn read(&self) -> Result<(Settings, Stamped), String> {
        let (settings, kept) = Settings::load_timed(&self.settings)?;
        let stamped = Stamped {
            times: Times::of(&kept),
            shared: Shared::of(&settings),
            connectors: SharedConnector::all_of(&settings, &kept),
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
    ///
    /// Connectors are the exception: each goes by its own time, because connectors are added on
    /// the PC at hand, and a PC that was away keeps the ones added there meanwhile. A connector
    /// that stays on this PC is never replaced or taken away by another PC's of the same name,
    /// and one that would start a program or reach into this PC is never taken.
    pub(crate) fn take(
        &self,
        times: Times,
        shared: Shared,
        connectors: Vec<SharedConnector>,
        joining: bool,
    ) -> Result<bool, String> {
        Settings::take_parts(&self.settings, |settings, kept| {
            let here = Times::of(kept);
            let mine = if joining { here.changed_here() } else { here };
            let mut taken = Vec::new();
            if times.model > mine.model && shared.model != settings.model {
                settings.model = shared.model;
                taken.push(("model", times.model));
            }
            if times.chat_agent > mine.chat_agent && shared.chat_agent != settings.chat_agent {
                settings.chat_agent = shared.chat_agent;
                taken.push(("chat_agent", times.chat_agent));
            }
            if times.commands_ask > mine.commands_ask
                && shared.commands_ask != settings.commands_ask
            {
                settings.commands_ask = shared.commands_ask;
                taken.push((COMMANDS_ASK, times.commands_ask));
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
            if let Some(at) = take_connectors(settings, kept, connectors) {
                taken.push(("mcp", at));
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
            "connectors": stamped.connectors,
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
    /// was. A part or a connector dated more than a day ahead is left out, and the rest is
    /// taken.
    pub(crate) fn take_heard(&self, heard: &Heard, joining: bool) -> bool {
        if !shares(heard) {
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
        let connectors = match heard.message.get("connectors") {
            None => Some(Vec::new()),
            Some(connectors) => {
                serde_json::from_value::<Vec<SharedConnector>>(connectors.clone()).ok()
            }
        };
        let (Some(times), Some(shared), Some(connectors)) = (times, shared, connectors) else {
            eprintln!(
                "dotori: settings from {} do not read here; is it a newer dotori?",
                heard.device
            );
            return true;
        };
        let latest = now_ms().saturating_add(FUTURE_TAKEN);
        let times = times.none_after(latest);
        let connectors = connectors
            .into_iter()
            .filter(|connector| connector.at <= latest)
            .collect();
        let taken = self.take(times, shared, connectors, joining);
        if taken.is_ok() {
            self.told_by
                .lock()
                .expect("unpoisoned")
                .insert(heard.public_key.clone());
        }
        match taken {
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
        let mut sent = self
            .current()
            .map(|stamped| (stamped.times, stamped.connectors));
        let mut every = time::interval(LOOK_EVERY);
        loop {
            every.tick().await;
            let Some(stamped) = self.current() else {
                continue;
            };
            let now = (stamped.times, stamped.connectors);
            if sent.as_ref() != Some(&now)
                && let Some(message) = self.message()
            {
                linked.hub.broadcast(&message);
                sent = Some(now);
            }
        }
    }
}

fn take_connectors(
    settings: &mut Settings,
    kept: &mut BTreeMap<String, i64>,
    theirs: Vec<SharedConnector>,
) -> Option<i64> {
    let mut latest = None;
    for their in theirs {
        if !crate::connector_add::name_fits(&their.name)
            || their
                .connector
                .as_ref()
                .is_some_and(|connector| connector.name != their.name || !connector.shared())
        {
            continue;
        }
        let place = settings
            .mcp
            .iter()
            .position(|connector| connector.name == their.name);
        if place.is_some_and(|place| !settings.mcp[place].shared()) {
            continue;
        }
        let key = connector_time(&their.name);
        let ours = kept.get(&key).copied().or(place.map(|_| 0));
        let completes = ours == Some(their.at)
            && place.is_some_and(|place| their.is_ours_from_before_auto(&settings.mcp[place]));
        if ours.is_some_and(|ours| their.at <= ours) && !completes {
            continue;
        }
        let at = their.at;
        kept.insert(key, at);
        let changed = match (place, their.into_kept()) {
            (Some(place), Some(connector)) if settings.mcp[place] != connector => {
                settings.mcp[place] = connector;
                true
            }
            (Some(place), None) => {
                settings.mcp.remove(place);
                true
            }
            (None, Some(connector)) => {
                settings.mcp.push(connector);
                true
            }
            _ => false,
        };
        if changed {
            latest = latest.max(Some(at));
        }
    }
    latest
}

#[cfg(test)]
#[path = "settings_copies.test.rs"]
mod tests;
