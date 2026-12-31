//! The window that greets the owner on the first run: a greeting, then the model's key, the
//! assistant's name and theme, and the other places to talk, one screen each. It is the settings
//! view walked a step at a time, so it saves the same way the settings window does. From the
//! greeting the owner can instead join a PC that already runs dotori, which sends the model and
//! its key over.

use std::time::Duration;

use dotori_connectors::llm::anthropic::DEFAULT_MAX_TOKENS;
use dotori_connectors::llm::openai::DEFAULT_BASE_URL as OPENAI_ADDRESS;
use gpui::AnimationElement;
use gpui::AnimationExt;
use gpui::App;
use gpui::Div;
use gpui::Entity;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::MouseButton;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use super::Note;
use super::SettingsView;
use super::Step;
use super::vault::VaultEdit;
use super::vault::typed_hosts;
use crate::settings::EMBEDDING_KEY;
use crate::settings::Provider;
use crate::settings::messenger::Messenger;
use crate::window::chrome::Frame;
use crate::window::focus::TabStopExt;
use crate::window::icons::PENCIL_ICON;
use crate::window::input::TextInput;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::motion::RISE;
use crate::window::motion::SLIDE;
use crate::window::motion::STEP;
use crate::window::pages::PANE_GAP;
use crate::window::parts::prose;
use crate::window::parts::thinking;
use crate::window::parts::typeface;
use crate::window::surface::Outline;
use crate::window::surface::SurfaceExt;
use crate::window::surface::framed;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::window::tokens::SETTINGS;
use crate::window::tokens::SIDEBAR;
use crate::window::tokens::WALK;
use crate::words::words;
#[cfg(test)]
pub(super) use joining::Failure;
pub(super) use joining::JoinScreen;
pub(super) use joining::Joining;

mod greeting;
mod joining;
mod steps;

pub(super) const FIELD: f32 = 12.;
const CARD: f32 = 14.;
const BADGE_OUT: f32 = 5.;

impl SettingsView {
    pub(super) fn walk_view(
        &mut self,
        step: Step,
        theme: &Theme,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        if step == Step::Key {
            self.ask_served_once(cx);
        }
        let frame = Frame::of(window);
        let body = match step {
            Step::Welcome if self.join.is_some() => self.join_step(theme, window, cx),
            Step::Welcome => div(),
            Step::Key => self.key_step(theme, window, cx),
            Step::Look => self.look_step(theme, window, cx),
            Step::Elsewhere => self.elsewhere_step(theme, window, cx),
            Step::Sandbox => self.sandbox_step(theme, cx),
        };
        let from = if self.forward { SLIDE } else { -SLIDE };
        let moving = div().child(body).with_animation(
            ("step", self.moves),
            STEP.animation(),
            move |step, shown| step.opacity(shown).relative().left(px(from * (1. - shown))),
        );
        let shell = div()
            .flex()
            .flex_col()
            .size_full()
            .font(typeface())
            .bg(theme.canvas)
            .text_color(theme.text)
            .text_sm()
            .line_height(px(21.))
            .child(frame.strip(theme, div(), div()));
        if step == Step::Welcome && self.join.is_none() {
            return shell.child(self.greeting(theme, cx));
        }
        if step == Step::Welcome {
            return shell.child(self.walk_column(step, theme, moving, cx));
        }
        shell.child(self.walk_beside(step, theme, moving, cx))
    }

    fn walk_column(
        &mut self,
        step: Step,
        theme: &Theme,
        body: impl IntoElement,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(WALK + 80.))
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        self.wheels
                            .scroller(("onboarding", step.position()))
                            .min_h_0()
                            .child(div().px(px(40.)).pt(px(28.)).child(body)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px(px(16.))
                            .child(self.walk_footer(step, theme, cx)),
                    ),
            )
    }

    fn walk_beside(
        &mut self,
        step: Step,
        theme: &Theme,
        body: impl IntoElement,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let now = step.position();
        let steps = self
            .walked_steps(cx)
            .into_iter()
            .filter_map(|other| other.label().map(|label| (other.position(), label)))
            .map(|(at, label)| {
                let current = at == now;
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(38.))
                    .px_3()
                    .rounded_md()
                    .when(current, |item| {
                        item.bg(theme.bubble).font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!current, |item| item.text_color(theme.muted))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(20.))
                            .rounded_full()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(at < now, |mark| {
                                mark.bg(theme.primary).text_color(theme.canvas).child("✓")
                            })
                            .when(at == now, |mark| {
                                mark.main_button(theme).child(at.to_string())
                            })
                            .when(at > now, |mark| mark.bg(theme.bubble).child(at.to_string())),
                    )
                    .child(label)
            });
        let column = self.walk_column(step, theme, body, cx);
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .max_w(px(SETTINGS))
            .mx_auto()
            .pr(px(PANE_GAP))
            .pb(px(PANE_GAP))
            .flex()
            .child(
                div()
                    .flex_none()
                    .w(px(SIDEBAR))
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .px_3()
                    .pt_2()
                    .children(steps),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .rounded(px(16.))
                    .bg(theme.surface)
                    .child(column),
            )
    }

    pub(super) fn name_the_fields(&mut self, cx: &mut gpui::Context<Self>) {
        let words = &words().onboarding;
        let key = self.provider.key_example().unwrap_or(words.key_optional);
        let address = match self.provider {
            Provider::Anthropic => "https://api.anthropic.com",
            Provider::Openai => OPENAI_ADDRESS,
            Provider::OpenaiCompatible => "http://localhost:11434/v1",
        };
        let kept_key = crate::words::words().settings.key_kept;
        let kept: Vec<gpui::EntityId> = self
            .secrets()
            .into_iter()
            .chain([(&self.embedding.key, EMBEDDING_KEY)])
            .filter(|(_, name)| self.kept.iter().any(|kept| kept == name))
            .map(|(input, _)| input.entity_id())
            .collect();
        let walking = self.walk.is_some();
        let named = |onboarding: &'static str, example: &'static str| {
            if walking { onboarding } else { example }
        };
        for (input, placeholder) in [
            (&self.api_key, key),
            (&self.embedding.key, words.key_optional),
            (&self.base_url, address),
            (
                &self.slack_app_token,
                named(words.slack_app_token, "xapp-…"),
            ),
            (
                &self.slack_bot_token,
                named(words.slack_bot_token, "xoxb-…"),
            ),
            (
                &self.slack_owner,
                named(words.slack_member, Messenger::Slack.owner_example()),
            ),
            (&self.telegram_token, named(words.bot_token, "")),
            (
                &self.telegram_owner,
                named(words.user_id, Messenger::Telegram.owner_example()),
            ),
            (&self.discord_token, named(words.bot_token, "")),
            (
                &self.discord_owner,
                named(words.user_id, Messenger::Discord.owner_example()),
            ),
        ] {
            let placeholder = if kept.contains(&input.entity_id()) {
                kept_key
            } else {
                placeholder
            };
            input.update(cx, |input, cx| {
                input.set_placeholder(SharedString::new_static(placeholder), cx)
            });
        }
        let said = &crate::words::words().settings;
        for (input, blank) in [
            (&self.model, said.choose_model),
            (&self.summary_model, said.same_as_chat),
        ] {
            input.update(cx, |input, cx| {
                input.set_placeholder(SharedString::new_static(blank), cx)
            });
        }
        let reply = if self.provider == Provider::Anthropic {
            SharedString::from(DEFAULT_MAX_TOKENS.to_string())
        } else {
            SharedString::new_static(said.server_chooses)
        };
        self.max_tokens
            .update(cx, |input, cx| input.set_placeholder(reply, cx));
        let model_form = self.form(cx);
        self.context_window.update(cx, |input, cx| {
            input.set_placeholder(
                SharedString::from(model_form.default_context_window().to_string()),
                cx,
            )
        });
        self.summary_context_window.update(cx, |input, cx| {
            input.set_placeholder(
                SharedString::from(model_form.default_summary_context_window().to_string()),
                cx,
            )
        });
        self.embedding.dimensions.update(cx, |input, cx| {
            input.set_placeholder(SharedString::new_static(said.server_chooses), cx)
        });
        if let Some(form) = self.connector_form.get() {
            let token = if form.keeps_token(cx) {
                kept_key
            } else if form.page().is_some() {
                ""
            } else {
                words.key_optional
            };
            let client_secret = if form.keeps_client_secret(cx) {
                kept_key
            } else {
                ""
            };
            for (input, placeholder) in [(&form.token, token), (&form.client_secret, client_secret)]
            {
                input.update(cx, |input, cx| {
                    input.set_placeholder(SharedString::new_static(placeholder), cx)
                });
            }
        }
        if let Some(form) = self.vault_form.get() {
            let (input, kept) = match &form.edit {
                VaultEdit::Secret {
                    name, hosts, value, ..
                } => {
                    let typed = typed_hosts(hosts.read(cx).text());
                    (value, self.keeps_value(name, &typed))
                }
                VaultEdit::Site { password, .. } => (password, true),
            };
            let placeholder = if kept { kept_key } else { "" };
            input.update(cx, |input, cx| {
                input.set_placeholder(SharedString::new_static(placeholder), cx)
            });
        }
    }

    fn under_tabs(&self, head: Div, body: Div) -> Div {
        match self.slides.get(super::PROVIDER) {
            Some((_, moved)) => head.child(arriving(("under-tabs", *moved), 0, body)),
            None => head.child(body),
        }
    }

    /// The assistant's character with a pencil, which opens and closes the wardrobe below it.
    /// The settings window and the onboarding window show the same one.
    pub(super) fn avatar(&self, theme: &Theme, cx: &mut gpui::Context<Self>) -> Div {
        let tile = div()
            .id("avatar")
            .debug_selector(|| "avatar".to_owned())
            .relative()
            .flex_none()
            .pr(px(BADGE_OUT))
            .pb(px(BADGE_OUT))
            .cursor_pointer()
            .child(self.avatar_picture.clone())
            .child(
                div()
                    .absolute()
                    .right_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .rounded_full()
                    .raised(theme)
                    .main_button(theme)
                    .child(
                        svg()
                            .path(PENCIL_ICON)
                            .size(px(11.))
                            .text_color(theme.canvas),
                    ),
            )
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, _, cx| {
                view.dressing = !view.dressing;
                cx.notify();
            }));
        div().relative().flex_none().child(tile)
    }

    fn walk_footer(&self, step: Step, theme: &Theme, cx: &mut gpui::Context<Self>) -> Div {
        let words = &words().onboarding;
        let joining = self.join.as_ref().map(|join| &join.state);
        let failed = match (&self.note, step, joining) {
            (Some(Note::Failed(error)), step, None) if step != Step::Key => Some(error.clone()),
            _ => None,
        };
        let backs = !self.chat_opening
            && match joining {
                Some(state) => matches!(state, Joining::Typing(_)),
                None => step.previous().is_some(),
            };
        let (action, moves_on) = match joining {
            _ if self.held() => (None, false),
            None => {
                let action = self.walk_action(step, cx);
                (action, action.is_some())
            }
            Some(Joining::Typing(_)) => {
                let empty = self
                    .join
                    .as_ref()
                    .is_some_and(|join| join.code.read(cx).text().trim().is_empty());
                let label = if empty {
                    words.paste_and_join
                } else {
                    words.join
                };
                (Some(label), true)
            }
            Some(Joining::Waiting) => (Some(words.joining), false),
        };
        let under = match joining {
            _ if self.chat_opening => None,
            None if step == Step::Welcome => Some(("join-pc", words.join_existing, Under::Join)),
            None if step == Step::Sandbox && self.sandbox_can_wait(cx) => {
                Some(("sandbox-later", words.sandbox_later, Under::Later))
            }
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_2()
            .px_6()
            .pt_4()
            .pb_6()
            .when(under.is_some(), |footer| footer.pb_4())
            .children(failed.map(|error| {
                div()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(theme.danger)
                    .child(prose(&error))
            }))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .when(backs, |footer| {
                        footer.child(
                            div()
                                .id("back")
                                .debug_selector(|| "back".to_owned())
                                .px_3()
                                .py_3()
                                .rounded(px(14.))
                                .text_color(theme.muted)
                                .when(!self.held(), |back| {
                                    back.cursor_pointer().hover(|back| back.bg(theme.bubble))
                                })
                                .child(words.back)
                                .in_tab_order(theme)
                                .on_click(cx.listener(Self::go_back)),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .id("next")
                                    .debug_selector(|| "next".to_owned())
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .h(px(if step == Step::Welcome && joining.is_none() {
                                        50.
                                    } else {
                                        48.
                                    }))
                                    .rounded(px(CARD))
                                    .main_button(theme)
                                    .when(moves_on, |next| {
                                        next.cursor_pointer().hover(|next| next.opacity(0.9))
                                    })
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(match action {
                                        Some(action) => action.into_any_element(),
                                        None => {
                                            thinking(theme.canvas, "checking").into_any_element()
                                        }
                                    })
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(Self::advance)),
                            )
                            .children(under.map(|(id, words, under)| {
                                div()
                                    .id(id)
                                    .debug_selector(move || id.to_owned())
                                    .flex()
                                    .justify_center()
                                    .py_1()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .text_color(theme.muted)
                                    .cursor_pointer()
                                    .child(words)
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(move |view, _, window, cx| match under {
                                        Under::Join => view.open_join(window, cx),
                                        Under::Later => view.step_on(Step::Sandbox, window, cx),
                                    }))
                            })),
                    ),
            )
    }
}

#[derive(Clone, Copy)]
enum Under {
    Join,
    Later,
}

fn told(theme: &Theme, ground: gpui::Rgba) -> Div {
    div()
        .lifted(theme)
        .w_full()
        .mt_4()
        .flex()
        .items_start()
        .gap_3()
        .px_4()
        .py_3()
        .rounded(px(CARD))
        .bg(ground)
}

fn heading(words: &'static str) -> Div {
    div()
        .mb_1()
        .text_size(px(22.))
        .line_height(px(30.))
        .font_weight(FontWeight::BOLD)
        .child(words)
}

fn arriving(id: impl Into<gpui::ElementId>, delay: u64, element: Div) -> AnimationElement<Div> {
    element.with_animation(
        id,
        MESSAGE_ENTER.after(Duration::from_millis(delay)),
        |element, shown| {
            element
                .opacity(shown)
                .relative()
                .top(px(RISE * (1. - shown)))
        },
    )
}

fn label(theme: &Theme, words: &'static str) -> Div {
    div()
        .mb_1p5()
        .text_xs()
        .line_height(px(16.))
        .text_color(theme.muted)
        .child(words)
}

#[derive(Clone, Copy)]
enum Ground {
    /// The window's canvas, as on the join step, where a field is a card.
    Canvas,
    /// A step's `surface` pane, where a field takes `canvas`.
    Pane,
}

fn field(
    theme: &Theme,
    window: &Window,
    cx: &App,
    id: &'static str,
    input: &Entity<TextInput>,
    alarm: bool,
    ground: Ground,
) -> Div {
    let focus = input.focus_handle(cx);
    let width = hairline(window);
    framed(
        theme,
        Outline::of_field(alarm),
        FIELD - width,
        width,
        div()
            .map(|fill| match ground {
                Ground::Canvas => fill.card(theme),
                Ground::Pane => fill.bg(theme.canvas),
            })
            .id(id)
            .flex()
            .items_center()
            .h(px(42.) - px(2. * width))
            .px_3p5()
            .rounded(px(FIELD) - px(width))
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
                cx.stop_propagation();
            })
            .child(input.clone()),
    )
}
