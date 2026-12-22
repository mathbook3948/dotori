//! The model part: what carries the conversation and its model, the model memory search finds
//! meaning with, and the one that writes down what the owner dictates.

use dotori_core::clock::now_ms;
use dotori_http::WebAddress;
use dotori_link::window::SettingsRow;
use dotori_link::window::SettingsValue;
use dotori_mcp::fetch::Url;

use crate::language;
use crate::settings::DICTATION_KEY;
use crate::settings::EMBEDDING_KEY;
use crate::settings::LARGEST_CONTEXT_WINDOW;
use crate::settings::LARGEST_MAX_TOKENS;
use crate::settings::Provider;
use crate::settings::RunnerKind;
use crate::settings::Settings;
use crate::settings::choices;
use crate::settings::choices::LOCAL_DICTATION;
use crate::settings::drafts::ApiFields;
use crate::settings::local_model;
use crate::settings::served::Asked;
use crate::settings::served::Served;
use crate::settings::served::usual_address;
use crate::vault::lookup;
use crate::words::words;

use super::Pages;
use super::rows::choice;
use super::rows::grouped;
use super::rows::number;
use super::rows::option;
use super::rows::row;
use super::rows::shown;
use super::rows::text;

const MODEL: &str = "model";
const CHAT_AGENT: &str = "chat_agent";
const MEMORY: &str = "memory";
const DICTATION: &str = "dictation";

pub(super) const CHAT_BY: &str = "chat_by";
pub(super) const PROVIDER: &str = "provider";
pub(super) const ADDRESS: &str = "base_url";
pub(super) const CHAT_MODEL: &str = "chat_model";
pub(super) const SUMMARY_MODEL: &str = "summary_model";
pub(super) const API_KEY: &str = "api_key";
pub(super) const EFFORT: &str = "effort";
pub(super) const CONTEXT_WINDOW: &str = "context_window";
pub(super) const MAX_TOKENS: &str = "max_tokens";
/// The rows of the memory search and the dictation, by what follows this in their ids.
pub(super) const SEARCH: &str = "search:";
pub(super) const HEARD: &str = "dictation:";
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

fn not_empty(typed: &str) -> Option<String> {
    let typed = typed.trim();
    (!typed.is_empty()).then(|| typed.to_owned())
}

/// Whether `one` and `other` are the same place, so a key given for one may go to the other.
fn same_place(one: &str, other: &str) -> bool {
    match (Url::parse(one), Url::parse(other)) {
        (Ok(one), Ok(other)) => one.origin() == other.origin(),
        _ => one == other,
    }
}

impl Pages {
    /// The rows of the model part.
    pub(super) fn model_rows(&self, settings: &Settings) -> Vec<SettingsRow> {
        let said = &words().settings;
        let memory = self.typed().drafts.memory(&settings.memory);
        let dictation = self.typed().drafts.dictation(&settings.dictation);
        let local = local_model(language::saved(&self.path));
        grouped(said.model_title, self.chat_rows(settings))
            .chain(grouped(
                said.search_title,
                self.api_rows(
                    SEARCH,
                    &memory,
                    said.search_by,
                    local.title(),
                    EMBEDDING_KEY,
                    true,
                ),
            ))
            .chain(grouped(
                said.dictation_title,
                self.api_rows(
                    HEARD,
                    &dictation,
                    said.search_by,
                    LOCAL_DICTATION,
                    DICTATION_KEY,
                    false,
                ),
            ))
            .collect()
    }

    fn chat_rows(&self, settings: &Settings) -> Vec<SettingsRow> {
        let said = &words().settings;
        let chat_by = choices::chat_by(settings.chat_agent, settings.runner_kinds());
        let by_agent = !chat_by.chosen.is_empty();
        let mut rows = Vec::new();
        if chat_by.all.len() > 1 {
            rows.push(row(CHAT_BY, said.chat_by, choice(chat_by, "")));
        }
        if by_agent {
            return rows;
        }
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
                if unlisted(provider, &served) {
                    text(model.as_str(), MODEL_LONGEST, said.choose_model)
                } else {
                    choice(
                        choices::chat_models(provider, &model, &served),
                        said.choose_model,
                    )
                },
            )
        });
        let summary = form.summary_model.clone().unwrap_or_default();
        rows.push(row(
            SUMMARY_MODEL,
            said.summary_model,
            if unlisted(provider, &served) {
                text(summary, MODEL_LONGEST, said.same_as_chat)
            } else {
                choice(
                    choices::summary_models(provider, &summary, &served),
                    said.choose_model,
                )
            },
        ));
        rows.push(row(API_KEY, said.api_key, self.secret(provider.key_name())));
        if provider.has_effort() {
            let effort = form.effort.clone().unwrap_or_default();
            rows.push(row(
                EFFORT,
                said.effort,
                choice(choices::efforts(&model, &effort), ""),
            ));
        }
        rows.push(row(
            CONTEXT_WINDOW,
            said.context_window,
            number(form.context_window, said.default_pick),
        ));
        rows.push(row(
            MAX_TOKENS,
            said.max_tokens,
            number(form.max_tokens, said.default_pick),
        ));
        rows
    }

    fn api_rows(
        &self,
        ids: &str,
        fields: &ApiFields,
        by: &str,
        local: &str,
        key: &str,
        sized: bool,
    ) -> Vec<SettingsRow> {
        let said = &words().settings;
        let id = |field: &str| format!("{ids}{field}");
        let mut rows = vec![row(
            id(BY),
            by,
            SettingsValue::Choice {
                chosen: String::from(if fields.on { API } else { LOCAL }),
                options: vec![
                    option(LOCAL, said.search_local),
                    option(API, said.openai_compatible),
                ],
                blank: String::new(),
            },
        )];
        if !fields.on {
            rows.push(row(id(API_MODEL), said.model, shown(local)));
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
        rows.push(row(id(API_KEY), said.api_key, self.secret(key)));
        if sized {
            rows.push(row(
                id(DIMENSIONS),
                said.dimensions,
                number(fields.dimensions, said.server_chooses),
            ));
        }
        rows
    }

    fn secret(&self, name: &str) -> SettingsValue {
        SettingsValue::Secret {
            set: self.vault.get(name).is_ok_and(|kept| kept.is_some()),
        }
    }

    fn served(&self, provider: Provider, address: &str) -> Served {
        let key = lookup(&self.vault)(provider.key_name());
        self.lookups.served(Asked::of(provider, address, key))
    }

    /// Asks the provider chosen for its models, and says whether it did.
    pub(super) fn list_models(&self, settings: &Settings) -> bool {
        if choices::chat_agent(settings.chat_agent).is_some() {
            return false;
        }
        let form = self.typed().drafts.model(&settings.model).form;
        let key = lookup(&self.vault)(form.provider.key_name());
        Asked::of(
            form.provider,
            form.base_url.as_deref().unwrap_or_default(),
            key,
        )
        .is_ok_and(|asked| self.lookups.list(asked))
    }

    /// Sets a row of the model part.
    pub(super) fn set_model(&self, id: &str, value: &str) -> Result<(), String> {
        if let Some(field) = id.strip_prefix(SEARCH) {
            return self.set_search(field, value);
        }
        if let Some(field) = id.strip_prefix(HEARD) {
            return self.set_dictation(field, value);
        }
        if id == CHAT_BY {
            return self.set_chat_by(value);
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

    fn set_chat_by(&self, value: &str) -> Result<(), String> {
        let kind = RunnerKind::ALL
            .into_iter()
            .find(|kind| kind.code() == value);
        Settings::change_part(&self.path, CHAT_AGENT, |settings| {
            let offered = choices::chat_by(settings.chat_agent, settings.runner_kinds());
            if !offered.all.iter().any(|choice| choice.value == value) {
                return Err(value.to_owned());
            }
            settings.chat_agent = kind;
            Ok(())
        })?
    }

    fn set_search(&self, field: &str, value: &str) -> Result<(), String> {
        let settings = Settings::load(&self.path)?;
        let mut fields = self.typed().drafts.memory(&settings.memory);
        if !self.set_api(&mut fields, field, value, EMBEDDING_KEY)? {
            return Ok(());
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

    fn set_dictation(&self, field: &str, value: &str) -> Result<(), String> {
        let settings = Settings::load(&self.path)?;
        let mut fields = self.typed().drafts.dictation(&settings.dictation);
        if !self.set_api(&mut fields, field, value, DICTATION_KEY)? {
            return Ok(());
        }
        let mut dictation = settings.dictation;
        if fields.whole() {
            dictation = fields.dictation();
            Settings::change_part(&self.path, DICTATION, |settings| {
                settings.dictation.clone_from(&dictation);
            })?;
        }
        self.typed().drafts.keep_dictation(dictation, fields);
        Ok(())
    }

    /// Sets one field of an API and says whether `fields` changed, which a key never does.
    fn set_api(
        &self,
        fields: &mut ApiFields,
        field: &str,
        value: &str,
        key: &'static str,
    ) -> Result<bool, String> {
        let said = &words().settings;
        let typed = value.trim();
        match field {
            API_KEY => {
                self.keep_key(key, value)?;
                return Ok(false);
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
                    return Ok(false);
                }
                let before = std::mem::replace(&mut fields.base_url, typed.to_owned());
                if !same_place(&before, typed) {
                    self.leave_key(key, !before.is_empty())?;
                }
            }
            API_MODEL => {
                if typed.is_empty() {
                    return Ok(false);
                }
                typed.clone_into(&mut fields.model);
            }
            DIMENSIONS => {
                fields.dimensions = choices::typed_count(value, u32::MAX)
                    .map_err(|()| String::from(said.whole_number))?;
            }
            _ => return Err(String::from(said.not_on_phone)),
        }
        Ok(true)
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

    /// Forgets the key kept under `name` before the address it goes to changes to another place,
    /// so a key given for one server never reaches another. A key typed on a phone before there
    /// was any address, when `moved` is false, was meant for the new one and stays.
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

/// Whether the owner has to type a model, because the provider listed none to pick from.
fn unlisted(provider: Provider, served: &Served) -> bool {
    !provider.knows_models()
        && match served {
            Served::Failed(_) => true,
            Served::Found(names) => names.is_empty(),
            Served::Unasked | Served::NoKey | Served::Asking => false,
        }
}

#[cfg(test)]
#[path = "model.test.rs"]
mod tests;
