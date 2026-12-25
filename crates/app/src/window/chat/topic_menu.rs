//! The topic switcher dropdown under the assistant's picture and name: switches between the
//! default conversation and named topics, shows unread dots and previews, and creates new topics
//! inline without a confirmation card.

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
use gpui::MouseDownEvent;
use gpui::SharedString;
use gpui::Window;
use gpui::deferred;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::identity;
use crate::window::figure;
use crate::window::figure::Moves;
use crate::window::focus::TabStopExt;
use crate::window::icons::BUBBLE_ICON;
use crate::window::icons::CHECK_ICON;
use crate::window::icons::PLUS_ICON;
use crate::window::input::Submit;
use crate::window::line::line;
use crate::window::surface::SurfaceExt;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::window::tokens::PICKER;
use crate::words::words;

use super::ChatView;
use super::HEAD;
use super::LinkState;

const MENU_TOP: f32 = HEAD + 6.;
const ICON_SIDE: f32 = 16.;
const SMALL_ICON: f32 = 14.;
const ROW_DOT: f32 = 7.;
const MAX_LIST_HEIGHT: f32 = 320.;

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

    pub(super) fn toggle_topic_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.topic_menu {
            self.close_topic_menu(window, cx);
        } else {
            self.menu = None;
            self.topic_menu = true;
            self.topic_adding = false;
            window.focus(&self.topic_menu_focus);
            cx.notify();
        }
    }

    pub(super) fn close_topic_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.topic_menu || self.topic_adding {
            self.topic_menu = false;
            self.topic_adding = false;
            self.topic_input.update(cx, |input, cx| {
                let _ = input.take(cx);
            });
            window.focus(&self.input.focus_handle(cx));
            cx.notify();
        }
    }

    fn select_topic(
        &mut self,
        target: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_topic_menu(window, cx);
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
        self.topic_adding = true;
        self.topic_input.update(cx, |input, cx| {
            let _ = input.take(cx);
        });
        window.focus(&self.topic_input.focus_handle(cx));
        cx.notify();
    }

    fn submit_new_topic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.link, LinkState::Connected) {
            return;
        }
        let name = self.topic_input.update(cx, |input, cx| {
            if input.composing() {
                None
            } else {
                let text = input.text().trim().to_owned();
                if text.is_empty() {
                    None
                } else {
                    let _ = input.take(cx);
                    Some(text)
                }
            }
        });
        if let Some(name) = name {
            let _ = self.say.send(FromWindow::AddTopic { name });
            self.close_topic_menu(window, cx);
        }
    }

    pub(super) fn topic_menu_view(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !self.topic_menu {
            return None;
        }
        let default_selected = self.topic.is_none();
        let default_bg = if default_selected {
            theme.bubble
        } else {
            theme.surface
        };
        let default_row = div()
            .id("topic-default")
            .debug_selector(|| String::from("topic-default"))
            .flex()
            .items_center()
            .gap_2p5()
            .px_2p5()
            .py_2()
            .rounded_lg()
            .cursor_pointer()
            .when(default_selected, |row| row.bg(theme.bubble))
            .hover(|row| row.bg(theme.bubble))
            .child(
                div()
                    .flex_none()
                    .size(px(ICON_SIDE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(figure::figure(
                        identity::character(),
                        theme,
                        ICON_SIDE,
                        default_bg,
                        Moves::still(),
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .child(line(identity::name())),
            )
            .children(row_mark(default_selected, self.default_unread, theme))
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.select_topic(None, window, cx);
            }));

        let topic_rows: Vec<_> = self
            .topics
            .iter()
            .enumerate()
            .map(|(index, topic)| self.topic_row(index, topic, theme, cx))
            .collect();

        let footer = if self.topic_adding {
            div()
                .id("topic-add-box")
                .debug_selector(|| String::from("topic-add-box"))
                .px_1()
                .py_1()
                .on_action(cx.listener(|view, _: &Submit, window, cx| {
                    cx.stop_propagation();
                    view.submit_new_topic(window, cx);
                }))
                .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        view.topic_adding = false;
                        window.focus(&view.topic_menu_focus);
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .debug_selector(|| String::from("topic-add-input"))
                        .px_2p5()
                        .py_1p5()
                        .rounded_md()
                        .bg(theme.canvas)
                        .child(self.topic_input.clone()),
                )
        } else {
            div()
                .id("topic-add")
                .debug_selector(|| String::from("topic-add"))
                .flex()
                .items_center()
                .gap_2p5()
                .px_2p5()
                .py_2()
                .rounded_lg()
                .cursor_pointer()
                .hover(|row| row.bg(theme.bubble))
                .child(
                    svg()
                        .path(PLUS_ICON)
                        .flex_none()
                        .size(px(SMALL_ICON))
                        .text_color(theme.muted),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(theme.muted)
                        .child(line(words().chat.new_topic)),
                )
                .in_tab_order(theme)
                .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                    view.start_add_topic(window, cx);
                }))
        };

        let divider = div().my_1().mx_1().h(px(hairline(window))).bg(theme.line);

        Some(
            deferred(
                div()
                    .absolute()
                    .top(px(MENU_TOP))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .id("topic-menu")
                            .debug_selector(|| String::from("topic-menu"))
                            .occlude()
                            .track_focus(&self.topic_menu_focus)
                            .w(px(PICKER))
                            .p_1p5()
                            .flex()
                            .flex_col()
                            .rounded_2xl()
                            .card(theme)
                            .text_color(theme.text)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.key == "escape" {
                                    view.close_topic_menu(window, cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .on_mouse_down_out(cx.listener(
                                |view, _: &MouseDownEvent, window, cx| {
                                    view.close_topic_menu(window, cx);
                                },
                            ))
                            .child(
                                div()
                                    .max_h(px(MAX_LIST_HEIGHT))
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(default_row)
                                    .children(topic_rows),
                            )
                            .child(divider)
                            .child(footer),
                    ),
            )
            .with_priority(1),
        )
    }

    fn topic_row(
        &self,
        index: usize,
        topic: &TopicInfo,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.topic.as_deref() == Some(topic.id.as_str());
        let target_id = topic.id.clone();
        let selector = format!("topic-row-{}", topic.id);
        let preview = topic
            .preview
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        div()
            .id(ElementId::from(SharedString::from(format!(
                "topic-row-{index}"
            ))))
            .debug_selector(move || selector.clone())
            .flex()
            .items_center()
            .gap_2p5()
            .px_2p5()
            .py_2()
            .rounded_lg()
            .cursor_pointer()
            .when(selected, |row| row.bg(theme.bubble))
            .hover(|row| row.bg(theme.bubble))
            .child(
                svg()
                    .path(BUBBLE_ICON)
                    .flex_none()
                    .size(px(SMALL_ICON))
                    .text_color(theme.muted),
            )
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
                            .font_weight(FontWeight::MEDIUM)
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
            .children(row_mark(selected, topic.unread, theme))
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                view.select_topic(Some(target_id.clone()), window, cx);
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
                .size(px(ROW_DOT))
                .rounded_full()
                .bg(theme.primary),
        )
    } else {
        None
    }
}
