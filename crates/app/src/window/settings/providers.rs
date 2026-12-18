//! The AI section of the settings: the model card, the AI services the sub-sessions run on, their
//! accounts, and signing in to them.

use std::path::PathBuf;

use dotori_core::llm::CheckError;
use gpui::AnyElement;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::FontWeight;
use gpui::Rgba;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use super::PROVIDER;
use super::SettingsView;
use super::fields::field;
use super::fields::field_ringed;
use super::fields::segment;
use super::fields::text_button;
use super::picker;
use super::picker::Sits;
use crate::home::Home;
use crate::provider_status;
use crate::provider_status::Account as ProviderAccount;
use crate::provider_status::Login;
use crate::provider_status::Seen as LoginSeen;
use crate::provider_status::Status as ProviderStatus;
use crate::settings::Provider;
use crate::settings::RunnerKind;
use crate::settings::new_provider_id;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folded;
use crate::window::form;
use crate::window::input::TextInput;
use crate::window::line::line;
use crate::window::parts::CLAUDE_ICON;
use crate::window::parts::CLOSE_ICON;
use crate::window::parts::CODEX_ICON;
use crate::window::parts::OPENCODE_ICON;
use crate::window::parts::PI_ICON;
use crate::window::skeleton::Skeleton;
use crate::window::surface::SurfaceExt;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Mark;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::add_row;
use crate::window::table::mark_tile;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::words::facts;
use crate::words::words;
pub(super) use accounts::Signing;
use models::ModelsOf;
pub(super) use models::ReadModels;
pub(super) use models::RunnerModels;

mod accounts;
mod models;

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
        let body = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(form::row_beside(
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
                [],
            ))
            .child(fields)
            .children(self.missing_line(theme, "model"));
        form::titled(
            theme,
            words.model_title,
            None::<Div>,
            None::<Div>,
            form::filled(theme, body),
        )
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

    fn provider_row(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        at: usize,
    ) -> Row {
        let said = &words().settings;
        let provider = &self.providers[at];
        let kind = provider.kind;
        let status = self.provider_status.get(at).cloned().unwrap_or_default();
        let form = self.provider_form.find(&provider_key(Some(provider)), cx);
        let editing = form.as_ref().is_some_and(Folded::opens);
        let label = match &form {
            Some(form) => form.item.label.read(cx).text().to_owned(),
            None => provider.label.clone(),
        };
        let model = self.runner_model_caption(at);
        let who = match &status {
            ProviderStatus::Ready {
                account: Some(who), ..
            }
            | ProviderStatus::Ready {
                plan: Some(who), ..
            } => who.clone(),
            _ => String::new(),
        };
        let account = match provider_state_text(theme, &status) {
            None => div()
                .debug_selector(move || format!("provider-checking-{at}"))
                .child(Skeleton::row(
                    theme,
                    ("provider-skeleton", at),
                    [(84., 12.), (128., 12.)],
                ))
                .into_any_element(),
            Some((state, version, color)) => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .when(!who.is_empty(), |cell| {
                    cell.child(div().text_size(px(13.)).child(line(who)))
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(color)
                        .child(line(facts(&state, &[version]))),
                )
                .into_any_element(),
        };
        let remove = table::remove(
            theme,
            SharedString::from(format!("remove-provider-{at}")),
            said.provider_remove,
        )
        .in_tab_order(theme)
        .on_click(cx.listener(move |view, _, _, cx| {
            view.remove_provider(at, cx);
            cx.stop_propagation();
        }));
        Row::new(
            format!("provider-{at}"),
            vec![
                table::named(
                    theme,
                    &Mark::Icon(provider_icon(kind)),
                    &label,
                    model.as_ref().map(SharedString::as_str),
                ),
                account,
            ],
        )
        .removed_by(remove)
        .opens(cx.listener(move |view, _, _, cx| {
            if editing {
                view.close_provider(cx);
            } else {
                view.begin_provider(kind, Some(at), cx);
            }
        }))
        .folds(form, |form| self.provider_expanded(theme, window, cx, form))
    }

    fn provider_new_block(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        form: &ProviderForm,
        divided: bool,
    ) -> AnyElement {
        let words = &words().settings;
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_2p5()
            .child(mark_tile(theme, &Mark::Icon(provider_icon(form.kind))))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(line(words.provider_new)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(line(provider_about(form.kind))),
                    ),
            )
            .child(
                div()
                    .id("provider-close")
                    .debug_selector(|| String::from("provider-close"))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(30.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|close| close.bg(theme.bubble))
                    .child(svg().path(CLOSE_ICON).size(px(16.)).text_color(theme.muted))
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| view.close_provider(cx))),
            );
        div()
            .flex()
            .flex_col()
            .rounded_lg()
            .when(divided, |block| block.border_t_1().border_color(theme.line))
            .child(header)
            .children(
                self.provider_form
                    .find(&provider_key(None), cx)
                    .map(|folded| folded.body(self.provider_expanded(theme, window, cx, form))),
            )
            .into_any_element()
    }

    fn provider_add_block(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        divided: bool,
    ) -> AnyElement {
        let words = &words().settings;
        let actions = vec![
            picker::Action::new(
                "provider-preset-claude",
                words.claude_code,
                |view: &mut Self, cx: &mut Context<Self>| {
                    view.begin_provider(RunnerKind::ClaudeCode, None, cx);
                },
            )
            .with_icon(CLAUDE_ICON)
            .with_detail(words.runner_about_claude),
            picker::Action::new(
                "provider-preset-codex",
                words.codex,
                |view: &mut Self, cx: &mut Context<Self>| {
                    view.begin_provider(RunnerKind::Codex, None, cx);
                },
            )
            .with_icon(CODEX_ICON)
            .with_detail(words.runner_about_codex),
            picker::Action::new(
                "provider-preset-opencode",
                words.opencode,
                |view: &mut Self, cx: &mut Context<Self>| {
                    view.begin_provider(RunnerKind::OpenCode, None, cx);
                },
            )
            .with_icon(OPENCODE_ICON)
            .with_detail(words.runner_about_opencode),
            picker::Action::new(
                "provider-preset-pi",
                words.pi,
                |view: &mut Self, cx: &mut Context<Self>| {
                    view.begin_provider(RunnerKind::Pi, None, cx);
                },
            )
            .with_icon(PI_ICON)
            .with_detail(words.runner_about_pi),
        ];
        let menu = (self.open_picker == Some("provider-add"))
            .then(|| self.actions_menu(theme, window, cx, "provider-add", actions))
            .flatten();
        div()
            .relative()
            .when(divided, |block| block.border_t_1().border_color(theme.line))
            .child(add_row(
                theme,
                "provider-add",
                words.provider_add,
                cx.listener(|view, _, _, cx| {
                    view.open_picker = Some("provider-add");
                    cx.notify();
                }),
            ))
            .child(self.drawn.note("provider-add"))
            .children(menu)
            .into_any_element()
    }

    fn provider_expanded(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        form: &ProviderForm,
    ) -> Div {
        let words = &words().settings;
        let mut fields = div().flex().flex_col().gap_4().px_2().pb_3().pt_1();
        fields = fields
            .child(field_ringed(
                theme,
                window,
                cx,
                words.provider_name,
                [],
                &form.label,
                form.bad_label,
            ))
            .child(form::row(
                theme,
                words.model,
                self.runner_model_picker(theme, window, cx),
                [],
            ));
        if form.kind.has_accounts() {
            fields = fields.child(form::row(
                theme,
                words.account,
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(
                        form.login
                            .is_some()
                            .then(|| self.login_panel(theme, window, cx, form)),
                    )
                    .child(self.provider_account_cards(theme, cx, form))
                    .child(
                        div().flex().child(
                            text_button(theme, "provider-account-add", words.account_add)
                                .in_tab_order(theme)
                                .on_click(
                                    cx.listener(|view, _, _, cx| view.login_account(true, cx)),
                                ),
                        ),
                    ),
                [],
            ));
        }
        fields
            .children(
                form.note
                    .map(|note| div().text_xs().text_color(theme.danger).child(note)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_3()
                    .child(
                        text_button(theme, "provider-cancel", words.provider_cancel)
                            .in_tab_order(theme)
                            .on_click(cx.listener(|view, _, _, cx| view.close_provider(cx))),
                    )
                    .child(
                        div()
                            .id("provider-save")
                            .debug_selector(|| String::from("provider-save"))
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .main_button(theme)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if form.at.is_some() {
                                words.provider_save
                            } else {
                                words.provider_add
                            })
                            .when(form.login.is_none(), |add| {
                                add.cursor_pointer()
                                    .hover(|add| add.opacity(0.9))
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(|view, _, _, cx| view.save_provider(cx)))
                            })
                            .when(form.login.is_some(), |add| add.opacity(0.5)),
                    ),
            )
    }

    fn begin_provider(&mut self, kind: RunnerKind, at: Option<usize>, cx: &mut Context<Self>) {
        let status = at
            .and_then(|at| self.provider_status.get(at).cloned())
            .unwrap_or_default();
        let (label, command, model, account) = match at.and_then(|at| self.providers.get(at)) {
            Some(provider) => (
                provider.label.clone(),
                provider.command.clone(),
                provider.model.clone(),
                provider.account.clone(),
            ),
            None => (
                self.free_label(kind.default_label()),
                String::new(),
                String::new(),
                None,
            ),
        };
        let mut accounts = provider_status::accounts(&self.home, kind);
        if let Some(account) = &account
            && !accounts.iter().any(|kept| &kept.id == account)
        {
            let (email, plan) = match &status {
                ProviderStatus::Ready {
                    account: email,
                    plan,
                    ..
                } => (email.clone(), plan.clone()),
                _ => (None, None),
            };
            accounts.insert(
                0,
                ProviderAccount {
                    id: account.clone(),
                    kind,
                    email,
                    plan,
                },
            );
        }
        let words = &words().settings;
        let form = ProviderForm {
            at,
            kind,
            label: Self::text_field(words.provider_name_example, Some(label), cx),
            command: Self::text_field(provider_placeholder(kind), Some(command), cx),
            model: Self::text_field(provider_model_placeholder(kind), Some(model), cx),
            account,
            accounts,
            status,
            card_status: Vec::new(),
            seen: LoginSeen::default(),
            login: None,
            code: None,
            note: None,
            bad_label: false,
            signing: None,
        };
        let key = provider_key(at.and_then(|at| self.providers.get(at)));
        self.provider_form.open_only(key, form, cx);
        self.open_picker = None;
        self.note = None;
        self.refresh_form_status(cx);
        self.refresh_card_statuses(cx);
        self.read_models(cx);
        cx.notify();
    }

    fn close_provider(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.provider_form.get_mut() else {
            return;
        };
        form.give_up_login(&self.home);
        self.provider_form.close_all(cx);
        self.provider_login_task = None;
        self.provider_form_task = None;
        self.note = None;
        cx.notify();
    }

    fn save_provider(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.provider_form.get() else {
            return;
        };
        if form.login.is_some() {
            return;
        }
        let label = form.label.read(cx).text().trim().to_owned();
        let at = form.at;
        let kind = form.kind;
        let duplicate = self.providers.iter().enumerate().any(|(n, provider)| {
            Some(n) != at && provider.label.to_lowercase() == label.to_lowercase()
        });
        if label.is_empty() || duplicate {
            if let Some(form) = self.provider_form.get_mut() {
                form.note = Some(words().settings.provider_label_problem);
                form.bad_label = true;
            }
            cx.notify();
            return;
        }
        let command = form.command.read(cx).text().trim().to_owned();
        let model = form.model.read(cx).text().trim().to_owned();
        let account = form.account.clone();
        let id = at
            .and_then(|at| self.providers.get(at))
            .map_or_else(new_provider_id, |provider| provider.id.clone());
        let provider = ProviderDraft {
            id,
            label,
            kind,
            command,
            model,
            account,
        };
        match at {
            Some(at) if at < self.providers.len() => self.providers[at] = provider,
            _ => self.providers.push(provider),
        }
        self.note = None;
        self.save_part("sub_sessions", false, cx);
        self.refresh_provider_status(cx);
        self.close_provider(cx);
        cx.notify();
    }

    fn free_label(&self, base: String) -> String {
        let taken = |label: &str| {
            self.providers
                .iter()
                .any(|provider| provider.label.eq_ignore_ascii_case(label))
        };
        if !taken(&base) {
            return base;
        }
        let mut n = 2;
        loop {
            let label = format!("{base} {n}");
            if !taken(&label) {
                return label;
            }
            n += 1;
        }
    }

    fn remove_provider(&mut self, at: usize, cx: &mut Context<Self>) {
        if self.providers.get(at).is_none() {
            return;
        }
        let edited = self.provider_form.get().and_then(|form| form.at);
        if edited == Some(at) {
            if let Some(form) = self.provider_form.get_mut() {
                form.give_up_login(&self.home);
            }
            self.provider_form.clear();
            self.provider_login_task = None;
            self.provider_form_task = None;
            self.open_picker = None;
        }
        self.providers.remove(at);
        if let (Some(form), Some(edited)) = (self.provider_form.get_mut(), edited)
            && at < edited
        {
            form.at = Some(edited - 1);
        }
        self.note = None;
        self.save_part("sub_sessions", false, cx);
        self.refresh_provider_status(cx);
        cx.notify();
    }

    pub(super) fn refresh_provider_status(&mut self, cx: &mut Context<Self>) {
        self.provider_status_seq = self.provider_status_seq.wrapping_add(1);
        let seq = self.provider_status_seq;
        self.provider_status = vec![ProviderStatus::Checking; self.providers.len()];
        if cfg!(test) {
            return;
        }
        let hidden = self.earlier.secret_names();
        let snapshot: Vec<(ModelsOf, bool)> = self
            .providers
            .iter()
            .map(|provider| {
                (
                    self.models_of(
                        provider.kind,
                        &provider.command,
                        provider.account.as_deref(),
                    ),
                    !provider.model.trim().is_empty(),
                )
            })
            .collect();
        self.provider_status_tasks = snapshot
            .into_iter()
            .enumerate()
            .map(|(at, (of, named))| {
                let hidden = hidden.clone();
                cx.spawn(async move |view, cx| {
                    let asked = of.clone();
                    let status = cx
                        .background_spawn(async move {
                            provider_status::read(
                                asked.kind,
                                asked.program.as_deref(),
                                asked.account.as_deref(),
                                &hidden,
                            )
                        })
                        .await;
                    let _ = view.update(cx, |view, cx| {
                        if view.provider_status_seq == seq {
                            view.provider_checked(at, of, named, status, cx);
                        }
                    });
                })
            })
            .collect();
    }

    pub(super) fn provider_checked(
        &mut self,
        at: usize,
        of: ModelsOf,
        named: bool,
        status: ProviderStatus,
        cx: &mut Context<Self>,
    ) {
        let runs = matches!(
            status,
            ProviderStatus::Ready { .. } | ProviderStatus::Present { .. }
        );
        if let Some(slot) = self.provider_status.get_mut(at) {
            *slot = status;
            cx.notify();
        }
        if named && runs && !self.runner_models.read.contains_key(&of) {
            self.read_models_of(of, cx);
        }
    }

    fn refresh_form_status(&mut self, cx: &mut Context<Self>) {
        let (kind, program, account_id, account) = {
            let Some(form) = self.provider_form.get() else {
                return;
            };
            let typed = form.command.read(cx).text().trim().to_owned();
            let account_id = form.account.clone();
            (
                form.kind,
                (!typed.is_empty()).then(|| PathBuf::from(typed)),
                account_id.clone(),
                account_id.as_deref().map(|id| self.home.account(id)),
            )
        };
        if cfg!(test) {
            return;
        }
        let hidden = self.earlier.secret_names();
        self.provider_form_task = Some(cx.spawn(async move |view, cx| {
            let status = cx
                .background_spawn(async move {
                    provider_status::read(kind, program.as_deref(), account.as_deref(), &hidden)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if let Some(form) = view.provider_form.get_mut()
                    && form.kind == kind
                    && form.account == account_id
                    && form.login.is_none()
                {
                    form.status = status;
                    cx.notify();
                }
            });
        }));
    }

    fn refresh_card_statuses(&mut self, cx: &mut Context<Self>) {
        self.provider_card_seq = self.provider_card_seq.wrapping_add(1);
        let seq = self.provider_card_seq;
        let (kind, program, ids) = {
            let Some(form) = self.provider_form.get() else {
                return;
            };
            let typed = form.command.read(cx).text().trim().to_owned();
            let ids: Vec<Option<String>> = std::iter::once(None)
                .chain(form.accounts.iter().map(|account| Some(account.id.clone())))
                .filter(|id| *id != form.account)
                .collect();
            (
                form.kind,
                (!typed.is_empty()).then(|| PathBuf::from(typed)),
                ids,
            )
        };
        if let Some(form) = self.provider_form.get_mut() {
            form.card_status = ids
                .iter()
                .map(|id| (id.clone(), ProviderStatus::Checking))
                .collect();
        }
        if cfg!(test) {
            return;
        }
        let home = self.home.clone();
        let hidden = self.earlier.secret_names();
        self.provider_card_tasks = ids
            .into_iter()
            .map(|id| {
                let home = home.clone();
                let hidden = hidden.clone();
                let program = program.clone();
                cx.spawn(async move |view, cx| {
                    let folder = id.as_deref().map(|id| home.account(id));
                    let status = cx
                        .background_spawn(async move {
                            provider_status::read(
                                kind,
                                program.as_deref(),
                                folder.as_deref(),
                                &hidden,
                            )
                        })
                        .await;
                    let _ = view.update(cx, |view, cx| {
                        if view.provider_card_seq == seq
                            && let Some(form) = view.provider_form.get_mut()
                            && let Some((_, slot)) = form
                                .card_status
                                .iter_mut()
                                .find(|(account, _)| *account == id)
                        {
                            *slot = status;
                            cx.notify();
                        }
                    });
                })
            })
            .collect();
    }
}

pub(super) struct ProviderDraft {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) kind: RunnerKind,
    pub(super) command: String,
    pub(super) model: String,
    pub(super) account: Option<String>,
}

pub(super) struct ProviderForm {
    pub(super) at: Option<usize>,
    kind: RunnerKind,
    pub(super) label: Entity<TextInput>,
    pub(super) command: Entity<TextInput>,
    pub(super) model: Entity<TextInput>,
    pub(super) account: Option<String>,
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

fn provider_placeholder(kind: RunnerKind) -> &'static str {
    match kind {
        RunnerKind::ClaudeCode => "claude",
        RunnerKind::Codex => "codex",
        RunnerKind::OpenCode => "opencode",
        RunnerKind::Pi => "pi",
    }
}

fn provider_model_placeholder(kind: RunnerKind) -> &'static str {
    match kind {
        RunnerKind::ClaudeCode => "sonnet",
        RunnerKind::Codex => "gpt-6.2-sol",
        RunnerKind::OpenCode | RunnerKind::Pi => "provider/model",
    }
}

fn provider_icon(kind: RunnerKind) -> &'static str {
    match kind {
        RunnerKind::ClaudeCode => CLAUDE_ICON,
        RunnerKind::Codex => CODEX_ICON,
        RunnerKind::OpenCode => OPENCODE_ICON,
        RunnerKind::Pi => PI_ICON,
    }
}

fn provider_about(kind: RunnerKind) -> &'static str {
    let words = &words().settings;
    match kind {
        RunnerKind::ClaudeCode => words.runner_about_claude,
        RunnerKind::Codex => words.runner_about_codex,
        RunnerKind::OpenCode => words.runner_about_opencode,
        RunnerKind::Pi => words.runner_about_pi,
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

fn provider_state_text<'a>(
    theme: &Theme,
    status: &'a ProviderStatus,
) -> Option<(String, &'a str, Rgba)> {
    let words = &words().settings;
    Some(match status {
        ProviderStatus::Checking => return None,
        ProviderStatus::Missing => (words.account_missing.to_owned(), "", theme.danger),
        ProviderStatus::SignedOut { version } => {
            (words.account_needs_login.to_owned(), version, theme.warn)
        }
        ProviderStatus::Present { version } => {
            (words.account_present.to_owned(), version, theme.muted)
        }
        ProviderStatus::Ready {
            version,
            account,
            plan,
        } => {
            let said = match plan {
                Some(plan) if account.is_none() => (words.account_signed_in_with)(plan),
                _ => words.account_signed_in.to_owned(),
            };
            (said, version, theme.muted)
        }
        ProviderStatus::Failed => (words.account_failed.to_owned(), "", theme.warn),
    })
}
