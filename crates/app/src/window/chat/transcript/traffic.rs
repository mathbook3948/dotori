use dotori_connectors::channel::DECISION;
use dotori_link::room::RoomName;
use dotori_link::window::ToWindow;
use gpui::Div;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;
use gpui::svg;

use crate::routines;
use crate::routines::Deliver;
use crate::routines::ROUTINE;
use crate::window::hug::Edge;
use crate::window::hug::hug;
use crate::window::icons::CLOCK_ICON;
use crate::window::icons::channel_icon;
use crate::window::line::line;
use crate::window::select::Pen;
use crate::window::skeleton::Awaited;
use crate::window::skeleton::Skeleton;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::words;

use super::super::ChatView;
use super::super::tool_lines::Hover;
use super::super::tool_lines::decided_row;
use super::Writer;
use super::channel_name;
use super::owner_bubble;
use super::said_at;
use super::written;

const CHANNEL_ICON: f32 = 12.;

const ROOM_SKELETON: f32 = 120.;

impl ChatView {
    pub(super) fn traffic(
        &self,
        theme: &Theme,
        n: usize,
        (channel, place, who, text): (&str, &str, &str, &str),
        pen: &Pen,
    ) -> (Div, Option<Hover>) {
        if channel == DECISION {
            return decided_row(theme, (place, text), pen);
        }
        let routine = channel == ROUTINE;
        let mine = who != "dotori" && !routine;
        let tagged = routine.then(|| routines::delivery(text)).flatten();
        let text = tagged.map_or(text, |(_, rest)| rest);
        let said = !text.trim().is_empty();
        let logo = |icon: &'static str| {
            svg()
                .path(icon)
                .flex_none()
                .size(px(CHANNEL_ICON))
                .text_color(theme.muted)
        };
        let mut head = div()
            .flex()
            .items_center()
            .gap_1p5()
            .h(px(18.))
            .text_xs()
            .text_color(theme.muted);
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
        } else {
            hug(
                ("traffic", n),
                text,
                Edge::Start,
                div()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .px_3p5()
                    .py_2()
                    .rounded_xl()
                    .card(theme)
                    .child(written(text, Writer::Dotori, theme, pen)),
            )
        }
        .max_w(relative(0.8));
        let body = div()
            .flex()
            .flex_col()
            .gap_1()
            .when(mine, |traffic| traffic.items_end())
            .child(head)
            .when(said, |traffic| {
                if mine {
                    traffic.child(bubble)
                } else {
                    traffic.child(div().flex().child(bubble))
                }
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
