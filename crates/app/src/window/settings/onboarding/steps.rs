//! The steps after the greeting: the model's key, the assistant's look, the other places to
//! talk, and the sandbox.

use gpui::App;
use gpui::Div;
use gpui::Entity;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::sandbox;
use crate::settings::Provider;
use crate::window::focus::TabStopExt;
use crate::window::icons::CHECK_ICON;
use crate::window::icons::FOLDER_ICON;
use crate::window::icons::LOCK_ICON;
use crate::window::input::TextInput;
use crate::window::parts::Value;
use crate::window::parts::link;
use crate::window::parts::prose;
use crate::window::parts::value_field;
use crate::window::sandbox::State as SandboxState;
use crate::window::spaced;
use crate::window::theme::Theme;
use crate::words::Linked;
use crate::words::words;

use super::super::Note;
use super::super::SettingsView;
use super::super::fields::switch;
use super::super::messengers::guide;
use super::CARD;
use super::Ground;
use super::arriving;
use super::field;
use super::heading;
use super::label;
use super::told;

const KEYS_PAGE: &str = "https://console.anthropic.com/settings/keys";
const OPENAI_KEYS_PAGE: &str = "https://platform.openai.com/api-keys";

impl SettingsView {
    pub(super) fn key_step(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let words = &words().onboarding;
        let chosen = self.provider;
        let failed = match &self.note {
            Some(Note::Failed(error)) => Some(error.clone()),
            _ => None,
        };
        let missing = |input: &Entity<TextInput>| input.read(cx).text().trim().is_empty();
        let no_address = failed.is_some() && missing(&self.base_url);
        let no_model = failed.is_some() && missing(&self.model);
        let provider = |id: &'static str,
                        label: &'static str,
                        provider: Provider,
                        cx: &mut gpui::Context<Self>| {
            (
                label.into(),
                super::super::fields::segment(
                    theme,
                    id.to_owned(),
                    SharedString::new_static(label),
                    chosen == provider,
                )
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| view.choose(provider, cx))),
            )
        };
        let head = div()
            .flex()
            .flex_col()
            .child(heading(words.connect_title))
            .child(
                self.track(
                    theme,
                    window,
                    super::super::PROVIDER,
                    chosen.place(),
                    vec![
                        provider("anthropic", "Anthropic", Provider::Anthropic, cx),
                        provider("openai", "OpenAI", Provider::Openai, cx),
                        provider(
                            "openai-compatible",
                            words.compatible,
                            Provider::OpenaiCompatible,
                            cx,
                        ),
                    ],
                )
                .mt_4()
                .mb_3(),
            );
        let key_intro = |uses: String, page: &'static str| {
            div().mb_4().child(
                spaced::words()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(theme.muted)
                    .children(
                        uses.split(' ')
                            .map(|word| div().child(word.to_owned()))
                            .collect::<Vec<_>>(),
                    )
                    .child(link(theme, "make-key", words.make_key, page)),
            )
        };
        let intro = match chosen {
            Provider::Anthropic => key_intro((words.key_use)(), KEYS_PAGE),
            Provider::Openai => key_intro((words.openai_key_use)(), OPENAI_KEYS_PAGE),
            Provider::OpenaiCompatible => div()
                .mb_4()
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(theme.muted)
                .child(prose(words.server_hint)),
        };
        let key = |body: Div, cx: &mut gpui::Context<Self>| {
            body.child(label(theme, words.key_label))
                .child(field(
                    theme,
                    window,
                    cx,
                    "api-key",
                    &self.api_key,
                    failed.is_some() && chosen.needs_key(),
                    Ground::Pane,
                ))
                .when(failed.is_none(), |body| {
                    body.child(
                        div()
                            .mt_2()
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .text_color(theme.muted)
                            .child(prose(words.key_safe)),
                    )
                })
        };
        let model = |body: Div, cx: &mut gpui::Context<Self>| {
            body.child(label(theme, words.model_label))
                .child(self.model_picker(
                    theme,
                    window,
                    cx,
                    super::super::picker::Sits::Onboarding { alarm: no_model },
                ))
                .children(self.served_line(cx).map(|(line, warn)| {
                    div()
                        .mt_2()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(if warn { theme.warn } else { theme.muted })
                        .child(prose(line))
                }))
        };
        let body = div().flex().flex_col().child(intro);
        let body = match chosen {
            Provider::Anthropic => key(body, cx),
            Provider::Openai => model(key(body, cx).child(div().h_3p5()), cx),
            Provider::OpenaiCompatible => {
                let body = body
                    .child(label(theme, words.address_label))
                    .child(field(
                        theme,
                        window,
                        cx,
                        "base-url",
                        &self.base_url,
                        no_address,
                        Ground::Pane,
                    ))
                    .child(div().h_3p5());
                key(model(body, cx).child(div().h_3p5()), cx)
            }
        };
        let body = body.children(failed.map(|error| {
            div()
                .mt_2()
                .text_size(px(13.))
                .text_color(theme.danger)
                .child(prose(&error))
        }));
        self.under_tabs(head, body)
    }

    pub(super) fn look_step(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let words = &words().onboarding;
        let avatar = self.avatar(theme, cx);
        div()
            .flex()
            .flex_col()
            .child(heading(words.look_title))
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(theme.muted)
                    .child(prose(words.look_hint)),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_3p5()
                    .mt_4()
                    .child(avatar)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .child(label(theme, words.name_label))
                            .child(field(
                                theme,
                                window,
                                cx,
                                "name",
                                &self.name,
                                false,
                                Ground::Pane,
                            )),
                    ),
            )
            .when(self.dressing, |step| {
                step.child(div().mt_4().child(self.wardrobe(theme, cx)))
            })
            .child(div().mt_4().child(label(theme, words.theme_label)))
            .child(
                div()
                    .py_1()
                    .rounded(px(CARD))
                    .bg(theme.canvas)
                    .child(self.theme_list(theme, cx)),
            )
            .child(div().mt_2p5().child(self.look_switch(theme, window, cx)))
    }

    pub(super) fn elsewhere_step(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let settings_words = &words().settings;
        let words = &words().onboarding;
        let channel = |id: &'static str,
                       part: &'static str,
                       name: &'static str,
                       on: bool,
                       steps: &[Linked],
                       inputs: Vec<(&'static str, &Entity<TextInput>)>,
                       flip: fn(&mut SettingsView),
                       cx: &mut gpui::Context<Self>| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .px_3p5()
                .py_2p5()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(div().flex_1().child(name))
                        .child(
                            switch(theme, id, on, self.flipped(id))
                                .in_tab_order(theme)
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.slid(id, 0);
                                    flip(view);
                                    view.note = None;
                                    cx.notify();
                                })),
                        ),
                )
                .when(on, |row| {
                    let opened = div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(guide(theme, part, steps))
                        .children(inputs.into_iter().map(|(id, input)| {
                            field(
                                theme,
                                window,
                                cx,
                                id,
                                input,
                                self.alarmed(input),
                                Ground::Pane,
                            )
                        }))
                        .children(
                            self.missing_line(theme, part)
                                .map(|line| line.text_size(px(13.)).line_height(px(20.))),
                        );
                    match self.flipped(id) {
                        Some(moved) => row.child(arriving((id, moved), 0, opened)),
                        None => row.child(opened),
                    }
                })
        };
        let channels = div()
            .py_1()
            .rounded(px(CARD))
            .bg(theme.canvas)
            .child(channel(
                "slack-switch",
                "slack",
                "Slack",
                self.slack_on,
                settings_words.slack_steps,
                vec![
                    ("slack-app-token", &self.slack_app_token),
                    ("slack-bot-token", &self.slack_bot_token),
                    ("slack-owner", &self.slack_owner),
                ],
                |view| view.slack_on = !view.slack_on,
                cx,
            ))
            .child(channel(
                "telegram-switch",
                "telegram",
                "Telegram",
                self.telegram_on,
                settings_words.telegram_steps,
                vec![
                    ("telegram-token", &self.telegram_token),
                    ("telegram-owner", &self.telegram_owner),
                ],
                |view| view.telegram_on = !view.telegram_on,
                cx,
            ))
            .child(channel(
                "discord-switch",
                "discord",
                "Discord",
                self.discord_on,
                settings_words.discord_steps,
                vec![
                    ("discord-token", &self.discord_token),
                    ("discord-owner", &self.discord_owner),
                ],
                |view| view.discord_on = !view.discord_on,
                cx,
            ));
        div()
            .flex()
            .flex_col()
            .child(heading(words.elsewhere_title))
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(theme.muted)
                    .child(prose(&(words.elsewhere_hint)())),
            )
            .child(div().mt_5().child(channels))
    }

    pub(super) fn sandbox_can_wait(&self, cx: &App) -> bool {
        self.sandbox.as_ref().is_some_and(|setup| {
            matches!(
                setup.read(cx).state,
                SandboxState::Off | SandboxState::Failed(_)
            )
        })
    }

    pub(super) fn sandbox_step(&self, theme: &Theme, cx: &mut gpui::Context<Self>) -> Div {
        let words = &words().onboarding;
        let Some(setup) = self.sandbox.clone() else {
            return div();
        };
        let (state, admin) = {
            let setup = setup.read(cx);
            (setup.state, setup.admin)
        };
        let row = |icon: &'static str, what: &'static str, how: &'static str| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_3p5()
                .py_2p5()
                .child(
                    svg()
                        .path(icon)
                        .flex_none()
                        .size(px(16.))
                        .text_color(theme.muted),
                )
                .child(div().flex_1().min_w_0().child(what))
                .child(div().flex_none().text_color(theme.muted).child(how))
        };
        let reach = div()
            .flex()
            .flex_col()
            .py_1()
            .rounded(px(CARD))
            .bg(theme.canvas)
            .child(row(LOCK_ICON, words.sandbox_hidden, words.sandbox_hides))
            .child(row(FOLDER_ICON, words.sandbox_open, words.sandbox_keeps));
        let quiet = |line: &'static str| {
            div()
                .mt_3()
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(theme.muted)
                .child(prose(line))
        };
        let below = match state {
            SandboxState::Checking => Some(quiet(words.sandbox_checking)),
            SandboxState::Off => admin.then(|| quiet(words.sandbox_admin)),
            SandboxState::Installing => admin.then(|| quiet(words.sandbox_allow)),
            SandboxState::On => Some(
                told(theme, theme.ok_soft)
                    .child(
                        svg()
                            .path(CHECK_ICON)
                            .flex_none()
                            .size(px(18.))
                            .text_color(theme.ok),
                    )
                    .child(
                        div()
                            .text_color(theme.ok)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(words.sandbox_on),
                    ),
            ),
            SandboxState::Blocked(blocked) => Some(
                told(theme, theme.danger_soft).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_color(theme.danger)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(words.sandbox_blocked),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .line_height(px(20.))
                                .child(prose(&(words.sandbox_blocked_why)(blocked))),
                        ),
                ),
            ),
            SandboxState::Failed(failure) => Some(
                told(theme, theme.danger_soft).child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_2()
                        .child(
                            div()
                                .text_color(theme.danger)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(words.sandbox_failed),
                        )
                        .child(div().text_size(px(13.)).line_height(px(20.)).child(prose(
                            &format!(
                                "{} {}",
                                (words.sandbox_failure)(failure),
                                words.sandbox_by_hand
                            ),
                        )))
                        .child(value_field(
                            theme,
                            Value {
                                id: "sandbox",
                                text: &sandbox::by_hand(),
                                shown: None,
                                opens: false,
                                mono: true,
                            },
                            (&self.copied, |view: &mut Self| &mut view.copied),
                            cx,
                        )),
                ),
            ),
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(heading(words.sandbox_title))
            .child(div().mt_4().child(reach))
            .children(below)
    }
}
