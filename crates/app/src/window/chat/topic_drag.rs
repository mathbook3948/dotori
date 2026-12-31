//! Dragging a channel to another place in the drawer's list. The row floats under the pointer,
//! the others make room as it passes them, and letting go anywhere keeps the order shown.

use dotori_link::window::FromWindow;
use dotori_link::window::TopicInfo;
use gpui::AnimationExt;
use gpui::AnyElement;
use gpui::Context;
use gpui::Div;
use gpui::DragMoveEvent;
use gpui::MouseButton;
use gpui::MouseUpEvent;
use gpui::Pixels;
use gpui::Render;
use gpui::SharedString;
use gpui::Stateful;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::window::line::line;
use crate::window::motion::FOLLOW;
use crate::window::parts::typeface;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::CHANNEL_ROW;
use crate::window::tokens::DRAWER;

use super::ChatView;
use super::LinkState;
use super::topic_menu::ADD_RIGHT_PAD;
use super::topic_menu::MD;
use super::topic_menu::PAD;
use super::topic_menu::ROWS_GAP;

/// The channel being dragged, and the order the drawer shows meanwhile.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TopicDrag {
    id: String,
    grabbed_at: Pixels,
    order: Vec<String>,
    before: Vec<String>,
    turns: usize,
}

impl TopicDrag {
    pub(super) fn new(id: String, grabbed_at: Pixels, order: Vec<String>) -> Self {
        Self {
            id,
            grabbed_at,
            before: order.clone(),
            order,
            turns: 0,
        }
    }

    /// Moves the dragged channel to the place `along` the list, from 0 at its top to 1 at its
    /// end. Returns whether that is another place than the one it had.
    pub(super) fn over(&mut self, along: f32) -> bool {
        let Some(from) = place_of(&self.order, &self.id) else {
            return false;
        };
        let last = self.order.len() - 1;
        let to = ((along.max(0.) * self.order.len() as f32) as usize).min(last);
        if to == from {
            return false;
        }
        self.before = self.order.clone();
        let id = self.order.remove(from);
        self.order.insert(to, id);
        self.turns += 1;
        true
    }
}

fn place_of(order: &[String], id: &str) -> Option<usize> {
    order.iter().position(|other| other == id)
}

/// `topics` in `order`, after the ones it does not name.
pub(super) fn in_order<'a>(topics: &'a [TopicInfo], order: &[String]) -> Vec<&'a TopicInfo> {
    let mut list: Vec<&TopicInfo> = topics.iter().collect();
    list.sort_by_key(|topic| place_of(order, &topic.id));
    list
}

struct Dragged;

struct Floating {
    name: String,
}

impl Render for Floating {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        div()
            .flex()
            .items_center()
            .w(px(DRAWER - 2. * PAD))
            .h(px(CHANNEL_ROW))
            .pl(px(PAD))
            .pr(px(ADD_RIGHT_PAD))
            .rounded(px(MD))
            .dragged(&theme)
            .font(typeface())
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(theme.text)
            .child(div().flex_1().min_w_0().child(line(self.name.clone())))
    }
}

impl ChatView {
    pub(super) fn topics_in_order(&self) -> Vec<&TopicInfo> {
        match &self.topic_drag {
            Some(drag) => in_order(&self.topics, &drag.order),
            None => self.topics.iter().collect(),
        }
    }

    pub(super) fn drags(
        &self,
        row: Stateful<Div>,
        topic: &TopicInfo,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if self.topics.len() < 2 || !matches!(self.link, LinkState::Connected) {
            return row;
        }
        let view = cx.entity().downgrade();
        let (id, name) = (topic.id.clone(), topic.name.clone());
        row.on_drag(Dragged, move |_, grabbed, _, cx| {
            let _ = view.update(cx, |view, cx| {
                let order = view.topics.iter().map(|topic| topic.id.clone()).collect();
                view.leave_topic_rows();
                view.topic_drag = Some(TopicDrag::new(id.clone(), grabbed.y, order));
                cx.notify();
            });
            let name = name.clone();
            cx.new(|_| Floating { name })
        })
    }

    pub(super) fn takes_topic_drags(&self, rows: Div, cx: &mut Context<Self>) -> Div {
        rows.on_drag_move(cx.listener(|view, moved: &DragMoveEvent<Dragged>, _, cx| {
            let Some(drag) = &mut view.topic_drag else {
                return;
            };
            let middle = moved.event.position.y - drag.grabbed_at + px(CHANNEL_ROW / 2.);
            let along = (middle - moved.bounds.top()) / moved.bounds.size.height;
            if drag.over(along) {
                cx.notify();
            }
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(Self::drop_topic))
        .on_mouse_up_out(MouseButton::Left, cx.listener(Self::drop_topic))
    }

    pub(super) fn making_room(&self, n: usize, id: &str, row: Stateful<Div>) -> AnyElement {
        let Some(drag) = &self.topic_drag else {
            return row.into_any_element();
        };
        if drag.id == id {
            return row.invisible().into_any_element();
        }
        match place_of(&drag.before, id) {
            Some(was) if was != n => {
                let from = (was as f32 - n as f32) * (CHANNEL_ROW + ROWS_GAP);
                row.relative()
                    .with_animation(
                        SharedString::from(format!("topic-room-{id}-{}", drag.turns)),
                        FOLLOW.animation(),
                        move |row, shown| row.top(px(from * (1. - shown))),
                    )
                    .into_any_element()
            }
            _ => row.into_any_element(),
        }
    }

    fn drop_topic(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.topic_drag.take() else {
            return;
        };
        cx.notify();
        let topics: Vec<TopicInfo> = in_order(&self.topics, &drag.order)
            .into_iter()
            .cloned()
            .collect();
        if topics == self.topics || !matches!(self.link, LinkState::Connected) {
            return;
        }
        let ids = topics.iter().map(|topic| topic.id.clone()).collect();
        self.topics = topics;
        let _ = self.say.send(FromWindow::ArrangeTopics { ids });
    }

    /// Puts the dragged channel back where it was. Returns whether one was being dragged.
    pub(crate) fn cancel_topic_drag(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let dragging = self.topic_drag.take().is_some();
        if dragging {
            cx.stop_active_drag(window);
            cx.notify();
        }
        dragging
    }
}

#[cfg(test)]
#[path = "topic_drag.test.rs"]
mod tests;
