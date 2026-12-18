//! The messengers section of the settings, with a card for each messenger the owner can talk to
//! the assistant through, and the steps to link it.

use dotori_connectors::channel::link::Link;
use gpui::Context;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use super::SettingsView;
use super::fields::field_ringed;
use super::fields::switch;
use crate::window::focus::TabStopExt;
use crate::window::form;
use crate::window::parts::linked;
use crate::window::parts::prose;
use crate::window::theme::Theme;
use crate::words::Linked;
use crate::words::words;

impl SettingsView {
    pub(super) fn slack_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on = self.slack_on;
        let words = &words().settings;
        let card = channel_card(
            theme,
            "Slack",
            (words.slack_about)(),
            self.link_line(theme, "slack", on),
            switch(theme, "slack-switch", on, self.flipped("slack-switch"))
                .in_tab_order(theme)
                .on_click(cx.listener(|view, _, _, cx| {
                    view.slid("slack-switch", 0);
                    view.slack_on = !view.slack_on;
                    view.note = None;
                    view.save_part("slack", true, cx);
                })),
        );
        if !on {
            return card;
        }
        let app_token =
            self.secret_field(theme, window, cx, words.app_token, &self.slack_app_token);
        let bot_token =
            self.secret_field(theme, window, cx, words.bot_token, &self.slack_bot_token);
        card.child(guide(theme, "slack", words.slack_steps))
            .child(field_ringed(
                theme,
                window,
                cx,
                words.slack_owner,
                [form::about(words.slack_owner_hint)],
                &self.slack_owner,
                self.alarmed(&self.slack_owner),
            ))
            .child(app_token)
            .child(bot_token)
            .children(self.missing_line(theme, "slack"))
    }

    pub(super) fn telegram_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on = self.telegram_on;
        let words = &words().settings;
        let card = channel_card(
            theme,
            "Telegram",
            (words.telegram_about)(),
            self.link_line(theme, "telegram", on),
            switch(
                theme,
                "telegram-switch",
                on,
                self.flipped("telegram-switch"),
            )
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, _, cx| {
                view.slid("telegram-switch", 0);
                view.telegram_on = !view.telegram_on;
                view.note = None;
                view.save_part("telegram", true, cx);
            })),
        );
        if !on {
            return card;
        }
        let token = self.secret_field(theme, window, cx, words.bot_token, &self.telegram_token);
        card.child(guide(theme, "telegram", words.telegram_steps))
            .child(field_ringed(
                theme,
                window,
                cx,
                words.telegram_owner,
                [form::about(linked(
                    theme,
                    "telegram-owner",
                    words.telegram_owner_hint,
                ))],
                &self.telegram_owner,
                self.alarmed(&self.telegram_owner),
            ))
            .child(token)
            .children(self.missing_line(theme, "telegram"))
    }

    fn link_line(&self, theme: &Theme, kind: &str, on: bool) -> Option<gpui::Div> {
        let link = self.channel_states.get(kind).filter(|_| on)?;
        let said = (words().settings.channel_link)(*link)?;
        let color = match link {
            Link::Retrying => theme.warn,
            _ => theme.danger,
        };
        Some(
            div()
                .debug_selector({
                    let kind = kind.to_owned();
                    move || format!("{kind}-link")
                })
                .text_xs()
                .text_color(color)
                .child(said),
        )
    }

    pub(super) fn discord_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on = self.discord_on;
        let words = &words().settings;
        let card = channel_card(
            theme,
            "Discord",
            (words.discord_about)(),
            self.link_line(theme, "discord", on),
            switch(theme, "discord-switch", on, self.flipped("discord-switch"))
                .in_tab_order(theme)
                .on_click(cx.listener(|view, _, _, cx| {
                    view.slid("discord-switch", 0);
                    view.discord_on = !view.discord_on;
                    view.note = None;
                    view.save_part("discord", true, cx);
                })),
        );
        if !on {
            return card;
        }
        let token = self.secret_field(theme, window, cx, words.bot_token, &self.discord_token);
        card.child(guide(theme, "discord", words.discord_steps))
            .child(field_ringed(
                theme,
                window,
                cx,
                words.discord_owner,
                [form::about(words.discord_owner_hint)],
                &self.discord_owner,
                self.alarmed(&self.discord_owner),
            ))
            .child(token)
            .children(self.missing_line(theme, "discord"))
    }
}

fn channel_card(
    theme: &Theme,
    title: &'static str,
    about: impl Into<SharedString>,
    link: Option<gpui::Div>,
    switch: impl IntoElement,
) -> gpui::Div {
    div().flex().flex_col().gap_4().child(
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(prose(&about.into())),
                    )
                    .children(link),
            )
            .child(switch),
    )
}

pub(super) fn guide(theme: &Theme, key: &str, steps: &[Linked]) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded_xl()
        .bg(theme.canvas)
        .text_xs()
        .text_color(theme.muted)
        .children(steps.iter().enumerate().map(|(n, words)| {
            div()
                .flex()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(18.))
                        .mt(px(1.5))
                        .rounded_full()
                        .bg(theme.selection)
                        .text_color(theme.text)
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from((n + 1).to_string())),
                )
                .child(div().flex_1().min_w_0().child(linked(
                    theme,
                    &format!("{key}-step-{n}"),
                    words,
                )))
        }))
}
