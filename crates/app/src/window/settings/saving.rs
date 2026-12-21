//! Saving what the owner typed: checking each part and writing the settings and keys.

use std::mem;
use std::path::PathBuf;

use dotori_core::clock::now_ms;
use dotori_secret::Secret;
use gpui::Context;
use gpui::SharedString;

use crate::accounts;
use crate::first_run::Step;
use crate::secrets;
use crate::settings::ASSISTANT_NAME;
use crate::settings::ASSISTANT_NAME_LONGEST;
use crate::settings::AssistantSettings;
use crate::settings::BrowserSettings;
use crate::settings::PC_NAME_LONGEST;
use crate::settings::PcSettings;
use crate::settings::Settings;
use crate::settings::checked_name;
use crate::settings::optional_key;
use crate::window::identity;
use crate::window::identity::Identity;

use super::ALL_PARTS;
use super::ModelForm;
use super::Note;
use super::SettingsView;
use super::general::browser_file;
use super::vault::vault_failed;

fn pc_named(typed: &str) -> Result<Option<PcSettings>, String> {
    checked_name(typed, PC_NAME_LONGEST)?;
    Ok((!typed.is_empty()).then(|| PcSettings {
        name: Some(typed.to_owned()),
    }))
}

fn assistant_named(
    assistant: Option<AssistantSettings>,
    typed: &str,
) -> Result<Option<AssistantSettings>, String> {
    checked_name(typed, ASSISTANT_NAME_LONGEST)?;
    let mut assistant = assistant.unwrap_or_default();
    assistant.name = (!typed.is_empty() && typed != ASSISTANT_NAME).then(|| typed.to_owned());
    Ok((assistant != AssistantSettings::default()).then_some(assistant))
}

impl SettingsView {
    pub(super) fn save_part(&mut self, part: &'static str, quiet: bool, cx: &mut Context<Self>) {
        let shown = self.shown_part(part, cx);
        if self.walk.is_some() || self.saved.get(part) == Some(&shown) {
            return;
        }
        let unpicked =
            !self.provider.knows_models() && self.model.read(cx).text().trim().is_empty();
        if part == "model" && unpicked {
            return;
        }
        if part == "memory" && self.search_unfinished(cx) {
            return;
        }
        if part == "dictation" && self.dictation_unfinished(cx) {
            return;
        }
        let gaps = self.gaps(&[part], cx);
        if !quiet || gaps.is_empty() {
            self.gaps.retain(|gap| gap.part != part);
        }
        if !gaps.is_empty() {
            if !quiet {
                self.gaps.extend(gaps);
            }
            cx.notify();
            return;
        }
        let model = self.model_form(cx);
        match self.persist_with(&model, &[part], cx) {
            Ok(()) => {
                if part == "browser" {
                    let cleaned = self.shown_part(part, cx);
                    self.browser_path
                        .update(cx, |input, cx| input.set_text(&cleaned, cx));
                }
                self.saved.insert(part, self.shown_part(part, cx));
                self.note = None;
            }
            Err(_) if quiet => {}
            Err(error) => self.note = Some(Note::Failed(SharedString::from(error))),
        }
        cx.notify();
    }

    /// Saves every part as the owner leaves the settings, then drops the keys nothing reads any
    /// more.
    pub(crate) fn save_all(&mut self, cx: &mut Context<Self>) {
        for part in ALL_PARTS {
            self.save_part(part, true, cx);
        }
        self.save_instructions(cx);
        self.drop_unused_keys();
    }

    /// Saves every part as the owner closes the window, unless the walk is still going.
    pub(crate) fn save_on_close(&mut self, cx: &mut Context<Self>) {
        if self.walk.is_none() {
            self.save_all(cx);
        }
    }

    pub(super) fn persist(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let model = self.model_form(cx);
        let parts = self.walk.map_or(&ALL_PARTS[..], Step::parts);
        self.persist_with(&model, parts, cx)
    }

    pub(super) fn model_form(&self, cx: &Context<Self>) -> ModelForm {
        ModelForm {
            form: self.form(cx),
            key: Secret::new(self.api_key.read(cx).text().trim().to_owned()),
        }
    }

    pub(super) fn persist_with(
        &mut self,
        model: &ModelForm,
        parts: &[&'static str],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let slack = self.slack_form(cx);
        let telegram = self.telegram_form(cx);
        let discord = self.discord_form(cx);
        let typed_name = self.name.read(cx).text().trim().to_owned();
        let typed_pc = self.pcs.read(cx).typed_name(cx);
        let memory = self.memory_settings(cx);
        let dictation = self.dictation_settings(cx);
        let owns = |part: &str| parts.contains(&part);
        let owns_search = owns("memory") && !self.search_unfinished(cx);
        let owns_dictation = owns("dictation") && !self.dictation_unfinished(cx);
        let wanted = Settings::load(&self.home.settings()).and_then(|on_disk| {
            Ok(Settings {
                model: if owns("model") {
                    model.form.clone().settings()?
                } else {
                    on_disk.model.clone()
                },
                chat_agent: if owns("chat_agent") {
                    self.chat_kind()
                } else {
                    on_disk.chat_agent
                },
                sub_sessions: if owns("sub_sessions") {
                    self.sub_session_settings()
                } else {
                    on_disk.sub_sessions.clone()
                },
                memory: if owns_search {
                    memory.clone()
                } else {
                    on_disk.memory.clone()
                },
                dictation: if owns_dictation {
                    dictation.clone()
                } else {
                    on_disk.dictation.clone()
                },
                slack: if owns("slack") {
                    slack.settings()?
                } else {
                    on_disk.slack.clone()
                },
                telegram: if owns("telegram") {
                    telegram.settings()?
                } else {
                    on_disk.telegram.clone()
                },
                discord: if owns("discord") {
                    discord.settings()?
                } else {
                    on_disk.discord.clone()
                },
                assistant: if owns("assistant") {
                    assistant_named(on_disk.assistant.clone(), &typed_name)?
                } else {
                    on_disk.assistant.clone()
                },
                pc: if owns("pc") {
                    pc_named(&typed_pc)?
                } else {
                    on_disk.pc.clone()
                },
                browser: if owns("browser") {
                    let typed = browser_file(self.browser_path.read(cx).text());
                    (!typed.is_empty()).then(|| BrowserSettings {
                        path: Some(PathBuf::from(typed)),
                    })
                } else {
                    on_disk.browser.clone()
                },
                ..on_disk
            })
        });
        let saved = wanted.and_then(|settings| {
            let typed = self.typed_secrets(model, parts, cx);
            if let Some(gap) = self.gaps(parts, cx).first() {
                return Err(gap.words.to_string());
            }
            self.keep_secrets(&typed, cx)?;
            let used_before = Settings::load(&self.home.settings())?.used_secrets();
            settings.save_parts(&self.home.settings(), parts)?;
            let used_after = settings.used_secrets();
            self.earlier = settings;
            identity::choose(Identity::read(&self.home.settings()));
            for name in used_before {
                if !used_after.contains(&name) && !self.unused.contains(&name) {
                    self.unused.push(name);
                }
            }
            Ok(())
        });
        self.kept = self.vault.names().unwrap_or_default();
        self.sites = accounts::sites(&self.vault).unwrap_or_default();
        self.named = secrets::named(&self.vault).unwrap_or_default();
        saved
    }

    fn drop_unused_keys(&mut self) {
        let unused = mem::take(&mut self.unused);
        let Ok(used) =
            Settings::load(&self.home.settings()).map(|settings| settings.used_secrets())
        else {
            return;
        };
        let kept = self.vault.names().unwrap_or_default();
        for name in unused {
            if !used.contains(&name) && kept.contains(&name) {
                let _ = self
                    .vault
                    .remove(&name, now_ms())
                    .map_err(|error| vault_failed(false, &error));
            }
        }
        self.kept = self.vault.names().unwrap_or_default();
    }

    pub(super) fn model_key_missing(&self) -> bool {
        let name = self.api_key_name();
        !optional_key(name) && !self.kept.iter().any(|kept| kept == name)
    }
}

#[cfg(test)]
#[path = "saving.test.rs"]
mod tests;
