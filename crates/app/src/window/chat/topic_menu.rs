//! The conversation channels section inside the left menu drawer: switches between the default
//! conversation and named channels, shows unread dots, opens a modal to create new channels, and
//! opens a menu for a channel from the button its row shows on hover. Dragging a row to
//! another place is in `topic_drag`, and what the menu's instructions open in `topic_instructions`.

use std::cell::Cell;
use std::rc::Rc;

use dotori_link::window::FromWindow;
use dotori_link::window::TopicInfo;
use gpui::Bounds;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::ElementId;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::KeyDownEvent;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::Pixels;
use gpui::SharedString;
use gpui::Stateful;
use gpui::Window;
use gpui::anchored;
use gpui::canvas;
use gpui::deferred;
use gpui::div;
use gpui::point;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::identity;
use crate::topics::DEFAULT_PLACE;
use crate::window::focus::TabStopExt;
use crate::window::icons::BUBBLE_ICON;
use crate::window::icons::CHECK_ICON;
use crate::window::icons::DOTS_ICON;
use crate::window::icons::PENCIL_ICON;
use crate::window::icons::PLUS_ICON;
use crate::window::icons::TRASH_ICON;
use crate::window::input::Submit;
use crate::window::line::line;
use crate::window::modal;
use crate::window::modal::Modal;
use crate::window::parts::tip;
use crate::window::reply;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::words::words;

use super::ChatView;
use super::EDGE;
use super::LinkState;

pub(super) const PAD: f32 = 8.;
const ROW_GAP: f32 = 6.;
pub(super) const ROW_HEIGHT: f32 = 34.;
pub(super) const ROWS_GAP: f32 = 2.;
const SMALL_ICON: f32 = 13.;
const RIGHT_MARK: f32 = 12.;
const ACTION_BUTTON: f32 = 22.;
pub(super) const ADD_RIGHT_PAD: f32 = PAD - (ACTION_BUTTON - RIGHT_MARK) / 2.;
pub(super) const MD: f32 = 8.;
const MENU_GAP: f32 = 4.;

/// The open menu of a channel (`None` is the main one): whose it is, and the button it hangs from.
pub(super) struct TopicMenu {
    id: Option<String>,
    name: String,
    button: Bounds<Pixels>,
}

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

    pub(super) fn leave_topic_rows(&mut self) {
        self.hovered_topic = None;
        self.topic_menu = None;
    }

    fn turn_topic_menu(&mut self, menu: TopicMenu, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .topic_menu
            .as_ref()
            .is_some_and(|open| open.id == menu.id)
        {
            self.close_topic_menu(window, cx);
            return;
        }
        self.topic_menu = Some(menu);
        window.focus(&self.menu_focus, cx);
        cx.notify();
    }

    fn close_topic_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.topic_menu.take().is_some() {
            window.focus(&self.drawer_focus, cx);
            cx.notify();
        }
    }

    pub(super) fn topic_menu_shown(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let TopicMenu { id, name, button } = self.topic_menu.as_ref()?;
        let button = *button;
        let menu = reply::menu_card(theme, "topic-menu")
            .track_focus(&self.menu_focus)
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    view.close_topic_menu(window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    if !button.contains(&event.position) {
                        view.close_topic_menu(window, cx);
                    }
                }),
            )
            .when(self.instructs, |menu| {
                let (id, name) = (id.clone(), name.clone());
                menu.child(
                    reply::menu_row(
                        theme,
                        "topic-menu-instructions",
                        PENCIL_ICON,
                        words().settings.instructions_title,
                    )
                    .in_tab_order(theme)
                    .on_click(cx.listener(
                        move |view, _: &ClickEvent, window, cx| {
                            view.start_instructing(id.clone(), name.clone(), window, cx);
                        },
                    )),
                )
            })
            .when_some(id.clone(), |menu, id| {
                let name = name.clone();
                menu.child(
                    reply::menu_row(
                        theme,
                        "topic-menu-remove",
                        TRASH_ICON,
                        words().chat.remove_topic_confirm,
                    )
                    .in_tab_order(theme)
                    .on_click(cx.listener(
                        move |view, _: &ClickEvent, window, cx| {
                            view.ask_remove_topic(id.clone(), name.clone(), window, cx);
                        },
                    )),
                )
            });
        Some(
            deferred(
                anchored()
                    .position(point(button.left(), button.bottom() + px(MENU_GAP)))
                    .snap_to_window_with_margin(px(EDGE))
                    .child(menu),
            )
            .with_priority(1),
        )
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
        self.shut_drawer(cx);
        self.focus_composer = false;
        self.topic_adding = true;
        self.topic_input.update(cx, |input, cx| {
            let _ = input.take(cx);
        });
        window.focus(&self.topic_input.focus_handle(cx), cx);
        cx.notify();
    }

    fn cancel_add_topic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_topic_adding(cx);
        window.focus(&self.input.focus_handle(cx), cx);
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
            window.focus(&self.input.focus_handle(cx), cx);
            cx.notify();
        }
    }

    pub(super) fn topic_add_modal(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        if !self.topic_adding {
            return None;
        }
        let all = &words().chat;
        let trimmed = self.topic_input.read(cx).text().trim();
        let ready = !trimmed.is_empty()
            && trimmed.chars().count() <= crate::topics::MAX_NAME_CHARS
            && matches!(self.link, LinkState::Connected);
        let field = div()
            .id("topic-add-input")
            .debug_selector(|| String::from("topic-add-input"))
            .px_3()
            .py_2()
            .rounded(px(MD))
            .bg(theme.canvas)
            .cursor_text()
            .on_action(cx.listener(|view, _: &Submit, window, cx| {
                cx.stop_propagation();
                view.submit_new_topic(window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, cx| {
                    window.focus(&view.topic_input.focus_handle(cx), cx);
                    cx.stop_propagation();
                }),
            )
            .child(self.topic_input.clone());
        Some(modal::prompt(
            "topic-add",
            all.new_topic,
            field,
            (
                all.cancel,
                false,
                Rc::new(cx.listener(|view, _, window, cx| view.cancel_add_topic(window, cx))),
            ),
            (
                all.create_topic,
                ready,
                Rc::new(cx.listener(|view, _, window, cx| view.submit_new_topic(window, cx))),
            ),
            &self.topic_add_focus,
            theme,
        ))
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
        window.focus(&modal.focus_handle(), cx);
        self.topic_remove = Some(modal);
        cx.notify();
    }

    fn confirm_remove_topic(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.topic_remove = None;
        if matches!(self.link, LinkState::Connected) {
            let _ = self.say.send(FromWindow::RemoveTopic { id });
        }
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    fn decline_remove_topic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.topic_remove = None;
        window.focus(&self.input.focus_handle(cx), cx);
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
            .size(px(ACTION_BUTTON))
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
            .gap(px(ROW_GAP))
            .pl(px(PAD))
            .pr(px(ADD_RIGHT_PAD))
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
            .child(
                div()
                    .debug_selector(|| String::from("side-topics-label"))
                    .flex_1()
                    .min_w_0()
                    .child(all.side_topics),
            )
            .child(add_button);

        let default_selected = self.topic.is_none();
        let default_unread = !default_selected && self.default_unread;
        let default_row = div()
            .id("topic-default")
            .debug_selector(|| String::from("topic-default"))
            .flex()
            .items_center()
            .gap(px(ROW_GAP))
            .h(px(ROW_HEIGHT))
            .pl(px(PAD))
            .pr(px(ADD_RIGHT_PAD))
            .rounded(px(MD))
            .cursor_pointer()
            .when(default_selected || self.channel_pointed_at(None), |row| {
                row.bg(theme.bubble)
            })
            .on_hover(cx.listener(|view, over: &bool, _, cx| {
                view.point_at_channel(None, *over, cx);
            }))
            .child(
                div()
                    .debug_selector(|| String::from("topic-default-label"))
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(theme.text)
                    .child(line(identity::name())),
            )
            .children(self.more_button(None, identity::name(), theme, cx))
            .children(row_mark(
                Some("topic-default-mark"),
                default_selected,
                default_unread,
                theme,
            ))
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.select_topic(None, cx);
            }));

        let topic_rows: Vec<_> = self
            .topics_in_order()
            .into_iter()
            .enumerate()
            .map(|(n, topic)| {
                let row = self.topic_row(topic, theme, cx);
                self.making_room(n, &topic.id, row)
            })
            .collect();
        let topic_rows = self.takes_topic_drags(
            div()
                .flex()
                .flex_col()
                .gap(px(ROWS_GAP))
                .children(topic_rows),
            cx,
        );

        let divider = div()
            .my(px(4.))
            .mx(px(PAD))
            .h(px(hairline(window)))
            .bg(theme.line);

        div()
            .flex()
            .flex_col()
            .gap(px(ROWS_GAP))
            .child(heading)
            .child(default_row)
            .when(!self.topics.is_empty(), |list| list.child(topic_rows))
            .child(divider)
    }

    fn channel_menu_open(&self, id: Option<&str>) -> bool {
        self.topic_menu
            .as_ref()
            .is_some_and(|menu| menu.id.as_deref() == id)
    }

    fn channel_pointed_at(&self, id: Option<&str>) -> bool {
        self.channel_menu_open(id)
            || self.hovered_topic.as_deref() == Some(id.unwrap_or(DEFAULT_PLACE))
    }

    fn point_at_channel(&mut self, id: Option<&str>, over: bool, cx: &mut Context<Self>) {
        let place = id.unwrap_or(DEFAULT_PLACE);
        if over != (self.hovered_topic.as_deref() == Some(place)) {
            self.hovered_topic = over.then(|| place.to_owned());
            cx.notify();
        }
    }

    fn more_button(
        &self,
        id: Option<&str>,
        name: String,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.channel_pointed_at(id) || id.is_none() && !self.instructs {
            return None;
        }
        let opened = self.channel_menu_open(id);
        let selector = format!("topic-more-{}", id.unwrap_or(DEFAULT_PLACE));
        let id = id.map(str::to_owned);
        let drawn = Rc::new(Cell::new(Bounds::default()));
        let note = Rc::clone(&drawn);
        let button = div()
            .id(ElementId::from(SharedString::from(selector.clone())))
            .debug_selector(move || selector.clone())
            .flex_none()
            .size(px(ACTION_BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .cursor_pointer()
            .relative()
            .when(opened, |button| button.bg(theme.selection))
            .hover(|button| button.bg(theme.selection))
            .when(!opened, |button| {
                button.tooltip(tip(vec![SharedString::new_static(words().chat.topic_more)]))
            })
            .child(
                canvas(move |bounds, _, _| note.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(
                svg()
                    .path(DOTS_ICON)
                    .size(px(SMALL_ICON))
                    .text_color(theme.muted),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                let menu = TopicMenu {
                    id: id.clone(),
                    name: name.clone(),
                    button: drawn.get(),
                };
                view.turn_topic_menu(menu, window, cx);
            }));
        Some(button)
    }

    fn topic_row(&self, topic: &TopicInfo, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = self.topic.as_deref() == Some(topic.id.as_str());
        let unread = !selected && topic.unread;
        let hovered = self.channel_pointed_at(Some(&topic.id));
        let target_id = topic.id.clone();
        let hover_id = topic.id.clone();
        let selector = format!("topic-row-{}", topic.id);
        let more_button = self.more_button(Some(&topic.id), topic.name.clone(), theme, cx);
        let label_selector = format!("topic-row-label-{}", topic.id);
        div()
            .id(ElementId::from(SharedString::from(selector.clone())))
            .debug_selector(move || selector.clone())
            .flex()
            .items_center()
            .gap(px(ROW_GAP))
            .h(px(ROW_HEIGHT))
            .pl(px(PAD))
            .pr(px(ADD_RIGHT_PAD))
            .rounded(px(MD))
            .cursor_pointer()
            .when(selected || hovered, |row| row.bg(theme.bubble))
            .on_hover(cx.listener(move |view, over: &bool, _, cx| {
                view.point_at_channel(Some(&hover_id), *over, cx);
            }))
            .child(
                div()
                    .debug_selector(move || label_selector.clone())
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(theme.text)
                    .child(line(topic.name.clone())),
            )
            .children(more_button)
            .children(row_mark(None, selected, unread, theme))
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.select_topic(Some(target_id.clone()), cx);
            }))
            .map(|row| self.drags(row, topic, cx))
    }
}

fn row_mark(
    selector: Option<&'static str>,
    selected: bool,
    unread: bool,
    theme: &Theme,
) -> Option<Div> {
    let slot = || {
        let mut wrap = div()
            .flex_none()
            .w(px(ACTION_BUTTON))
            .flex()
            .items_center()
            .justify_center();
        if let Some(name) = selector {
            wrap = wrap.debug_selector(move || String::from(name));
        }
        wrap
    };
    if selected {
        Some(
            slot().child(
                svg()
                    .path(CHECK_ICON)
                    .size(px(SMALL_ICON))
                    .text_color(theme.primary),
            ),
        )
    } else if unread {
        Some(
            slot()
                .text_xs()
                .line_height(px(16.))
                .text_color(theme.primary)
                .child("•"),
        )
    } else {
        None
    }
}
