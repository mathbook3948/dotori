//! The messengers section of the settings, with a card for each messenger the owner can talk to
//! the assistant through, and the steps to link it.

use dotori_connectors::channel::link::Link;
use gpui::Context;
use gpui::Entity;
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
use crate::window::input::TextInput;
use crate::window::parts::linked;
use crate::window::parts::prose;
use crate::window::theme::Theme;
use crate::words::Linked;
use crate::words::words;

struct Messenger<'a> {
    title: &'static str,
    key: &'static str,
    switch: &'static str,
    about: String,
    on: fn(&mut SettingsView) -> &mut bool,
    steps: &'a [Linked],
    owner_label: &'static str,
    owner_hint: form::Note,
    owner: &'a Entity<TextInput>,
    tokens: Vec<(&'static str, &'a Entity<TextInput>)>,
}

impl SettingsView {
    pub(super) fn slack_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let words = &words().settings;
        let slack = Messenger {
            title: "Slack",
            key: "slack",
            switch: "slack-switch",
            about: (words.slack_about)(),
            on: |view| &mut view.slack_on,
            steps: words.slack_steps,
            owner_label: words.slack_owner,
            owner_hint: form::about(words.slack_owner_hint),
            owner: &self.slack_owner,
            tokens: vec![
                (words.app_token, &self.slack_app_token),
                (words.bot_token, &self.slack_bot_token),
            ],
        };
        self.messenger_card(theme, window, cx, self.slack_on, slack)
    }

    pub(super) fn telegram_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let words = &words().settings;
        let hint = linked(theme, "telegram-owner", words.telegram_owner_hint);
        let telegram = Messenger {
            title: "Telegram",
            key: "telegram",
            switch: "telegram-switch",
            about: (words.telegram_about)(),
            on: |view| &mut view.telegram_on,
            steps: words.telegram_steps,
            owner_label: words.telegram_owner,
            owner_hint: form::about(hint),
            owner: &self.telegram_owner,
            tokens: vec![(words.bot_token, &self.telegram_token)],
        };
        self.messenger_card(theme, window, cx, self.telegram_on, telegram)
    }

    pub(super) fn discord_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let words = &words().settings;
        let discord = Messenger {
            title: "Discord",
            key: "discord",
            switch: "discord-switch",
            about: (words.discord_about)(),
            on: |view| &mut view.discord_on,
            steps: words.discord_steps,
            owner_label: words.discord_owner,
            owner_hint: form::about(words.discord_owner_hint),
            owner: &self.discord_owner,
            tokens: vec![(words.bot_token, &self.discord_token)],
        };
        self.messenger_card(theme, window, cx, self.discord_on, discord)
    }

    fn messenger_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        on: bool,
        messenger: Messenger<'_>,
    ) -> gpui::Div {
        let Messenger {
            key,
            switch: id,
            on: kept,
            ..
        } = messenger;
        let card = channel_card(
            theme,
            messenger.title,
            messenger.about,
            self.link_line(theme, key, on),
            switch(theme, id, on, self.flipped(id))
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.slid(id, 0);
                    let on = kept(view);
                    *on = !*on;
                    view.note = None;
                    view.save_part(key, true, cx);
                })),
        );
        if !on {
            return card;
        }
        let owner = field_ringed(
            theme,
            window,
            cx,
            messenger.owner_label,
            [messenger.owner_hint],
            messenger.owner,
            self.alarmed(messenger.owner),
        );
        let mut card = card.child(guide(theme, key, messenger.steps)).child(owner);
        for (label, token) in messenger.tokens {
            card = card.child(self.secret_field(theme, window, cx, label, token));
        }
        card.children(self.missing_line(theme, key))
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
