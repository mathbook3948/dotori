//! The rows of the AI providers list and the blocks that add or open one.

use gpui::AnyElement;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::Rgba;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::provider_status::Status as ProviderStatus;
use crate::settings::RunnerKind;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folded;
use crate::window::form;
use crate::window::icons::ANTIGRAVITY_ICON;
use crate::window::icons::CLAUDE_ICON;
use crate::window::icons::CLOSE_ICON;
use crate::window::icons::CODEX_ICON;
use crate::window::icons::GEMINI_ICON;
use crate::window::icons::OPENCODE_ICON;
use crate::window::icons::PI_ICON;
use crate::window::line::line;
use crate::window::skeleton::Skeleton;
use crate::window::surface::SurfaceExt;
use crate::window::table;
use crate::window::table::Mark;
use crate::window::table::Row;
use crate::window::table::add_row;
use crate::window::table::mark_tile;
use crate::window::theme::Theme;
use crate::words::facts;
use crate::words::words;

use super::super::SettingsView;
use super::super::fields::field_ringed;
use super::super::fields::text_button;
use super::super::picker;
use super::ProviderForm;
use super::provider_key;

pub(super) fn provider_placeholder(kind: RunnerKind) -> &'static str {
    match kind {
        RunnerKind::ClaudeCode => "claude",
        RunnerKind::Codex => "codex",
        RunnerKind::OpenCode => "opencode",
        RunnerKind::Pi => "pi",
        RunnerKind::Gemini => "gemini",
        RunnerKind::Antigravity => "agy",
    }
}

pub(super) fn provider_model_placeholder(kind: RunnerKind) -> &'static str {
    match kind {
        RunnerKind::ClaudeCode => "sonnet",
        RunnerKind::Codex => "gpt-6.2-sol",
        RunnerKind::OpenCode | RunnerKind::Pi => "provider/model",
        RunnerKind::Gemini => "pro",
        RunnerKind::Antigravity => "model",
    }
}

fn provider_icon(kind: RunnerKind) -> &'static str {
    match kind {
        RunnerKind::ClaudeCode => CLAUDE_ICON,
        RunnerKind::Codex => CODEX_ICON,
        RunnerKind::OpenCode => OPENCODE_ICON,
        RunnerKind::Pi => PI_ICON,
        RunnerKind::Gemini => GEMINI_ICON,
        RunnerKind::Antigravity => ANTIGRAVITY_ICON,
    }
}

fn provider_about(kind: RunnerKind) -> &'static str {
    let words = &words().settings;
    match kind {
        RunnerKind::ClaudeCode => words.runner_about_claude,
        RunnerKind::Codex => words.runner_about_codex,
        RunnerKind::OpenCode => words.runner_about_opencode,
        RunnerKind::Pi => words.runner_about_pi,
        RunnerKind::Gemini => words.runner_about_gemini,
        RunnerKind::Antigravity => words.runner_about_antigravity,
    }
}

pub(super) fn provider_state_text<'a>(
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

impl SettingsView {
    pub(super) fn provider_row(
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

    pub(super) fn provider_new_block(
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

    pub(super) fn provider_add_block(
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
            picker::Action::new(
                "provider-preset-gemini",
                words.gemini,
                |view: &mut Self, cx: &mut Context<Self>| {
                    view.begin_provider(RunnerKind::Gemini, None, cx);
                },
            )
            .with_icon(GEMINI_ICON)
            .with_detail(words.runner_about_gemini),
            picker::Action::new(
                "provider-preset-antigravity",
                words.antigravity,
                |view: &mut Self, cx: &mut Context<Self>| {
                    view.begin_provider(RunnerKind::Antigravity, None, cx);
                },
            )
            .with_icon(ANTIGRAVITY_ICON)
            .with_detail(words.runner_about_antigravity),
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
        if form.kind.asks_permissions() {
            const SKIP: &str = "provider-skip-permissions";
            fields = fields.child(form::row_beside(
                theme,
                words.provider_skip_permissions,
                super::super::fields::switch(
                    theme,
                    SKIP,
                    form.skip_permissions,
                    self.flipped(SKIP),
                )
                .in_tab_order(theme)
                .on_click(cx.listener(|view, _, _, cx| {
                    if let Some(form) = view.provider_form.get_mut() {
                        form.skip_permissions = !form.skip_permissions;
                    }
                    view.slid(SKIP, 0);
                    cx.notify();
                })),
                [form::about(words.provider_skip_permissions_about)],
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
}
