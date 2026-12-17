//! The AI section of the settings: the model card, the AI services the sub-sessions run on, their
//! accounts, and signing in to them.

use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use dotori_core::clock::now_ms;
use dotori_core::llm::CheckError;
use gpui::AnyElement;
use gpui::App;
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
use super::field;
use super::field_ringed;
use super::inline_field;
use super::picker;
use super::picker::Sits;
use super::picker::runner_model_shown;
use super::segment;
use super::text_button;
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
use crate::window::modal::Modal;
use crate::window::parts::CLAUDE_ICON;
use crate::window::parts::CLOSE_ICON;
use crate::window::parts::CODEX_ICON;
use crate::window::parts::OPENCODE_ICON;
use crate::window::parts::PI_ICON;
use crate::window::parts::PLUS_ICON;
use crate::window::parts::REFRESH_ICON;
use crate::window::parts::TRASH_ICON;
use crate::window::parts::Value;
use crate::window::parts::short_url;
use crate::window::parts::value_field;
use crate::window::skeleton::Awaited;
use crate::window::skeleton::Skeleton;
use crate::window::surface::SurfaceExt;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Mark;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::words::facts;
use crate::words::words;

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
            form::card(theme).p_1().flex().flex_col()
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
            .px_2()
            .py_2p5()
            .child(provider_tile(theme, form.kind, 30.))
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
            .child(
                div()
                    .id("provider-add")
                    .debug_selector(|| String::from("provider-add"))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .py_2p5()
                    .rounded_lg()
                    .cursor_pointer()
                    .text_xs()
                    .text_color(theme.muted)
                    .hover(|row| row.bg(theme.bubble))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(30.))
                            .rounded_lg()
                            .bg(theme.bubble)
                            .child(
                                svg()
                                    .path(PLUS_ICON)
                                    .flex_none()
                                    .size(px(14.))
                                    .text_color(theme.muted),
                            ),
                    )
                    .child(words.provider_add)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.open_picker = Some("provider-add");
                        cx.notify();
                    })),
            )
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
                    .clone()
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

    fn provider_account_cards(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
        form: &ProviderForm,
    ) -> Div {
        let mut cards: Vec<AnyElement> = Vec::new();
        let default_active = form.account.is_none();
        cards.push(self.account_card(theme, cx, form, None, default_active));
        for account in &form.accounts {
            let active = form.account.as_deref() == Some(account.id.as_str());
            cards.push(self.account_card(theme, cx, form, Some(account), active));
        }
        div().flex().flex_col().gap_2().children(cards)
    }

    fn account_card(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
        form: &ProviderForm,
        account: Option<&ProviderAccount>,
        active: bool,
    ) -> AnyElement {
        let words = &words().settings;
        let id = account.map(|account| account.id.clone());
        let status = if active {
            Some(&form.status)
        } else {
            form.card_state(id.as_deref())
        };
        let title = match account {
            Some(account) => account
                .named()
                .unwrap_or_else(|| words.account_unnamed.to_owned()),
            None => match status {
                Some(ProviderStatus::Ready {
                    account: Some(email),
                    ..
                }) => email.clone(),
                _ => words.account_default.to_owned(),
            },
        };
        let selector = match &id {
            Some(id) => format!("provider-account-{id}"),
            None => String::from("provider-account-default"),
        };
        let plan = account.and_then(|account| account.plan.clone());
        let detail = match status {
            Some(status) => account_state_line(theme, &selector, plan.as_deref(), status, active),
            None => {
                let said = match (active, &id, &plan) {
                    (true, _, _) => words.account_active,
                    (false, None, None) => words.account_default_detail,
                    (false, _, _) => "",
                };
                div()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(line(facts(said, &[plan.as_deref().unwrap_or_default()])))
            }
        };
        let icon = |name: String, icon: &'static str| {
            let debug = name.clone();
            div()
                .id(SharedString::from(name))
                .debug_selector(move || debug.clone())
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(26.))
                .rounded_md()
                .cursor_pointer()
                .hover(|button| button.bg(theme.bubble))
                .child(svg().path(icon).size(px(14.)).text_color(theme.muted))
        };
        let actions =
            match &id {
                Some(id) => {
                    let again = id.clone();
                    let remove = id.clone();
                    let named = title.clone();
                    let again_id = format!("provider-account-again-{id}");
                    let remove_id = format!("provider-account-remove-{id}");
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_1()
                        .child(icon(again_id, REFRESH_ICON).in_tab_order(theme).on_click(
                            cx.listener(move |view, _, _, cx| {
                                view.login_account_for(Some(again.clone()), cx);
                                cx.stop_propagation();
                            }),
                        ))
                        .child(icon(remove_id, TRASH_ICON).in_tab_order(theme).on_click(
                            cx.listener(move |view, _, _, cx| {
                                view.ask_remove_account(remove.clone(), named.clone(), cx);
                                cx.stop_propagation();
                            }),
                        ))
                }
                None => div().flex().flex_none().items_center().child(
                    icon(String::from("provider-account-again-default"), REFRESH_ICON)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.login_account_for(None, cx);
                            cx.stop_propagation();
                        })),
                ),
            };
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(px(12.))
            .border_1()
            .border_color(if active { theme.primary } else { theme.line })
            .cursor_pointer()
            .hover(|card| card.bg(theme.bubble))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(line(title)),
                    )
                    .child(detail),
            )
            .child(actions)
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.set_account(id.clone(), cx);
            }))
            .into_any_element()
    }

    fn login_panel(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        form: &ProviderForm,
    ) -> Div {
        let words = &words().settings;
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .rounded(px(12.))
            .border_1()
            .border_color(theme.line)
            .p_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(if form.seen.url.is_some() {
                                words.account_waiting
                            } else {
                                words.account_starting
                            }),
                    )
                    .child(
                        text_button(theme, "provider-login-cancel", words.account_cancel)
                            .in_tab_order(theme)
                            .on_click(cx.listener(|view, _, _, cx| view.cancel_login(cx))),
                    ),
            );
        if let Some(url) = &form.seen.url {
            panel = panel.child(value_field(
                theme,
                Value {
                    id: "provider-url",
                    text: url,
                    shown: Some(&short_url(url)),
                    opens: true,
                    mono: false,
                },
                (&self.copied, |view: &mut Self| &mut view.copied),
                cx,
            ));
        }
        if form.kind == RunnerKind::Codex
            && let Some(code) = &form.seen.code
        {
            panel = panel.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(words.account_code_enter),
                    )
                    .child(div().flex_1().min_w_0().child(value_field(
                        theme,
                        Value {
                            id: "provider-code",
                            text: code,
                            shown: None,
                            opens: false,
                            mono: true,
                        },
                        (&self.copied, |view: &mut Self| &mut view.copied),
                        cx,
                    ))),
            );
        }
        if form.kind == RunnerKind::ClaudeCode
            && let Some(code) = &form.code
        {
            panel = panel
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted)
                        .child(words.account_code_help),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(inline_field(theme, window, cx, code, false, None).flex_1())
                        .child(
                            div()
                                .id("provider-code-enter")
                                .debug_selector(|| String::from("provider-code-enter"))
                                .flex_none()
                                .px_3()
                                .py_1p5()
                                .rounded_md()
                                .main_button(theme)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .cursor_pointer()
                                .hover(|button| button.opacity(0.9))
                                .child(words.account_continue)
                                .in_tab_order(theme)
                                .on_click(cx.listener(|view, _, _, cx| view.enter_code(cx))),
                        ),
                );
        }
        panel
    }

    fn login_account_for(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.set_account(id, cx);
        self.login_account(false, cx);
    }

    fn ask_remove_account(&mut self, id: String, named: String, cx: &mut Context<Self>) {
        let said = &words().settings;
        let ask = Modal::new(
            SharedString::new_static(said.account_remove_ask),
            (
                SharedString::new_static(said.account_remove),
                Rc::new(cx.listener(move |view, _, _, cx| view.remove_account(id.clone(), cx))),
            ),
            cx,
        )
        .line(SharedString::from(named))
        .decline((
            SharedString::new_static(said.account_cancel),
            Rc::new(cx.listener(|view, _, _, cx| view.cancel_remove_account(cx))),
        ));
        self.ask = Some(ask);
        cx.notify();
    }

    fn cancel_remove_account(&mut self, cx: &mut Context<Self>) {
        self.ask = None;
        cx.notify();
    }

    fn remove_account(&mut self, id: String, cx: &mut Context<Self>) {
        self.ask = None;
        provider_status::forget(&self.home, &id);
        let mut used = false;
        for provider in &mut self.providers {
            if provider.account.as_deref() == Some(id.as_str()) {
                provider.account = None;
                used = true;
            }
        }
        if used {
            self.save_part("sub_sessions", false, cx);
            self.refresh_provider_status(cx);
        }
        let selected = {
            let Some(form) = self.provider_form.get_mut() else {
                return;
            };
            let selected = form.account.as_deref() == Some(id.as_str());
            if selected {
                form.choose(None);
            }
            form.forget(&id);
            if selected {
                form.login = None;
                form.code = None;
                form.seen = LoginSeen::default();
            }
            selected
        };
        if selected {
            self.refresh_form_status(cx);
            self.read_models(cx);
        }
        cx.notify();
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
                form.note = Some(SharedString::new_static(
                    words().settings.provider_label_problem,
                ));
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

    pub(super) fn models_of(
        &self,
        kind: RunnerKind,
        command: &str,
        account: Option<&str>,
    ) -> ModelsOf {
        let typed = command.trim();
        ModelsOf {
            kind,
            program: (!typed.is_empty()).then(|| PathBuf::from(typed)),
            account: account.map(|id| self.home.account(id)),
        }
    }

    fn form_models_of(&self, cx: &App) -> Option<ModelsOf> {
        let form = self.provider_form.get()?;
        Some(self.models_of(
            form.kind,
            form.command.read(cx).text(),
            form.account.as_deref(),
        ))
    }

    pub(super) fn form_models(&self, cx: &App) -> Awaited<&[provider_status::Model]> {
        self.form_models_of(cx)
            .map_or(Awaited::Known(&[]), |of| self.runner_models.of(&of))
    }

    pub(super) fn runner_model_caption(&self, at: usize) -> Awaited<SharedString> {
        let Some(provider) = self.providers.get(at) else {
            return Awaited::Known(SharedString::default());
        };
        let of = self.models_of(
            provider.kind,
            &provider.command,
            provider.account.as_deref(),
        );
        let checking = matches!(self.provider_status.get(at), Some(ProviderStatus::Checking));
        let models = match self.runner_models.of(&of) {
            Awaited::Known([]) if checking => Awaited::Reading,
            models => models,
        };
        runner_model_shown(models, &provider.model)
    }

    fn read_models(&mut self, cx: &mut Context<Self>) {
        if let Some(of) = self.form_models_of(cx) {
            self.read_models_of(of, cx);
        }
    }

    fn read_models_of(&mut self, of: ModelsOf, cx: &mut Context<Self>) {
        if !self.runner_models.begin(&of) {
            return;
        }
        let hidden = self.earlier.secret_names();
        let read = self.read_runner_models;
        cx.spawn(async move |view, cx| {
            let asked = of.clone();
            let models = cx
                .background_spawn(async move {
                    read(
                        asked.kind,
                        asked.program.as_deref(),
                        asked.account.as_deref(),
                        &hidden,
                    )
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.runner_models.end(of, models);
                cx.notify();
            });
        })
        .detach();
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

    pub(super) fn set_account(&mut self, account: Option<String>, cx: &mut Context<Self>) {
        let changed = {
            let Some(form) = self.provider_form.get_mut() else {
                return;
            };
            if form.account == account {
                return;
            }
            form.give_up_login(&self.home);
            form.choose(account);
            form.login = None;
            form.code = None;
            form.seen = LoginSeen::default();
            form.note = None;
            true
        };
        if changed {
            self.refresh_form_status(cx);
            self.read_models(cx);
            cx.notify();
        }
    }

    fn login_account(&mut self, fresh: bool, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        let (kind, program, id) = {
            let Some(form) = self.provider_form.get() else {
                return;
            };
            if !form.kind.has_accounts() {
                return;
            }
            let kind = form.kind;
            let typed = form.command.read(cx).text().trim().to_owned();
            let program = (!typed.is_empty()).then(|| PathBuf::from(typed));
            let id = if fresh {
                Some(format!("{}-{}", account_slug(kind), now_ms()))
            } else {
                form.account.clone()
            };
            (kind, program, id)
        };
        let folder = id.as_deref().map(|id| self.home.account(id));
        let hidden = self.earlier.secret_names();
        match provider_status::start(kind, program.as_deref(), folder.as_deref(), &hidden) {
            Ok(login) => {
                let words = &words().settings;
                let code = (kind == RunnerKind::ClaudeCode)
                    .then(|| Self::text_field(words.account_code_hint, None, cx));
                if let Some(form) = self.provider_form.get_mut() {
                    form.signing = Some(Signing {
                        previous: form.account.clone(),
                        id: id.clone(),
                    });
                    form.choose(id.clone());
                    form.seen = LoginSeen::default();
                    form.login = Some(login);
                    form.code = code;
                    form.note = None;
                    if let Some(id) = &id
                        && !form.accounts.iter().any(|kept| &kept.id == id)
                    {
                        form.accounts.insert(
                            0,
                            ProviderAccount {
                                id: id.clone(),
                                kind,
                                email: None,
                                plan: None,
                            },
                        );
                    }
                }
                self.poll_login(kind, program, id, cx);
            }
            Err(error) => {
                if let Some(id) = &id {
                    provider_status::abandon(&self.home, id);
                }
                if let Some(form) = self.provider_form.get_mut() {
                    form.note = Some(SharedString::from(error));
                }
            }
        }
        cx.notify();
    }

    fn cancel_login(&mut self, cx: &mut Context<Self>) {
        let cancelled = {
            let Some(form) = self.provider_form.get_mut() else {
                return;
            };
            if form.login.is_none() {
                false
            } else {
                form.give_up_login(&self.home);
                form.status = ProviderStatus::Checking;
                true
            }
        };
        if cancelled {
            self.provider_login_task = None;
            self.refresh_form_status(cx);
            cx.notify();
        }
    }

    fn enter_code(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.provider_form.get_mut() else {
            return;
        };
        let Some(input) = form.code.clone() else {
            return;
        };
        let code = input.read(cx).text().trim().to_owned();
        if code.is_empty() {
            return;
        }
        let Some(login) = form.login.as_mut() else {
            return;
        };
        match login.enter(&code) {
            Ok(()) => {
                input.update(cx, |input, cx| input.set_text("", cx));
                form.note = None;
            }
            Err(error) => form.note = Some(SharedString::from(error)),
        }
        cx.notify();
    }

    fn poll_login(
        &mut self,
        kind: RunnerKind,
        program: Option<PathBuf>,
        id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if cfg!(test) {
            return;
        }
        let folder = id.as_deref().map(|id| self.home.account(id));
        let hidden = self.earlier.secret_names();
        self.provider_login_task = Some(cx.spawn(async move |view, cx| {
            let mut exited = false;
            for _ in 0..1800 {
                let alive = view
                    .update(cx, |view, cx| {
                        let Some(form) = view.provider_form.get_mut() else {
                            return false;
                        };
                        if form.account != id {
                            return false;
                        }
                        let Some(login) = form.login.as_mut() else {
                            return false;
                        };
                        form.seen = login.seen();
                        exited = login.finished().is_some();
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !alive || exited {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
            }
            let read = program.clone();
            let at = folder.clone();
            let status = cx
                .background_spawn(async move {
                    provider_status::read(kind, read.as_deref(), at.as_deref(), &hidden)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                let Some(form) = view.provider_form.get_mut() else {
                    return;
                };
                if form.account != id || form.login.is_none() {
                    return;
                }
                if matches!(status, ProviderStatus::Ready { .. }) {
                    form.status = status.clone();
                    if let Some(id) = &id {
                        provider_status::remember(&view.home, kind, id, &status);
                    }
                    form.accounts = provider_status::accounts(&view.home, kind);
                    form.note = None;
                    form.signing = None;
                    form.login = None;
                    form.code = None;
                    form.seen = LoginSeen::default();
                } else {
                    form.give_up_login(&view.home);
                    form.status = ProviderStatus::Checking;
                    form.note = Some(SharedString::new_static(
                        words().settings.account_login_failed,
                    ));
                }
                cx.notify();
                if matches!(status, ProviderStatus::Ready { .. }) {
                    view.refresh_provider_status(cx);
                    view.read_models(cx);
                } else {
                    view.refresh_form_status(cx);
                }
            });
        }));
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
    pub(super) note: Option<SharedString>,
    pub(super) bad_label: bool,
    pub(super) signing: Option<Signing>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct ModelsOf {
    pub(super) kind: RunnerKind,
    pub(super) program: Option<PathBuf>,
    pub(super) account: Option<PathBuf>,
}

pub(super) type ReadModels =
    fn(RunnerKind, Option<&Path>, Option<&Path>, &[String]) -> Vec<provider_status::Model>;

#[derive(Default)]
pub(super) struct RunnerModels {
    read: HashMap<ModelsOf, Vec<provider_status::Model>>,
    pub(super) reading: HashSet<ModelsOf>,
}

impl RunnerModels {
    fn of(&self, of: &ModelsOf) -> Awaited<&[provider_status::Model]> {
        match self.read.get(of) {
            Some(models) => Awaited::Known(models.as_slice()),
            None if self.reading.contains(of) => Awaited::Reading,
            None => Awaited::Known(&[]),
        }
    }

    pub(super) fn begin(&mut self, of: &ModelsOf) -> bool {
        self.reading.insert(of.clone())
    }

    pub(super) fn end(&mut self, of: ModelsOf, models: Vec<provider_status::Model>) {
        self.reading.remove(&of);
        if models.is_empty() {
            self.read.remove(&of);
        } else {
            self.read.insert(of, models);
        }
    }
}

pub(super) struct Signing {
    pub(super) previous: Option<String>,
    pub(super) id: Option<String>,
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

fn provider_tile(theme: &Theme, kind: RunnerKind, side: f32) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side))
        .rounded_lg()
        .bg(theme.bubble)
        .child(
            svg()
                .path(provider_icon(kind))
                .size(px(side / 2.))
                .text_color(theme.text),
        )
}

fn account_state_line(
    theme: &Theme,
    selector: &str,
    plan: Option<&str>,
    status: &ProviderStatus,
    active: bool,
) -> Div {
    let Some((said, version, color)) = provider_state_text(theme, status) else {
        return div().flex_none().child(Skeleton::row(
            theme,
            SharedString::from(format!("provider-account-skeleton-{selector}")),
            [(36., 12.), (104., 12.)],
        ));
    };
    let plan = plan_beside(plan, status).unwrap_or_default();
    let said = if active && matches!(status, ProviderStatus::Ready { .. }) {
        words().settings.account_active
    } else {
        &said
    };
    div()
        .text_xs()
        .text_color(color)
        .child(line(facts(said, &[plan, version])))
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

fn account_slug(kind: RunnerKind) -> &'static str {
    match kind {
        RunnerKind::ClaudeCode => "claude",
        RunnerKind::Codex => "codex",
        RunnerKind::OpenCode => "opencode",
        RunnerKind::Pi => "pi",
    }
}
