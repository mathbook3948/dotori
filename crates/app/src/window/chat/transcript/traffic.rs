use dotori_connectors::channel::DECISION;
use dotori_link::room::RoomName;
use dotori_link::window::ToWindow;
use gpui::Div;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Svg;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;
use gpui::svg;

use crate::identity;
use crate::routines;
use crate::routines::Deliver;
use crate::routines::ROUTINE;
use crate::topics;
use crate::topics::TOPIC;
use crate::topics::TopicPlace;
use crate::window::attach::Size;
use crate::window::hug::Edge;
use crate::window::hug::hug;
use crate::window::icons::BUBBLE_ICON;
use crate::window::icons::CLOCK_ICON;
use crate::window::icons::channel_icon;
use crate::window::line::line;
use crate::window::select::Pen;
use crate::window::skeleton::Awaited;
use crate::window::skeleton::Skeleton;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::MESSAGE_RADIUS;
use crate::words::words;

use super::super::ChatView;
use super::super::tool_lines::Hover;
use super::Writer;
use super::channel_name;
use super::owner_bubble;
use super::reply_bubble;
use super::said_at;
use super::written;

const CHANNEL_ICON: f32 = 12.;

const ROOM_SKELETON: f32 = 120.;

fn head_line(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1p5()
        .h(px(18.))
        .text_xs()
        .text_color(theme.muted)
}

fn logo(theme: &Theme, icon: &'static str) -> Svg {
    svg()
        .path(icon)
        .flex_none()
        .size(px(CHANNEL_ICON))
        .text_color(theme.muted)
}

/// Which topic the lines under it come from.
pub(super) fn topic_head(theme: &Theme, name: &str) -> Div {
    head_line(theme)
        .debug_selector(|| String::from("topic-head"))
        .max_w_full()
        .child(logo(theme, BUBBLE_ICON))
        .child(
            div()
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .child(line(name.to_owned())),
        )
}

impl ChatView {
    pub(super) fn traffic(
        &self,
        theme: &Theme,
        n: usize,
        (channel, place, who, text): (&str, &str, &str, &str),
        files: &[String],
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> (Div, Option<Hover>) {
        if channel == DECISION {
            return self.decided_row(theme, n, (place, text), pen, cx);
        }
        let routine = channel == ROUTINE;
        let topic = channel == TOPIC;
        let topic_reply = topic && topics::is_reply_place(place);
        let mine = who != "dotori" && !routine && !topic_reply;
        let tagged = routine.then(|| routines::delivery(text)).flatten();
        let text = tagged.map_or(text, |(_, rest)| rest);
        let said = !text.trim().is_empty();
        let logo = |icon: &'static str| logo(theme, icon);
        let mut head = head_line(theme);
        if routine {
            head = head.child(logo(CLOCK_ICON)).child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(SharedString::from(place.to_owned())),
            );
            let sent = match tagged {
                Some((deliver, _)) => Some(deliver).filter(|deliver| *deliver != Deliver::Chat),
                None => self.sent_with(n, place),
            };
            if let Some(deliver) = sent {
                head = head.children(channel_icon(deliver.name()).map(logo)).child(
                    div()
                        .debug_selector(move || format!("also-sent-{n}"))
                        .child(SharedString::from((words().chat.also_sent)(&channel_name(
                            deliver.name(),
                        )))),
                );
            }
        } else if topic {
            let peer = self.topic_peer_name(n, place, who);
            if topic_reply {
                head = topic_head(theme, &peer);
            } else {
                head = head
                    .max_w_full()
                    .child(logo(BUBBLE_ICON))
                    .child(line(if mine {
                        (words().chat.sent_from)(&peer)
                    } else {
                        (words().chat.sent_to)(&peer)
                    }));
            }
        } else {
            head = head.max_w_full().children(channel_icon(channel).map(logo));
            let room = match self.room(channel, place) {
                Awaited::Reading if Self::is_earlier(n) => Awaited::Known(None),
                room => room,
            };
            head = match room {
                Awaited::Reading => head.child(Skeleton::words(theme, ("room", n), ROOM_SKELETON)),
                Awaited::Known(room) => {
                    let at = said_at(channel, room);
                    head.child(line(if mine {
                        (words().chat.sent_from)(&at)
                    } else {
                        (words().chat.sent_to)(&at)
                    }))
                }
            };
        }
        let bubble = if mine {
            hug(
                ("traffic", n),
                text,
                Edge::End,
                owner_bubble(theme, text, pen),
            )
            .max_w(relative(0.8))
            .into_any_element()
        } else {
            reply_bubble(
                ("traffic", n),
                text,
                div()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .px_3p5()
                    .py_2()
                    .rounded(px(MESSAGE_RADIUS))
                    .card(theme)
                    .child(written(text, Writer::Dotori, theme, pen)),
            )
        };
        let body = div()
            .flex()
            .flex_col()
            .gap_1()
            .when(mine, |traffic| traffic.items_end())
            .child(head)
            .when(said, |traffic| traffic.child(bubble))
            .when(!files.is_empty(), |traffic| {
                let (edge, most) = match mine {
                    true => (Edge::End, 0.8),
                    false => (Edge::Start, 1.),
                };
                traffic.child(
                    self.sent_chips(theme, n, files, Size::Small, edge, cx)
                        .max_w(relative(most)),
                )
            });
        let hover = Hover {
            copy: Some(text.to_owned()),
            edge: if mine { Edge::End } else { Edge::Start },
        };
        (body, Some(hover))
    }

    pub(in crate::window::chat) fn room(
        &self,
        channel: &str,
        place: &str,
    ) -> Awaited<Option<&RoomName>> {
        match self.rooms.get(&(channel.to_owned(), place.to_owned())) {
            Some(room) => Awaited::Known(room.as_ref()),
            None => Awaited::Reading,
        }
    }

    fn topic_peer_name(&self, n: usize, place: &str, who: &str) -> String {
        if let Some(parsed) = TopicPlace::parse(place) {
            match parsed.peer() {
                None => return identity::name(),
                Some(id) => {
                    if let Some(found) = self.topics.iter().find(|topic| topic.id == id) {
                        return found.name.clone();
                    }
                }
            }
        }
        if who != "dotori"
            && let Some(label) = topics::sender_label(who)
        {
            return label.to_owned();
        }
        if let Some(label) = self.lines_over(n).iter().rev().find_map(|line| match line {
            ToWindow::Traffic {
                channel,
                place: other,
                who,
                ..
            } if channel == TOPIC && other == place && who != "dotori" => {
                topics::sender_label(who).map(str::to_owned)
            }
            _ => None,
        }) {
            return label;
        }
        String::from(words().chat.side_topics)
    }

    fn sent_with(&self, n: usize, place: &str) -> Option<Deliver> {
        self.lines_over(n)
            .iter()
            .rev()
            .find_map(|line| match line {
                ToWindow::Traffic {
                    channel,
                    place: ran,
                    who,
                    text,
                    ..
                } if channel == ROUTINE && ran == place && who != "dotori" => {
                    Some(routines::delivered_to(text))
                }
                _ => None,
            })?
    }
}
