//! The accounts of each AI service the sub-sessions run on: their cards, choosing one, removing
//! one, and signing in to a new one.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use dotori_core::clock::now_ms;
use gpui::AnyElement;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::provider_status;
use crate::provider_status::Account as ProviderAccount;
use crate::provider_status::LoginTrouble;
use crate::provider_status::Seen as LoginSeen;
use crate::provider_status::Status as ProviderStatus;
use crate::settings::RunnerKind;
use crate::window::focus::TabStopExt;
use crate::window::line::line;
use crate::window::modal::Modal;
use crate::window::parts::REFRESH_ICON;
use crate::window::parts::TRASH_ICON;
use crate::window::parts::Value;
use crate::window::parts::short_url;
use crate::window::parts::value_field;
use crate::window::skeleton::Skeleton;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::facts;
use crate::words::words;

use super::super::SettingsView;
use super::super::fields::inline_field;
use super::super::fields::text_button;
use super::ProviderForm;
use super::plan_beside;
use super::rows::provider_state_text;

pub(in crate::window::settings) struct Signing {
    pub(in crate::window::settings) previous: Option<String>,
    pub(in crate::window::settings) id: Option<String>,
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

fn account_slug(kind: RunnerKind) -> &'static str {
    match kind {
        RunnerKind::ClaudeCode => "claude",
        RunnerKind::Codex => "codex",
        RunnerKind::OpenCode => "opencode",
        RunnerKind::Pi => "pi",
    }
}

impl SettingsView {
    pub(super) fn provider_account_cards(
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

    pub(super) fn login_panel(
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

    pub(in crate::window::settings) fn set_account(
        &mut self,
        account: Option<String>,
        cx: &mut Context<Self>,
    ) {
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

    pub(super) fn login_account(&mut self, fresh: bool, cx: &mut Context<Self>) {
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
            Err(trouble) => {
                if let Some(id) = &id {
                    provider_status::abandon(&self.home, id);
                }
                if let Some(form) = self.provider_form.get_mut() {
                    let words = &words().settings;
                    form.note = Some(match trouble {
                        LoginTrouble::Missing => words.account_login_missing,
                        LoginTrouble::Failed => words.account_login_unstarted,
                    });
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
            Err(_) => form.note = Some(words().settings.account_code_failed),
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
                    form.note = Some(words().settings.account_login_failed);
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
