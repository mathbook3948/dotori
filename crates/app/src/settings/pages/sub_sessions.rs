//! The sub-session part: the runners this PC registered, each with its name, its model and its
//! account, signing one in, and adding one.

use dotori_link::window::SettingsRow;
use dotori_link::window::SettingsValue;
use dotori_mcp::fetch::Url;

use crate::provider_status;
use crate::provider_status::Status;
use crate::settings::ProviderSettings;
use crate::settings::RunnerKind;
use crate::settings::Settings;
use crate::settings::choices;
use crate::settings::new_provider_id;
use crate::settings::runners::account_title;
use crate::settings::runners::state_line;
use crate::words::words;

use super::Pages;
use super::lookups::Step;
use super::rows::choice;
use super::rows::grouped;
use super::rows::option;
use super::rows::row;
use super::rows::shown;
use super::rows::text;

const SUB_SESSIONS: &str = "sub_sessions";

/// A row that belongs to one runner has its field, a colon and the runner's id for its own.
pub(super) const NAME: &str = "name";
pub(super) const MODEL: &str = "model";
pub(super) const ACCOUNT: &str = "account";
pub(super) const SIGN_IN: &str = "sign_in";
pub(super) const ADD_ACCOUNT: &str = "add_account";
pub(super) const PAGE: &str = "page";
pub(super) const CODE: &str = "code";
pub(super) const CANCEL: &str = "cancel";
pub(super) const REMOVE: &str = "remove";
pub(super) const ADD: &str = "add";

const NAME_LONGEST: u32 = 100;
const CODE_LONGEST: u32 = 2_000;

impl Pages {
    /// The rows of the sub-session part.
    pub(super) fn runner_rows(&self, settings: &Settings) -> Vec<SettingsRow> {
        let said = &words().settings;
        let mut rows: Vec<SettingsRow> = settings
            .sub_sessions
            .iter()
            .flat_map(|runners| &runners.providers)
            .flat_map(|runner| grouped(&runner.label, self.rows_of(runner)))
            .collect();
        let kinds = SettingsValue::Choice {
            chosen: String::new(),
            options: RunnerKind::ALL
                .into_iter()
                .map(|kind| option(kind.code(), &kind.default_label()))
                .collect(),
            blank: String::new(),
        };
        rows.extend(grouped(
            said.provider_new,
            vec![row(ADD, said.provider_add, kinds)],
        ));
        rows
    }

    fn rows_of(&self, runner: &ProviderSettings) -> Vec<SettingsRow> {
        let said = &words().settings;
        let id = |field: &str| format!("{field}:{}", runner.id);
        let status = self.lookups.status(runner);
        let model = runner.model.as_deref().unwrap_or_default();
        let mut rows = vec![
            SettingsRow {
                under: status.as_ref().and_then(state_line),
                ..row(
                    id(NAME),
                    said.provider_name,
                    text(runner.label.as_str(), NAME_LONGEST, ""),
                )
            },
            row(
                id(MODEL),
                said.model,
                choice(
                    choices::runner_models(&self.lookups.models(runner), model),
                    "",
                ),
            ),
        ];
        if runner.kind.has_accounts() {
            rows.push(row(
                id(ACCOUNT),
                said.account,
                self.accounts(runner, status.as_ref()),
            ));
            rows.extend(self.sign_in_rows(runner, status.as_ref()));
        }
        rows.push(row(
            id(REMOVE),
            said.provider_remove,
            SettingsValue::Action { removes: true },
        ));
        rows
    }

    fn accounts(&self, runner: &ProviderSettings, status: Option<&Status>) -> SettingsValue {
        let kept = provider_status::accounts(&self.home, runner.kind);
        let own = status.filter(|_| runner.account.is_none());
        let mut options = vec![option("", &account_title(None, own))];
        options.extend(
            kept.iter()
                .map(|account| option(&account.id, &account_title(Some(account), None))),
        );
        let chosen = runner.account.clone().unwrap_or_default();
        if !options.iter().any(|option| option.id == chosen) {
            options.push(option(&chosen, words().settings.account_unnamed));
        }
        SettingsValue::Choice {
            chosen,
            options,
            blank: String::new(),
        }
    }

    fn sign_in_rows(&self, runner: &ProviderSettings, status: Option<&Status>) -> Vec<SettingsRow> {
        let said = &words().settings;
        let id = |field: &str| format!("{field}:{}", runner.id);
        let does = SettingsValue::Action { removes: false };
        let Some(seen) = self.lookups.signing(&runner.id) else {
            let again = matches!(status, Some(Status::SignedOut { .. }))
                .then(|| row(id(SIGN_IN), words().chat.log_in, does.clone()));
            let add = row(id(ADD_ACCOUNT), said.account_add, does);
            return again.into_iter().chain([add]).collect();
        };
        let mut rows = Vec::new();
        rows.push(match &seen.url {
            Some(url) => row(
                id(PAGE),
                said.account_waiting,
                SettingsValue::Link {
                    text: Url::parse(url)
                        .ok()
                        .and_then(|url| url.host_str().map(str::to_owned))
                        .unwrap_or_default(),
                    url: url.clone(),
                },
            ),
            None => row(id(PAGE), said.account_starting, shown("")),
        });
        if runner.kind == RunnerKind::ClaudeCode && seen.url.is_some() {
            rows.push(row(
                id(CODE),
                said.account_code_hint,
                text("", CODE_LONGEST, ""),
            ));
        }
        if runner.kind == RunnerKind::Codex
            && let Some(code) = &seen.code
        {
            rows.push(row(id(CODE), said.account_code_enter, shown(code.as_str())));
        }
        rows.push(row(id(CANCEL), said.account_cancel, does));
        rows
    }

    /// Looks at the runners and at the sign-in running for one, and says whether there may be
    /// more to see.
    pub(super) fn look_at_runners(&self, settings: &Settings) -> bool {
        let hidden = settings.secret_names();
        let runners = settings
            .sub_sessions
            .as_ref()
            .map(|runners| runners.effective())
            .unwrap_or_default();
        if self.lookups.look(&runners, &hidden) {
            return true;
        }
        match self.lookups.step(&hidden) {
            Step::Idle => return false,
            Step::Waiting => {}
            Step::Signed { runner, account } => {
                let kept = self.change_runner(&runner, |runner| runner.account = account);
                if kept.is_err() {
                    self.typed().failed = Some(words().settings.account_login_failed);
                }
            }
            Step::Failed => self.typed().failed = Some(words().settings.account_login_failed),
        }
        true
    }

    /// Sets a row of the sub-session part.
    pub(super) fn set_runner(&self, id: &str, value: &str) -> Result<(), String> {
        if id == ADD {
            return self.add_runner(value);
        }
        let not_here = || String::from(words().settings.not_on_phone);
        let (field, runner) = id.split_once(':').ok_or_else(not_here)?;
        match field {
            NAME => self.rename_runner(runner, value),
            MODEL => self.change_runner(runner, |runner| {
                runner.model = (!value.trim().is_empty()).then(|| value.trim().to_owned());
            }),
            ACCOUNT => {
                let kind = self.runner(runner)?.kind;
                let known = value.is_empty()
                    || provider_status::accounts(&self.home, kind)
                        .iter()
                        .any(|account| account.id == value);
                if !known {
                    return Err(not_here());
                }
                self.lookups.give_up();
                self.change_runner(runner, |runner| {
                    runner.account = (!value.is_empty()).then(|| value.to_owned());
                })
            }
            SIGN_IN | ADD_ACCOUNT => {
                let runner = self.runner(runner)?;
                if !runner.kind.has_accounts() {
                    return Err(not_here());
                }
                let hidden = Settings::load(&self.path)?.secret_names();
                self.lookups
                    .sign_in(&runner, field == ADD_ACCOUNT, &hidden)
                    .map_err(String::from)
            }
            CODE if value.trim().is_empty() => Ok(()),
            CODE => self.lookups.enter(runner, value).map_err(String::from),
            CANCEL => {
                self.lookups.give_up();
                Ok(())
            }
            REMOVE => {
                if self.lookups.signing(runner).is_some() {
                    self.lookups.give_up();
                }
                self.change_runners(|runners| runners.retain(|kept| kept.id != runner))
            }
            _ => Err(not_here()),
        }
    }

    fn add_runner(&self, value: &str) -> Result<(), String> {
        let kind = RunnerKind::ALL
            .into_iter()
            .find(|kind| kind.code() == value)
            .ok_or_else(|| value.to_owned())?;
        self.change_runners(|runners| {
            let taken: Vec<&str> = runners.iter().map(|runner| runner.label.as_str()).collect();
            let label = choices::free_label(kind.default_label(), &taken);
            runners.push(ProviderSettings {
                id: new_provider_id(),
                label,
                kind,
                command: None,
                model: None,
                account: None,
            });
        })
    }

    fn rename_runner(&self, id: &str, value: &str) -> Result<(), String> {
        self.change_runners(|runners| {
            let others = runners
                .iter()
                .filter(|runner| runner.id != id)
                .map(|runner| runner.label.as_str());
            let label = choices::runner_label(value, others)?;
            runners
                .iter_mut()
                .filter(|runner| runner.id == id)
                .for_each(|runner| runner.label.clone_from(&label));
            Ok(())
        })?
    }

    fn runner(&self, id: &str) -> Result<ProviderSettings, String> {
        Settings::load(&self.path)?
            .sub_sessions
            .into_iter()
            .flat_map(|runners| runners.providers)
            .find(|runner| runner.id == id)
            .ok_or_else(|| String::from(words().settings.not_on_phone))
    }

    fn change_runner(
        &self,
        id: &str,
        change: impl FnOnce(&mut ProviderSettings),
    ) -> Result<(), String> {
        self.change_runners(|runners| {
            runners
                .iter_mut()
                .find(|runner| runner.id == id)
                .map(change)
                .ok_or_else(|| String::from(words().settings.not_on_phone))
        })?
    }

    fn change_runners<T>(
        &self,
        change: impl FnOnce(&mut Vec<ProviderSettings>) -> T,
    ) -> Result<T, String> {
        Settings::change_part(&self.path, SUB_SESSIONS, |settings| {
            change(&mut settings.sub_sessions.get_or_insert_default().providers)
        })
    }
}

#[cfg(test)]
#[path = "sub_sessions.test.rs"]
mod tests;
