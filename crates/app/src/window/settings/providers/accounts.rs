//! The accounts of each AI service the sub-sessions run on: their cards, choosing one, removing
//! one, and signing in to a new one.

use dotori_http::WebAddress;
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

use crate::asked::short_url;
use crate::provider_status::Account as ProviderAccount;
use crate::provider_status::Seen as LoginSeen;
use crate::provider_status::Status as ProviderStatus;
use crate::settings::RunnerKind;
use crate::window::focus::TabStopExt;
use crate::window::icons::REFRESH_ICON;
use crate::window::icons::TRASH_ICON;
use crate::window::line::line;
use crate::window::parts::Value;
use crate::window::parts::tip;
use crate::window::parts::value_field;
use crate::window::removal;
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
        RunnerKind::Gemini => "gemini",
        RunnerKind::Antigravity => "antigravity",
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
                    let said = &crate::words::words().removals.account;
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
                        .child(
                            removal::asks(
                                icon(remove_id, TRASH_ICON)
                                    .tooltip(tip(vec![SharedString::from(said.button)])),
                                theme,
                                said,
                                title.clone(),
                                cx,
                                move |view: &mut Self, cx| view.remove_account(&remove, cx),
                            )
                            .into_button(),
                        )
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
            let page = WebAddress::parse(url).ok();
            panel = panel.child(value_field(
                theme,
                Value {
                    id: "provider-url",
                    text: url,
                    shown: Some(&short_url(url)),
                    opens: page.as_ref(),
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
                            opens: None,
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
                        .child(inline_field(theme, window, cx, code, false).flex_1())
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
}

mod removing;
mod signing;
