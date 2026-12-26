//! The conversation topics section inside the left menu drawer: switches between the default
//! conversation and named topics, shows unread dots and previews, and creates new topics inline
//! without a confirmation card.

use std::rc::Rc;

use dotori_link::window::FromWindow;
use dotori_link::window::TopicInfo;
use gpui::AnyElement;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::ElementId;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::KeyDownEvent;
use gpui::MouseButton;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::identity;
use crate::window::focus::TabStopExt;
use crate::window::icons::BUBBLE_ICON;
use crate::window::icons::CHECK_ICON;
use crate::window::icons::PLUS_ICON;
use crate::window::icons::TRASH_ICON;
use crate::window::input::Submit;
use crate::window::line::line;
use crate::window::modal::Modal;
use crate::window::parts::tip;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::words::words;

use super::ChatView;
use super::LinkState;

const PAD: f32 = 8.;
const ROW_PAD: f32 = 6.;
const SMALL_ICON: f32 = 13.;
const REMOVE_BUTTON: f32 = 22.;
const MD: f32 = 8.;

impl ChatView {
    pub(super) fn active_topic_name(&self) -> Option<&str> {
        let id = self.topic.as_deref()?;
        self.topics
            .iter()
            .find(|topic| topic.id == id)
            .map(|topic| topic.name.as_str())
    }

    pub(super) fn has_other_unread_topic(&self) -> bool {
        let default_unread = self.topic.is_some() && self.default_unread;
        let other_unread = self
            .topics
            .iter()
            .any(|topic| self.topic.as_deref() != Some(topic.id.as_str()) && topic.unread);
        default_unread || other_unread
    }

    pub(super) fn reset_topic_adding(&mut self, cx: &mut Context<Self>) -> bool {
        if self.topic_adding {
            self.topic_adding = false;
            self.topic_input.update(cx, |input, cx| {
                let _ = input.take(cx);
            });
            true
        } else {
            false
        }
    }

    fn select_topic(&mut self, target: Option<String>, cx: &mut Context<Self>) {
        self.shut_drawer(cx);
        self.pending_reveal = None;
        self.pending_found = None;
        if self.topic == target || !matches!(self.link, LinkState::Connected) {
            return;
        }
        self.topic = target.clone();
        self.replying = None;
        self.watched_sent = None;
        let _ = self.say.send(FromWindow::OpenTopic { topic: target });
        cx.notify();
    }

    fn start_add_topic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.link, LinkState::Connected)
            || !self.drawer.is_some_and(|drawer| drawer.opens())
        {
            return;
        }
        self.topic_adding = true;
        self.topic_input.update(cx, |input, cx| {
            let _ = input.take(cx);
        });
        window.focus(&self.topic_input.focus_handle(cx));
        cx.notify();
    }

    fn submit_new_topic(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.link, LinkState::Connected) {
            return;
        }
        let name = self.topic_input.update(cx, |input, cx| {
            if input.composing() {
                None
            } else {
                let text = input.text().trim().to_owned();
                if text.is_empty() || text.chars().count() > crate::topics::MAX_NAME_CHARS {
                    None
                } else {
                    let _ = input.take(cx);
                    Some(text)
                }
            }
        });
        if let Some(name) = name {
            self.topic_adding = false;
            self.replying = None;
            self.pending_reveal = None;
            self.pending_found = None;
            let _ = self.say.send(FromWindow::AddTopic { name });
            self.shut_drawer(cx);
        }
    }

    fn ask_remove_topic(
        &mut self,
        id: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.link, LinkState::Connected)
            || !self.drawer.is_some_and(|drawer| drawer.opens())
        {
            return;
        }
        self.shut_drawer(cx);
        self.focus_composer = false;
        let said = &words().chat;
        let modal = Modal::new(
            SharedString::from(said.remove_topic_title),
            (
                SharedString::from(said.remove_topic_confirm),
                Rc::new(cx.listener(move |view, _, window, cx| {
                    view.confirm_remove_topic(id.clone(), window, cx);
                })),
            ),
            cx,
        )
        .line(SharedString::from(name))
        .decline((
            SharedString::from(said.cancel),
            Rc::new(cx.listener(|view, _, window, cx| view.decline_remove_topic(window, cx))),
        ));
        window.focus(&modal.focus_handle());
        self.topic_remove = Some(modal);
        cx.notify();
    }

    fn confirm_remove_topic(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.topic_remove = None;
        if matches!(self.link, LinkState::Connected) {
            let _ = self.say.send(FromWindow::RemoveTopic { id });
        }
        window.focus(&self.input.focus_handle(cx));
        cx.notify();
    }

    fn decline_remove_topic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.topic_remove = None;
        window.focus(&self.input.focus_handle(cx));
        cx.notify();
    }

    pub(super) fn topic_remove_modal(&self, theme: &Theme, window: &Window) -> Option<Div> {
        self.topic_remove.as_ref().map(|modal| {
            div()
                .absolute()
                .inset_0()
                .child(modal.render(window, theme))
        })
    }

    pub(super) fn topics_section(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let all = &words().chat;
        let add_button = div()
            .id("topic-add")
            .debug_selector(|| String::from("topic-add"))
            .flex_none()
            .size(px(22.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|button| button.bg(theme.bubble))
            .tooltip(tip(vec![SharedString::new_static(all.new_topic)]))
            .child(
                svg()
                    .path(PLUS_ICON)
                    .size(px(SMALL_ICON))
                    .text_color(theme.muted),
            )
            .in_tab_order(theme)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.start_add_topic(window, cx);
            }));

        let heading = div()
            .id("side-topics")
            .debug_selector(|| String::from("side-topics"))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(PAD))
            .py(px(4.))
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.muted)
            .child(
                svg()
                    .path(BUBBLE_ICON)
                    .flex_none()
                    .size(px(SMALL_ICON))
                    .text_color(theme.muted),
            )
            .child(div().flex_1().min_w_0().child(all.side_topics))
            .child(add_button);

        let add_box = self.topic_adding.then(|| {
            div()
                .id("topic-add-box")
                .debug_selector(|| String::from("topic-add-box"))
                .px(px(PAD))
                .py(px(2.))
                .on_action(cx.listener(|view, _: &Submit, _, cx| {
                    cx.stop_propagation();
                    view.submit_new_topic(cx);
                }))
                .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        view.reset_topic_adding(cx);
                        window.focus(&view.drawer_focus);
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .debug_selector(|| String::from("topic-add-input"))
                        .px(px(PAD))
                        .py(px(5.))
                        .rounded(px(MD))
                        .bg(theme.canvas)
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|view, _, window, cx| {
                                window.focus(&view.topic_input.focus_handle(cx));
                                cx.stop_propagation();
                            }),
                        )
                        .child(self.topic_input.clone()),
                )
        });

        let default_selected = self.topic.is_none();
        let default_unread = !default_selected && self.default_unread;
        let default_row = div()
            .id("topic-default")
            .debug_selector(|| String::from("topic-default"))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(PAD))
            .py(px(ROW_PAD))
            .rounded(px(MD))
            .cursor_pointer()
            .when(default_selected, |row| row.bg(theme.bubble))
            .hover(|row| row.bg(theme.bubble))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(theme.text)
                    .child(line(identity::name())),
            )
            .children(row_mark(default_selected, default_unread, theme))
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.select_topic(None, cx);
            }));

        let topic_rows: Vec<_> = self
            .topics
            .iter()
            .map(|topic| self.topic_row(topic, theme, cx))
            .collect();

        let divider = div()
            .my(px(4.))
            .mx(px(PAD))
            .h(px(hairline(window)))
            .bg(theme.line);

        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(heading)
            .children(add_box)
            .child(default_row)
            .children(topic_rows)
            .child(divider)
    }

    fn topic_row(&self, topic: &TopicInfo, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.topic.as_deref() == Some(topic.id.as_str());
        let unread = !selected && topic.unread;
        let target_id = topic.id.clone();
        let remove_id = topic.id.clone();
        let remove_name = topic.name.clone();
        let selector = format!("topic-row-{}", topic.id);
        let remove_selector = format!("topic-remove-{}", topic.id);
        let group_name = SharedString::from(format!("topic-row-group-{}", topic.id));
        let preview = topic
            .preview
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let remove_button = div()
            .id(ElementId::from(SharedString::from(format!(
                "topic-remove-{}",
                topic.id
            ))))
            .debug_selector(move || remove_selector.clone())
            .flex_none()
            .size(px(REMOVE_BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .cursor_pointer()
            .opacity(0.)
            .group_hover(group_name.clone(), |button| button.opacity(1.))
            .in_focus(|button| button.opacity(1.))
            .hover(|button| button.bg(theme.danger_soft))
            .tooltip(tip(vec![SharedString::new_static(
                words().chat.remove_topic_confirm,
            )]))
            .child(
                svg()
                    .path(TRASH_ICON)
                    .size(px(SMALL_ICON))
                    .text_color(theme.muted),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                view.ask_remove_topic(remove_id.clone(), remove_name.clone(), window, cx);
            }));
        div()
            .id(ElementId::from(SharedString::from(selector.clone())))
            .group(group_name)
            .debug_selector(move || selector.clone())
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(PAD))
            .py(px(ROW_PAD))
            .rounded(px(MD))
            .cursor_pointer()
            .when(selected, |row| row.bg(theme.bubble))
            .hover(|row| row.bg(theme.bubble))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(theme.text)
                            .child(line(topic.name.clone())),
                    )
                    .when_some(preview, |col, preview| {
                        col.child(
                            div()
                                .text_xs()
                                .line_height(px(16.))
                                .text_color(theme.muted)
                                .child(line(preview)),
                        )
                    }),
            )
            .child(remove_button)
            .children(row_mark(selected, unread, theme))
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.select_topic(Some(target_id.clone()), cx);
            }))
            .into_any_element()
    }
}

fn row_mark(selected: bool, unread: bool, theme: &Theme) -> Option<Div> {
    if selected {
        Some(
            div().flex_none().child(
                svg()
                    .path(CHECK_ICON)
                    .size(px(SMALL_ICON))
                    .text_color(theme.primary),
            ),
        )
    } else if unread {
        Some(
            div()
                .flex_none()
                .text_xs()
                .line_height(px(16.))
                .text_color(theme.primary)
                .child("•"),
        )
    } else {
        None
    }
}
