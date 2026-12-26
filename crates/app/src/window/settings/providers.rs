//! The AI section of the settings: the model card, the AI services the sub-sessions run on, their
//! accounts, and signing in to them.

use dotori_core::llm::CheckError;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;

use super::PROVIDER;
use super::SettingsView;
use super::fields::field;
use super::fields::field_ringed;
use super::fields::segment;
use super::picker::Sits;
use crate::home::Home;
use crate::provider_status;
use crate::provider_status::Account as ProviderAccount;
use crate::provider_status::Login;
use crate::provider_status::Seen as LoginSeen;
use crate::provider_status::Status as ProviderStatus;
use crate::settings::Provider;
use crate::settings::RunnerKind;
use crate::window::focus::TabStopExt;
use crate::window::form;
use crate::window::input::TextInput;
use crate::window::table::Column;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::words::words;

pub(super) use accounts::Signing;
pub(super) use models::ReadModels;
pub(super) use models::RunnerModels;

mod accounts;
mod editing;
mod models;
mod rows;
mod status;

impl SettingsView {
    pub(super) fn model_card(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let provider =
            |id: &'static str, label: &'static str, provider: Provider, cx: &mut Context<Self>| {
                (
                    label.into(),
                    segment(
                        theme,
                        id.to_owned(),
                        SharedString::new_static(label),
                        self.provider == provider,
                    )
                    .in_tab_order(theme)
                    .on_click(cx.listener(move |view, _, _, cx| view.choose(provider, cx))),
                )
            };
        let words = &words().settings;
        let served = self.served_line(cx).map(|(line, warn)| {
            if warn {
                form::warn(line)
            } else {
                form::about(line)
            }
        });
        let model = form::row(
            theme,
            words.chat_model,
            self.model_picker(theme, window, cx, Sits::Settings),
            served,
        );
        let summary = form::row(
            theme,
            words.summary_model,
            self.summary_model_picker(theme, window, cx),
            [],
        );
        let address = field(
            theme,
            window,
            cx,
            words.base_url,
            self.provider
                .needs_address()
                .then(|| form::about(crate::words::words().onboarding.server_hint)),
            &self.base_url,
        );
        let key = self.secret_field(theme, window, cx, words.api_key, &self.api_key);
        let capacity = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(field_ringed(
                theme,
                window,
                cx,
                words.context_window,
                [],
                &self.context_window,
                self.alarmed(&self.context_window),
            ))
            .child(field_ringed(
                theme,
                window,
                cx,
                words.summary_context_window,
                [],
                &self.summary_context_window,
                self.alarmed(&self.summary_context_window),
            ))
            .child(field_ringed(
                theme,
                window,
                cx,
                words.max_tokens,
                [],
                &self.max_tokens,
                self.alarmed(&self.max_tokens),
            ));
        let fields = div().flex().flex_col().gap_4();
        let fields = if !self.provider.has_effort() {
            fields
                .child(address)
                .child(model)
                .child(summary)
                .child(key)
                .child(capacity)
        } else {
            let effort = form::row(
                theme,
                words.effort,
                self.effort_picker(theme, window, cx, Sits::Settings),
                [form::about(words.effort_hint)],
            );
            fields
                .child(address)
                .child(model)
                .child(summary)
                .child(key)
                .child(effort)
                .child(capacity)
        };
        let chat = (!self.chat_kinds().is_empty()).then(|| {
            form::row(
                theme,
                words.chat_by,
                self.chat_picker(theme, window, cx),
                [],
            )
        });
        let body = div().flex().flex_col().gap_4().children(chat);
        let body = if self.chat_kind().is_some() {
            body
        } else {
            body.child(form::row_track(
                theme,
                words.provider,
                self.track(
                    theme,
                    window,
                    PROVIDER,
                    self.provider.place(),
                    vec![
                        provider("anthropic", "Anthropic", Provider::Anthropic, cx),
                        provider("openai", "OpenAI", Provider::Openai, cx),
                        provider(
                            "openai-compatible",
                            words.openai_compatible,
                            Provider::OpenaiCompatible,
                            cx,
                        ),
                    ],
                ),
            ))
            .child(fields)
            .children(self.missing_line(theme, "model"))
        };
        form::titled(
            theme,
            words.model_title,
            None::<Div>,
            None::<Div>,
            form::filled(theme, body),
        )
    }

    /// The kind of coding agent chosen to carry the conversation, if it can.
    pub(super) fn chat_kind(&self) -> Option<RunnerKind> {
        self.chat.filter(|kind| kind.agent().chats())
    }

    /// The kinds of coding agent the owner may choose to carry the conversation: those this PC
    /// registered and the one chosen, which every PC shares.
    pub(super) fn chat_kinds(&self) -> Vec<RunnerKind> {
        RunnerKind::ALL
            .into_iter()
            .filter(|kind| kind.agent().chats())
            .filter(|kind| {
                self.chat_kind() == Some(*kind)
                    || self.providers.iter().any(|provider| provider.kind == *kind)
            })
            .collect()
    }

    pub(super) fn sub_sessions_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let words = &words().settings;
        let rows: Vec<Row> = (0..self.providers.len())
            .map(|at| self.provider_row(theme, window, cx, at))
            .collect();
        let listed = !rows.is_empty();
        let mine = if listed {
            table(
                theme,
                &[
                    Column {
                        name: words.provider_column,
                        width: Width::Share(0.45),
                    },
                    Column {
                        name: words.provider_account_column,
                        width: Width::Rest,
                    },
                ],
                rows,
            )
        } else {
            form::card(theme).flex().flex_col().overflow_hidden()
        };
        let mine = mine
            .children(
                self.provider_form
                    .get()
                    .filter(|form| form.at.is_none())
                    .map(|form| self.provider_new_block(theme, window, cx, form, listed)),
            )
            .child(self.provider_add_block(theme, window, cx, listed));
        form::titled(
            theme,
            words.sub_sessions_title,
            Some(words.sub_sessions_about),
            None::<Div>,
            mine,
        )
    }
}

pub(super) struct ProviderDraft {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) kind: RunnerKind,
    pub(super) command: String,
    pub(super) model: String,
    pub(super) account: Option<String>,
    pub(super) skip_permissions: bool,
}

pub(super) struct ProviderForm {
    pub(super) at: Option<usize>,
    kind: RunnerKind,
    pub(super) label: Entity<TextInput>,
    pub(super) command: Entity<TextInput>,
    pub(super) model: Entity<TextInput>,
    pub(super) account: Option<String>,
    pub(super) skip_permissions: bool,
    pub(super) accounts: Vec<ProviderAccount>,
    pub(super) status: ProviderStatus,
    pub(super) card_status: Vec<(Option<String>, ProviderStatus)>,
    seen: LoginSeen,
    login: Option<Login>,
    code: Option<Entity<TextInput>>,
    /// What went wrong, in words from [`words`] only, so no program's own message reaches the
    /// owner.
    pub(super) note: Option<&'static str>,
    pub(super) bad_label: bool,
    pub(super) signing: Option<Signing>,
}

impl ProviderForm {
    fn card_state(&self, account: Option<&str>) -> Option<&ProviderStatus> {
        self.card_status
            .iter()
            .find(|(kept, _)| kept.as_deref() == account)
            .map(|(_, status)| status)
    }

    pub(super) fn choose(&mut self, account: Option<String>) {
        let left = std::mem::replace(&mut self.account, account);
        let status = std::mem::replace(&mut self.status, ProviderStatus::Checking);
        self.card_status
            .retain(|(kept, _)| *kept != self.account && *kept != left);
        if left != self.account {
            self.card_status.push((left, status));
        }
    }

    fn forget(&mut self, id: &str) {
        self.accounts.retain(|account| account.id != id);
        self.card_status
            .retain(|(account, _)| account.as_deref() != Some(id));
    }

    fn give_up_login(&mut self, home: &Home) {
        let Some(signing) = self.signing.take() else {
            return;
        };
        self.login = None;
        self.code = None;
        self.seen = LoginSeen::default();
        self.choose(signing.previous);
        if let Some(id) = signing.id
            && provider_status::abandon(home, &id)
        {
            self.forget(&id);
        }
    }
}

pub(super) fn check_failed(error: &CheckError, provider: Provider) -> String {
    let words = &words().onboarding;
    match (error, provider) {
        (CheckError::KeyRefused, _) => words.key_refused.to_owned(),
        (CheckError::NoAnswer, Provider::Anthropic) => words.no_anthropic.to_owned(),
        (CheckError::NoAnswer, Provider::Openai) => words.no_openai.to_owned(),
        (CheckError::NoAnswer, Provider::OpenaiCompatible) => words.no_server.to_owned(),
    }
}

pub(super) fn provider_key(provider: Option<&ProviderDraft>) -> String {
    match provider {
        Some(provider) => format!("runner:{}", provider.id),
        None => String::from("runner:new"),
    }
}

pub(super) fn plan_beside<'a>(
    kept: Option<&'a str>,
    status: &'a ProviderStatus,
) -> Option<&'a str> {
    match status {
        ProviderStatus::Ready {
            plan: Some(_),
            account: None,
            ..
        } => None,
        ProviderStatus::Ready {
            plan: Some(read), ..
        } => Some(read),
        _ => kept,
    }
}
