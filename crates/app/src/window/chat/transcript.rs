//! The conversation itself: each row, its time and channel, the line of a message, and the
//! traffic heard on other channels.

use std::time::Instant;

use dotori_connectors::channel::DECISION;
use dotori_link::form;
use dotori_link::room::RoomName;
use dotori_link::room::Thread;
use dotori_link::window::ToWindow;
use dotori_mcp::browser::OWNER_TOOLS;
use dotori_mcp::card::Shown;
use gpui::AnimationExt;
use gpui::AnyElement;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;
use gpui::svg;

use crate::routines;
use crate::routines::Deliver;
use crate::routines::ROUTINE;
use crate::window::feed::Item;
use crate::window::focus::TabStopExt;
use crate::window::hug::Edge;
use crate::window::hug::hug;
use crate::window::icons::CLOCK_ICON;
use crate::window::icons::channel_icon;
use crate::window::line::line;
use crate::window::motion::HOVER;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::motion::RISE;
use crate::window::parts::copy_button;
use crate::window::parts::lock;
use crate::window::parts::outcome;
use crate::window::parts::prose;
use crate::window::parts::prose_in;
use crate::window::reply;
use crate::window::rich::REPLY_PAD;
use crate::window::rich::rich;
use crate::window::select::Pen;
use crate::window::skeleton::Awaited;
use crate::window::skeleton::Skeleton;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::when::Mark;
use crate::words::words;

use super::BOTTOM_GAP;
use super::ChatView;
use super::EDGE;
use super::HEAD;
use super::META_BUTTON;
use super::META_TOP;
use super::TURN_SPACE;
use super::WORKING_ROW;
use super::came;
use super::entering;
use super::form_card;
use super::tool_lines::Hover;
use super::tool_lines::decided_row;
use super::tool_lines::failure_line;

const CHANNEL_ICON: f32 = 12.;
const ROOM_SKELETON: f32 = 120.;
const META_ICON: f32 = 14.;

fn owner_bubble(theme: &Theme, text: &str, pen: &Pen) -> Div {
    pen.mark_with(theme.on_primary_selection().into());
    div()
        .px_3p5()
        .py_2()
        .rounded_2xl()
        .bg(theme.primary)
        .text_color(theme.on_primary())
        .child(written(text, Writer::Person, theme, pen))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Writer {
    /// dotori, which writes its light Markdown wherever its words go.
    Dotori,
    /// The owner or someone in a channel, whose words show as typed.
    Person,
}

fn written(text: &str, writer: Writer, theme: &Theme, pen: &Pen) -> Div {
    match writer {
        Writer::Dotori => rich(text, theme, pen),
        Writer::Person => prose_in(text, Some(pen)),
    }
}

fn turn(body: impl IntoElement, meta: Option<AnyElement>, edge: Edge) -> Div {
    div().w_full().flex().flex_col().child(body).child(
        div()
            .flex()
            .h(px(TURN_SPACE))
            .pt(px(META_TOP))
            .items_start()
            .when(edge == Edge::End, Styled::justify_end)
            .children(meta),
    )
}

fn day_line(theme: &Theme, day: &str) -> impl IntoElement {
    turn(
        div()
            .flex()
            .justify_center()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(theme.muted)
            .font_weight(FontWeight::MEDIUM)
            .child(SharedString::from(day.to_owned())),
        None,
        Edge::Start,
    )
}

fn channel_name(channel: &str) -> String {
    match channel {
        "slack" => String::from("Slack"),
        "telegram" => String::from("Telegram"),
        "discord" => String::from("Discord"),
        "routine" => String::from(words().chat.routine_channel),
        "decision" => String::from(words().chat.decision_channel),
        other => other.to_owned(),
    }
}

fn said_at(channel: &str, room: Option<&RoomName>) -> String {
    let app = channel_name(channel);
    let (group, name, thread) = match room {
        None => return app,
        Some(RoomName::Direct) => return (words().chat.direct)(&app),
        Some(RoomName::Shared {
            group,
            name,
            thread,
        }) => (group, name, thread),
    };
    let room = [Some(&app), group.as_ref(), Some(name)]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" ");
    match thread {
        Some(Thread::Titled { title }) => format!("{room} › {title}"),
        Some(Thread::Untitled) => (words().chat.thread)(&room),
        None => room,
    }
}

impl ChatView {
    pub(super) fn item(
        &mut self,
        n: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::of(window);
        match self.scroll.item(n) {
            Item::Top => div().h(px(HEAD + TURN_SPACE)),
            Item::Line(n) => div().px(px(EDGE)).children(self.row(&theme, n, window, cx)),
            Item::Card => div().px(px(EDGE)).children(
                self.browser_card(&theme, window, cx)
                    .map(|card| turn(card, None, Edge::Start)),
            ),
            Item::Bottom => div().h(px(BOTTOM_GAP
                + if self.shows_working() {
                    WORKING_ROW
                } else {
                    0.
                })),
        }
        .into_any_element()
    }

    fn row(
        &self,
        theme: &Theme,
        n: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(mark) = self.marks.get(n) else {
            return Vec::new();
        };
        let mut row = Vec::with_capacity(2);
        if let Some(day) = &mark.day {
            row.push(day_line(theme, day).into_any_element());
        }
        if let Some(line) = self.line(theme, n, &self.lines[n], mark, window, cx) {
            let line = match self.entered.get(&n) {
                Some(at) => entering(div().child(line), MESSAGE_ENTER.at(at.elapsed())),
                None => div().child(line),
            };
            row.push(line.into_any_element());
        }
        row
    }

    fn meta(
        &self,
        theme: &Theme,
        n: usize,
        text: Option<&str>,
        mark: &Mark,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let copied = self.copied == Some(n);
        let shown = copied || self.hovered == Some(n);
        if !shown && !self.leaving.contains_key(&n) {
            return None;
        }
        let turned = self.turned == Some(n);
        let copy = text.map(str::to_owned).map(|text| {
            div().ml(px(-(META_BUTTON - META_ICON) / 2.)).child(
                copy_button(
                    theme,
                    format!("copy-{n}"),
                    copied,
                    turned,
                    META_BUTTON,
                    META_ICON,
                )
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    view.copy(n, text.clone(), cx);
                })),
            )
        });
        let time = mark.time.clone().map(|time| {
            div()
                .debug_selector(move || format!("time-{n}"))
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(theme.muted)
                .child(time)
        });
        let row = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .children(copy)
            .children(time);
        Some(if shown {
            row.with_animation(("meta", n), HOVER.animation(), |meta, t| {
                meta.opacity(t).top(px(RISE * (1. - t)))
            })
            .into_any_element()
        } else {
            row.with_animation(("meta-leaving", n), HOVER.animation(), |meta, t| {
                meta.opacity(1. - t)
            })
            .into_any_element()
        })
    }

    pub(super) fn let_go(&mut self, n: usize, cx: &mut Context<Self>) {
        if self.copied == Some(n) || self.hovered == Some(n) {
            return;
        }
        if self.turned == Some(n) {
            self.turned = None;
        }
        let left = Instant::now();
        self.leaving.insert(n, left);
        cx.spawn(async move |view, cx| {
            cx.background_executor().timer(HOVER.duration).await;
            let _ = view.update(cx, |view, cx| {
                if view.leaving.get(&n) == Some(&left) {
                    view.leaving.remove(&n);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn line(
        &self,
        theme: &Theme,
        n: usize,
        event: &ToWindow,
        mark: &Mark,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pen = self.selection.pen(n);
        let (body, hover) = match event {
            ToWindow::BrowserAt { .. }
            | ToWindow::Named { .. }
            | ToWindow::Live
            | ToWindow::Working { .. }
            | ToWindow::Decided { .. }
            | ToWindow::Lapsed { .. }
            | ToWindow::Ran { .. }
            | ToWindow::Retried
            | ToWindow::FormClosed { .. }
            | ToWindow::Again
            | ToWindow::Reveal { .. }
            | ToWindow::Screen { .. }
            | ToWindow::ScreenDown
            | ToWindow::Notice { .. }
            | ToWindow::NoticeGone { .. }
            | ToWindow::NoticesGone
            | ToWindow::Glanced { .. }
            | ToWindow::RoutinesListed { .. }
            | ToWindow::SkillsListed { .. }
            | ToWindow::SkillShown { .. }
            | ToWindow::MemoryListed { .. }
            | ToWindow::FactShown { .. }
            | ToWindow::UsageShown { .. }
            | ToWindow::Quitting => {
                return None;
            }
            ToWindow::Form { id, .. } => {
                return self
                    .form_card(theme, *id, window, cx)
                    .map(|card| turn(card, None, Edge::Start).into_any_element());
            }
            ToWindow::ModelFailed {
                failure, detail, ..
            } => (
                if self.failure_card() == Some(n) {
                    self.failure_card_view(theme, n, (*failure, detail), &pen, cx)
                } else {
                    failure_line(theme, mark)
                },
                None,
            ),
            ToWindow::Ask {
                id, tool, input, ..
            } => (
                self.ask_card(theme, (*id, tool, input), &pen, cx),
                Some(Hover {
                    copy: match self.decided.get(id) {
                        Some(Some(true)) => self
                            .ran
                            .get(id)
                            .map(|text| came(tool, text).copied())
                            .filter(|copied| !copied.is_empty()),
                        _ => None,
                    },
                    edge: Edge::Start,
                }),
            ),
            ToWindow::Owner {
                text, files, quote, ..
            } => (
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap_2()
                    .when_some(quote.clone(), |line, quote| {
                        line.child(
                            reply::quoted(theme, format!("quoted-{n}"), &quote)
                                .max_w(relative(0.8))
                                .in_tab_order(theme)
                                .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                                    view.go_to_quoted(&quote, cx);
                                })),
                        )
                    })
                    .when(!files.is_empty(), |line| {
                        line.child(
                            self.sent_chips(theme, n, files, Edge::End, cx)
                                .max_w(relative(0.8)),
                        )
                    })
                    .when(!text.trim().is_empty(), |line| {
                        line.child(
                            hug(
                                ("owner", n),
                                text,
                                Edge::End,
                                owner_bubble(theme, text, &pen),
                            )
                            .max_w(relative(0.8)),
                        )
                    }),
                Some(Hover {
                    copy: Some(text.clone()),
                    edge: Edge::End,
                }),
            ),
            ToWindow::Reply { text, files, .. } => (
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_2()
                    .when(!text.trim().is_empty(), |line| {
                        line.child(
                            hug(
                                ("reply", n),
                                text,
                                Edge::Start,
                                div()
                                    .px(px(REPLY_PAD))
                                    .py_2p5()
                                    .rounded_2xl()
                                    .raised(theme)
                                    .child(written(text, Writer::Dotori, theme, &pen)),
                            )
                            .max_w(relative(0.85)),
                        )
                    })
                    .when(!files.is_empty(), |line| {
                        line.child(
                            self.sent_chips(theme, n, files, Edge::Start, cx)
                                .max_w(relative(0.85)),
                        )
                    }),
                Some(Hover {
                    copy: Some(text.clone()),
                    edge: Edge::Start,
                }),
            ),
            ToWindow::Traffic {
                channel,
                place,
                text,
                ..
            } if channel == DECISION && OWNER_TOOLS.contains(&place.as_str()) => {
                (self.card_result(theme, Shown::read(text)?.0), None)
            }
            ToWindow::Traffic { channel, text, .. }
                if channel == DECISION && form::Came::read(text).is_some() =>
            {
                let (came, _) = form::Came::read(text)?;
                (form_card::came_chip(theme, &came.form, &came.closed), None)
            }
            ToWindow::Traffic { channel, who, .. } if channel == ROUTINE && who != "dotori" => {
                return None;
            }
            ToWindow::Traffic {
                channel,
                place,
                who,
                text,
                ..
            } => self.traffic(theme, n, (channel, place, who, text), &pen),
        };
        let (meta, edge) = match hover {
            Some(hover) => (
                self.meta(theme, n, hover.copy.as_deref(), mark, cx),
                hover.edge,
            ),
            None => (None, Edge::Start),
        };
        Some(
            pen.seal(
                turn(
                    div()
                        .flex()
                        .flex_col()
                        .debug_selector(move || format!("body-{n}"))
                        .child(body),
                    meta,
                    edge,
                )
                .id(("line", n))
                .debug_selector(move || format!("line-{n}"))
                .when(reply::quote_of(event).is_some(), |line| {
                    line.on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                            view.open_menu(n, event.position, window, cx);
                            cx.stop_propagation();
                        }),
                    )
                })
                .on_hover(cx.listener(move |view, hovered: &bool, _, cx| {
                    if *hovered {
                        view.hovered = Some(n);
                        view.leaving.remove(&n);
                    } else if view.hovered == Some(n) {
                        view.hovered = None;
                        view.let_go(n, cx);
                    }
                    cx.notify();
                })),
            )
            .into_any_element(),
        )
    }

    fn traffic(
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
            head = match self.room(channel, place) {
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

    pub(super) fn room(&self, channel: &str, place: &str) -> Awaited<Option<&RoomName>> {
        match self.rooms.get(&(channel.to_owned(), place.to_owned())) {
            Some(room) => Awaited::Known(room.as_ref()),
            None => Awaited::Reading,
        }
    }

    fn sent_with(&self, n: usize, place: &str) -> Option<Deliver> {
        self.lines[..n].iter().rev().find_map(|line| match line {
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

    fn card_result(&self, theme: &Theme, shown: Shown) -> Div {
        let chip = |words: String| outcome(theme, lock(theme, 14.), prose(&words));
        let chat = &words().chat;
        match shown {
            Shown::Pressed {
                pressed: label,
                link: true,
                ..
            } => chip((chat.pressed)(&label)),
            Shown::Pressed {
                title,
                pressed: label,
                filled,
                codes,
                kept,
                ..
            } => {
                let said = if let Some(site) = &kept {
                    (chat.linked)(site)
                } else if filled.is_empty() {
                    (chat.pressed)(&label)
                } else if codes {
                    String::from(chat.code_entered)
                } else {
                    (chat.filled)(&title)
                };
                let unlink = kept.is_some().then(|| {
                    div()
                        .flex()
                        .justify_center()
                        .text_xs()
                        .text_color(theme.muted)
                        .child(chat.unlink_in_vault)
                });
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(chip(said))
                    .children(unlink)
            }
            Shown::Closed { lapsed: false, .. } => chip(String::from(chat.chose_later)),
            Shown::Closed { title, .. } => chip((chat.lapsed)(&title)),
            Shown::LoggedIn { site } => chip((chat.logged_in_with_kept)(&site)),
            Shown::Declined { site } => chip((chat.login_declined)(&site)),
        }
    }
}

#[cfg(test)]
#[path = "transcript.test.rs"]
mod tests;
