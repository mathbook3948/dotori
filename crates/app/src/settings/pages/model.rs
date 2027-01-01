//! The model part: the model that carries the conversation, and the one memory search finds
//! meaning with.

use dotori_connectors::llm::anthropic::DEFAULT_MAX_TOKENS;
use dotori_core::clock::now_ms;
use dotori_http::WebAddress;
use dotori_link::window::SettingsRow;
use dotori_link::window::SettingsValue;
use dotori_mcp::fetch::Url;
use dotori_memory::LocalModel;

use crate::language;
use crate::settings::EMBEDDING_KEY;
use crate::settings::LARGEST_CONTEXT_WINDOW;
use crate::settings::LARGEST_MAX_TOKENS;
use crate::settings::Provider;
use crate::settings::RunnerKind;
use crate::settings::Settings;
use crate::settings::choices;
use crate::settings::choices::Choices;
use crate::settings::drafts::ApiFields;
use crate::settings::local_model;
use crate::settings::served::Asked;
use crate::settings::served::Served;
use crate::settings::served::usual_address;
use crate::vault::lookup;
use crate::words::words;

use super::Pages;
use super::rows::choice;
use super::rows::choice_or_typed;
use super::rows::grouped;
use super::rows::number;
use super::rows::option;
use super::rows::row;
use super::rows::shown;
use super::rows::text;

const MODEL: &str = "model";
const MEMORY: &str = "memory";
const CHAT_AGENT: &str = "chat_agent";

pub(super) const CHAT_BY: &str = "chat_by";
pub(super) const PROVIDER: &str = "provider";
pub(super) const ADDRESS: &str = "base_url";
pub(super) const CHAT_MODEL: &str = "chat_model";
pub(super) const SUMMARY_MODEL: &str = "summary_model";
pub(super) const API_KEY: &str = "api_key";
pub(super) const EFFORT: &str = "effort";
pub(super) const CONTEXT_WINDOW: &str = "context_window";
pub(super) const SUMMARY_CONTEXT_WINDOW: &str = "summary_context_window";
pub(super) const MAX_TOKENS: &str = "max_tokens";
/// The rows of the memory search, by what follows this in their ids.
pub(super) const SEARCH: &str = "search:";
const BY: &str = "by";
const API_MODEL: &str = "model";
const DIMENSIONS: &str = "dimensions";
const LOCAL: &str = "local";
const API: &str = "api";

const MODEL_LONGEST: u32 = 200;
const ADDRESS_LONGEST: u32 = 2_000;
const ADDRESS_BLANK: &str = "https://";

fn provider_id(provider: Provider) -> &'static str {
    match provider {
        Provider::Anthropic => "anthropic",
        Provider::Openai => "openai",
        Provider::OpenaiCompatible => "openai_compatible",
    }
}

fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Anthropic => "Anthropic",
        Provider::Openai => "OpenAI",
        Provider::OpenaiCompatible => words().settings.openai_compatible,
    }
}

fn chat_agent(settings: &Settings) -> Option<RunnerKind> {
    settings.chat_agent.filter(|kind| kind.agent().chats())
}

fn chat_agents(settings: &Settings) -> Vec<RunnerKind> {
    let registered = settings
        .sub_sessions
        .iter()
        .flat_map(|kept| &kept.providers);
    let kinds: Vec<RunnerKind> = registered.map(|provider| provider.kind).collect();
    RunnerKind::ALL
        .into_iter()
        .filter(|kind| kind.agent().chats())
        .filter(|kind| chat_agent(settings) == Some(*kind) || kinds.contains(kind))
        .collect()
}

fn key_blank(provider: Provider) -> &'static str {
    provider
        .key_example()
        .unwrap_or(words().onboarding.key_optional)
}

fn not_empty(typed: &str) -> Option<String> {
    let typed = typed.trim();
    (!typed.is_empty()).then(|| typed.to_owned())
}

fn same_place(one: &str, other: &str) -> bool {
    match (Url::parse(one), Url::parse(other)) {
        (Ok(one), Ok(other)) => one.origin() == other.origin(),
        _ => one == other,
    }
}

impl Pages {
    /// The rows of the model part.
    pub(super) fn model_rows(&self, settings: &Settings) -> Vec<SettingsRow> {
        let by = chat_agent(settings).map(|agent| {
            row(
                CHAT_BY,
                words().settings.chat_by,
                shown(agent.default_label()),
            )
        });
        self.rows_under(by, settings)
    }

    /// The rows of the model part with who carries the conversation to choose, once there is a
    /// coding agent that may.
    pub(super) fn desk_model_rows(&self, settings: &Settings) -> Vec<SettingsRow> {
        let said = &words().settings;
        let agents = chat_agents(settings);
        let by = (!agents.is_empty()).then(|| {
            let mut options = vec![option("", said.chat_by_model)];
            options.extend(
                agents
                    .into_iter()
                    .map(|kind| option(kind.code(), &kind.default_label())),
            );
            row(
                CHAT_BY,
                said.chat_by,
                SettingsValue::Choice {
                    chosen: chat_agent(settings)
                        .map_or_else(String::new, |kind| kind.code().to_owned()),
                    options,
                    blank: String::new(),
                    longest: None,
                },
            )
        });
        self.rows_under(by, settings)
    }

    fn rows_under(&self, by: Option<SettingsRow>, settings: &Settings) -> Vec<SettingsRow> {
        let said = &words().settings;
        let memory = self.typed().drafts.memory(&settings.memory);
        let local = local_model(language::saved(&self.path));
        grouped(
            said.model_title,
            "",
            by.into_iter().chain(self.chat_rows(settings)).collect(),
        )
        .chain(grouped(
            said.search_title,
            &(said.search_about)(),
            self.search_rows(&memory, local),
        ))
        .collect()
    }

    fn chat_rows(&self, settings: &Settings) -> Vec<SettingsRow> {
        let said = &words().settings;
        if chat_agent(settings).is_some() {
            return Vec::new();
        }
        let mut rows = Vec::new();
        let form = self.typed().drafts.model(&settings.model).form;
        let provider = form.provider;
        let address = form.base_url.clone().unwrap_or_default();
        let model = form.model.clone().unwrap_or_default();
        let served = self.served(provider, &address);
        rows.push(row(
            PROVIDER,
            said.provider,
            SettingsValue::Choice {
                chosen: provider_id(provider).to_owned(),
                options: Provider::ALL
                    .into_iter()
                    .map(|provider| option(provider_id(provider), provider_name(provider)))
                    .collect(),
                blank: String::new(),
                longest: None,
            },
        ));
        rows.push(row(
            ADDRESS,
            said.base_url,
            text(
                address.as_str(),
                ADDRESS_LONGEST,
                usual_address(provider).unwrap_or(ADDRESS_BLANK),
            ),
        ));
        rows.push(SettingsRow {
            under: served
                .line(provider, &address)
                .map(|(line, _)| line.to_owned()),
            ..row(
                CHAT_MODEL,
                said.chat_model,
                model_value(
                    provider,
                    &served,
                    choices::chat_models(provider, &model, &served),
                    said.choose_model,
                ),
            )
        });
        let summary = form.summary_model.clone().unwrap_or_default();
        rows.push(row(
            SUMMARY_MODEL,
            said.summary_model,
            model_value(
                provider,
                &served,
                choices::summary_models(provider, &summary, &served),
                said.same_as_chat,
            ),
        ));
        rows.push(row(
            API_KEY,
            said.api_key,
            self.secret(provider.key_name(), key_blank(provider)),
        ));
        let effort = form.effort.clone().unwrap_or_default();
        rows.push(row(
            EFFORT,
            said.effort,
            choice(choices::efforts(provider, &model, &effort), ""),
        ));
        let reply = match provider {
            Provider::Anthropic => DEFAULT_MAX_TOKENS.to_string(),
            Provider::Openai | Provider::OpenaiCompatible => said.server_chooses.to_owned(),
        };
        rows.push(row(
            CONTEXT_WINDOW,
            said.context_window,
            number(
                form.context_window,
                &form.default_context_window().to_string(),
            ),
        ));
        rows.push(row(
            SUMMARY_CONTEXT_WINDOW,
            said.summary_context_window,
            number(
                form.summary_context_window,
                &form.default_summary_context_window().to_string(),
            ),
        ));
        rows.push(row(
            MAX_TOKENS,
            said.max_tokens,
            number(form.max_tokens, &reply),
        ));
        rows
    }

    fn search_rows(&self, fields: &ApiFields, local: LocalModel) -> Vec<SettingsRow> {
        let said = &words().settings;
        let id = |field: &str| format!("{SEARCH}{field}");
        let mut rows = vec![row(
            id(BY),
            said.search_by,
            SettingsValue::Choice {
                chosen: String::from(if fields.on { API } else { LOCAL }),
                options: vec![
                    option(LOCAL, said.search_on_pc),
                    option(API, said.openai_compatible),
                ],
                blank: String::new(),
                longest: None,
            },
        )];
        if !fields.on {
            rows.push(row(
                id(API_MODEL),
                said.model,
                SettingsValue::Shown {
                    text: local.title().to_owned(),
                    about: String::from(match local {
                        LocalModel::Korean => said.search_for_korean,
                        LocalModel::English => said.search_for_english,
                    }),
                },
            ));
            return rows;
        }
        rows.push(row(
            id(ADDRESS),
            said.base_url,
            text(fields.base_url.as_str(), ADDRESS_LONGEST, ADDRESS_BLANK),
        ));
        rows.push(row(
            id(API_MODEL),
            said.model,
            text(fields.model.as_str(), MODEL_LONGEST, ""),
        ));
        rows.push(row(
            id(API_KEY),
            said.api_key,
            self.secret(EMBEDDING_KEY, words().onboarding.key_optional),
        ));
        rows.push(row(
            id(DIMENSIONS),
            said.dimensions,
            number(fields.dimensions, said.server_chooses),
        ));
        rows
    }

    fn secret(&self, name: &str, blank: &str) -> SettingsValue {
        SettingsValue::Secret {
            set: self.vault.get(name).is_ok_and(|kept| kept.is_some()),
            blank: blank.to_owned(),
        }
    }

    fn served(&self, provider: Provider, address: &str) -> Served {
        let key = lookup(&self.vault)(provider.key_name());
        self.lookups.served(Asked::of(provider, address, key))
    }

    /// Asks the provider chosen for its models, and says whether it did.
    pub(super) fn list_models(&self, settings: &Settings) -> bool {
        if chat_agent(settings).is_some() {
            return false;
        }
        let form = self.typed().drafts.model(&settings.model).form;
        let key = lookup(&self.vault)(form.provider.key_name());
        Asked::of(
            form.provider,
            form.base_url.as_deref().unwrap_or_default(),
            key,
        )
        .is_ok_and(|asked| self.lookups.ask(asked))
    }

    /// Has the coding agent `value` names carry the conversation, or the model when it is empty.
    pub(super) fn set_chat_by(&self, value: &str) -> Result<(), String> {
        let settings = Settings::load(&self.path)?;
        let agent = match value {
            "" => None,
            code => Some(
                chat_agents(&settings)
                    .into_iter()
                    .find(|kind| kind.code() == code)
                    .ok_or_else(|| words().settings.chat_by_gone.to_owned())?,
            ),
        };
        Settings::change_part(&self.path, CHAT_AGENT, |settings| {
            settings.chat_agent = agent;
        })
    }

    /// Sets a row of the model part.
    pub(super) fn set_model(&self, id: &str, value: &str) -> Result<(), String> {
        if let Some(field) = id.strip_prefix(SEARCH) {
            return self.set_search(field, value);
        }
        let said = &words().settings;
        let settings = Settings::load(&self.path)?;
        let mut fields = self.typed().drafts.model(&settings.model);
        let form = &mut fields.form;
        let mut left = None;
        match id {
            API_KEY => return self.keep_key(form.provider.key_name(), value),
            PROVIDER => {
                let provider = Provider::ALL
                    .into_iter()
                    .find(|provider| provider_id(*provider) == value)
                    .ok_or_else(|| value.to_owned())?;
                fields.choose(provider);
            }
            ADDRESS => {
                let before = std::mem::replace(&mut form.base_url, not_empty(value));
                let sent = form
                    .base_url
                    .as_deref()
                    .filter(|_| form.provider.needs_key());
                if sent.is_some_and(|address| WebAddress::parse(address).is_err()) {
                    return Err(String::from(said.key_address_not_https));
                }
                let usual = usual_address(form.provider);
                let before = before.as_deref().or(usual);
                let now = form.base_url.as_deref().or(usual);
                left = now
                    .filter(|now| Some(*now) != usual)
                    .filter(|now| before.is_none_or(|before| !same_place(before, now)))
                    .map(|_| (form.provider.key_name(), before.is_some()));
            }
            CHAT_MODEL => {
                form.model = not_empty(value);
                if form.model.is_none() && !form.provider.knows_models() {
                    return Err(String::from(said.openai_needs_model));
                }
            }
            SUMMARY_MODEL => form.summary_model = not_empty(value),
            EFFORT => form.effort = not_empty(value),
            CONTEXT_WINDOW => {
                form.context_window = counted(value, LARGEST_CONTEXT_WINDOW)?;
            }
            SUMMARY_CONTEXT_WINDOW => {
                form.summary_context_window = counted(value, LARGEST_CONTEXT_WINDOW)?;
            }
            MAX_TOKENS => form.max_tokens = counted(value, LARGEST_MAX_TOKENS)?,
            _ => return Err(String::from(said.not_on_phone)),
        }
        if fields.form.reply_exceeds_window() {
            return Err(String::from(said.reply_exceeds_window));
        }
        if let Some((key, moved)) = left {
            self.leave_key(key, moved)?;
        }
        if !fields.whole() {
            self.typed().drafts.keep_model(settings.model, fields);
            return Ok(());
        }
        let model = fields.form.clone().settings()?;
        Settings::change_part(&self.path, MODEL, |settings| {
            settings.model = model.clone();
        })?;
        self.typed().drafts.keep_model(model, fields);
        Ok(())
    }

    fn set_search(&self, field: &str, value: &str) -> Result<(), String> {
        let said = &words().settings;
        let settings = Settings::load(&self.path)?;
        let mut fields = self.typed().drafts.memory(&settings.memory);
        let typed = value.trim();
        match field {
            API_KEY => {
                return self.keep_key(EMBEDDING_KEY, value);
            }
            BY => {
                fields.on = match value {
                    LOCAL => false,
                    API => true,
                    other => return Err(other.to_owned()),
                };
            }
            ADDRESS => {
                if typed.is_empty() {
                    return Ok(());
                }
                let before = std::mem::replace(&mut fields.base_url, typed.to_owned());
                if !same_place(&before, typed) {
                    self.leave_key(EMBEDDING_KEY, !before.is_empty())?;
                }
            }
            API_MODEL => {
                if typed.is_empty() {
                    return Ok(());
                }
                typed.clone_into(&mut fields.model);
            }
            DIMENSIONS => {
                fields.dimensions = choices::typed_count(value, u32::MAX)
                    .map_err(|()| String::from(said.whole_number))?;
            }
            _ => return Err(String::from(said.not_on_phone)),
        }
        let mut memory = settings.memory;
        if fields.whole() {
            memory = fields.memory();
            Settings::change_part(&self.path, MEMORY, |settings| {
                settings.memory.clone_from(&memory);
            })?;
        }
        self.typed().drafts.keep_memory(memory, fields);
        Ok(())
    }

    fn keep_key(&self, name: &'static str, value: &str) -> Result<(), String> {
        let typed = value.trim();
        if typed.is_empty() {
            return Ok(());
        }
        self.vault.set(name, typed, now_ms())?;
        self.typed().keys.insert(name);
        Ok(())
    }

    fn leave_key(&self, name: &'static str, moved: bool) -> Result<(), String> {
        let meant = self.typed().keys.remove(name);
        if (moved || !meant) && self.vault.get(name)?.is_some() {
            self.vault.remove(name, now_ms())?;
        }
        Ok(())
    }
}

fn counted(typed: &str, largest: u32) -> Result<Option<u32>, String> {
    choices::typed_count(typed, largest).map_err(|()| (words().settings.capacity_range)(largest))
}

fn model_value(
    provider: Provider,
    served: &Served,
    choices: Choices,
    blank: &str,
) -> SettingsValue {
    if provider.knows_models() {
        return choice(choices, blank);
    }
    let unlisted = match served {
        Served::Failed(_) => true,
        Served::Found(names) => names.is_empty(),
        Served::Unasked | Served::NoKey | Served::Asking => false,
    };
    if unlisted {
        text(choices.chosen, MODEL_LONGEST, blank)
    } else {
        choice_or_typed(choices, MODEL_LONGEST, blank)
    }
}

#[cfg(test)]
#[path = "model.test.rs"]
mod tests;
