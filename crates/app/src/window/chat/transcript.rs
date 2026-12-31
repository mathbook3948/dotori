//! The conversation itself: each row, its time and channel, the line of a message, and the
//! traffic heard on other channels.

use std::borrow::Cow;

use dotori_connectors::channel::DECISION;
use dotori_link::form;
use dotori_link::quote::QuoteForm;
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
use gpui::ElementId;
use gpui::FontWeight;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;
use gpui::rems;

use crate::routines;
use crate::routines::ROUTINE;
use crate::when::Mark;
use crate::window::attach::Size;
use crate::window::feed::Item;
use crate::window::focus::TabStopExt;
use crate::window::hug::Edge;
use crate::window::hug::hug;
use crate::window::motion::HOVER;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::motion::RISE;
use crate::window::parts::copy_button;
use crate::window::parts::lock;
use crate::window::parts::outcome;
use crate::window::parts::prose;
use crate::window::reply;
use crate::window::rich::REPLY_PAD;
use crate::window::rich::is_one_line;
use crate::window::rich::rich;
use crate::window::rich::typed;
use crate::window::select::Pen;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::MESSAGE_RADIUS;
use crate::window::tokens::QUOTE_LEAST;
use crate::window::tokens::SMALL_BUTTON_ICON;
use crate::window::tokens::SMALL_BUTTON_SIDE;
use crate::window::topped::Widest;
use crate::window::topped::topped;
use crate::worded::outcome::came;
use crate::words::words;

use super::BOTTOM_GAP;
use super::ChatView;
use super::EDGE;
use super::HEAD;
use super::META_TOP;
use super::TURN_SPACE;
use super::WORKING_ROW;
use super::entering;
use super::form_card;
use super::tool_lines::Hover;
use super::tool_lines::failure_line;
use crate::window::motion::now;

fn owner_bubble(theme: &Theme, text: &str, pen: &Pen) -> Div {
    pen.mark_with(theme.owner_selection().into());
    div()
        .px_3p5()
        .py_2()
        .rounded(px(MESSAGE_RADIUS))
        .bg(theme.owner)
        .text_color(theme.on_owner)
        .child(written(text, Writer::Person, theme, pen))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Writer {
    /// dotori, which writes its light Markdown wherever its words go.
    Dotori,
    /// The owner or someone in a channel, whose words show as typed, on the owner's fill.
    Person,
}

fn written(text: &str, writer: Writer, theme: &Theme, pen: &Pen) -> Div {
    match writer {
        Writer::Dotori => rich(text, theme, pen),
        Writer::Person => typed(text, theme, pen),
    }
}

fn reply_bubble(id: impl Into<ElementId>, text: &str, bubble: Div) -> AnyElement {
    if is_one_line(text) {
        hug(id, text, Edge::Start, bubble)
            .filling_once_wrapped()
            .into_any_element()
    } else {
        bubble.id(id).w_full().into_any_element()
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

fn before_card(line: &ToWindow) -> Cow<'_, ToWindow> {
    let ToWindow::Traffic {
        text, files, at, ..
    } = line
    else {
        return Cow::Borrowed(line);
    };
    let said = routines::delivery(text).map_or(text.as_str(), |(_, said)| said);
    Cow::Owned(ToWindow::Reply {
        text: said.to_owned(),
        files: files.clone(),
        at: *at,
        before_card: true,
    })
}

fn under(head: Option<Div>, body: impl IntoElement) -> Div {
    div().flex().flex_col().gap_1().children(head).child(body)
}

impl ChatView {
    fn failure_stands(&self, n: usize, topic: Option<&String>) -> bool {
        match topic {
            Some(topic) => self.failed_elsewhere.get(topic) == Some(&n),
            None => self.failure_card() == Some(n),
        }
    }

    pub(super) fn item(
        &mut self,
        n: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::of(window);
        match self.feed().item(n) {
            Item::Top => div().h(px(HEAD + TURN_SPACE)),
            Item::Line(n) => {
                let n = self.first_line() + n;
                div().px(px(EDGE)).children(self.row(&theme, n, window, cx))
            }
            Item::Card => div().px(px(EDGE)).children(
                self.browser_card(&theme, window, cx)
                    .map(|card| turn(card, None, Edge::Start)),
            ),
            Item::Bottom => div().h(px(BOTTOM_GAP
                + if self.shows_working() && self.earlier.is_none() {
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
        let (Some(mark), Some(said)) = (self.mark_at(n), self.line_at(n)) else {
            return Vec::new();
        };
        let mut row = Vec::with_capacity(2);
        if let Some(day) = &mark.day {
            row.push(day_line(theme, day).into_any_element());
        }
        if let Some(line) = self.line(theme, n, said, mark, window, cx) {
            let line = match self.entered.get(&n) {
                Some(at) => entering(
                    div().child(line),
                    MESSAGE_ENTER.at(now(cx).saturating_duration_since(*at)),
                ),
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
            div()
                .ml(px(-(SMALL_BUTTON_SIDE - SMALL_BUTTON_ICON) / 2.))
                .child(
                    copy_button(
                        theme,
                        format!("copy-{n}"),
                        copied,
                        turned,
                        SMALL_BUTTON_SIDE,
                        SMALL_BUTTON_ICON,
                        theme.bubble,
                    )
                    .in_tab_order(theme)
                    .on_click(cx.listener(
                        move |view, _: &ClickEvent, _, cx| {
                            view.copy(n, text.clone(), cx);
                        },
                    )),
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
        let left = now(cx);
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
        shown: &ToWindow,
        mark: &Mark,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pen = self.selection.pen(n);
        let (from, event) = match shown {
            ToWindow::From { topic, name, line } => (Some((topic, name)), before_card(line)),
            line => (None, Cow::Borrowed(line)),
        };
        let head = from
            .filter(|(topic, _)| {
                !matches!(
                    self.lines_over(n).last(),
                    Some(ToWindow::From { topic: over, .. }) if over == *topic
                )
            })
            .map(|(_, name)| traffic::topic_head(theme, name));
        let (body, hover) = match event.as_ref() {
            ToWindow::From { .. } => return None,
            ToWindow::BrowserAt { .. }
            | ToWindow::Named { .. }
            | ToWindow::Live { .. }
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
            | ToWindow::Found { .. }
            | ToWindow::PastShown { .. }
            | ToWindow::RoutinesListed { .. }
            | ToWindow::SkillsListed { .. }
            | ToWindow::SiteIcons { .. }
            | ToWindow::SkillShown { .. }
            | ToWindow::MemoryListed { .. }
            | ToWindow::FactShown { .. }
            | ToWindow::UsageShown { .. }
            | ToWindow::Kept { .. }
            | ToWindow::Taken { .. }
            | ToWindow::SoughtFile { .. }
            | ToWindow::FilePiece { .. }
            | ToWindow::SettingsShown { .. }
            | ToWindow::VaultListed { .. }
            | ToWindow::ConnectorsListed { .. }
            | ToWindow::Unanswered { .. }
            | ToWindow::Persona { .. }
            | ToWindow::Pcs { .. }
            | ToWindow::JobNow { .. }
            | ToWindow::JobStopFailed { .. }
            | ToWindow::Topics { .. }
            | ToWindow::Topic { .. }
            | ToWindow::Quitting => {
                return None;
            }
            ToWindow::Job {
                id,
                title,
                brief,
                ended,
                ran,
                ..
            } => (
                self.job_card(theme, (id, title, brief, *ended, ran.as_ref()), &pen, cx)
                    .into_element(),
                None,
            ),
            ToWindow::Form { id, .. } => {
                return self
                    .form_card(theme, *id, window, cx)
                    .map(|card| turn(under(head, card), None, Edge::Start).into_any_element());
            }
            ToWindow::ModelFailed {
                failure, detail, ..
            } => (
                if self.failure_stands(n, from.map(|(topic, _)| topic)) {
                    let topic = from.map(|(topic, _)| topic).or(self.topic.as_ref());
                    self.failure_card_view(
                        theme,
                        n,
                        (*failure, detail),
                        topic.map(String::as_str),
                        &pen,
                        cx,
                    )
                    .into_element()
                } else {
                    failure_line(theme, mark)
                },
                None,
            ),
            ToWindow::Ask {
                id,
                tool,
                input,
                face,
                ..
            } => (
                self.ask_card(
                    theme,
                    n,
                    (*id, tool, input),
                    face.as_ref().and_then(|face| face.pc.as_deref()),
                    &pen,
                    cx,
                )
                .into_element(),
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
                self.owner_said(theme, n, (text, files, quote.as_ref()), &pen, cx),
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
                        line.child(reply_bubble(
                            ("reply", n),
                            text,
                            div()
                                .px(px(REPLY_PAD))
                                .py_2p5()
                                .rounded(px(MESSAGE_RADIUS))
                                .raised(theme)
                                .child(written(text, Writer::Dotori, theme, &pen)),
                        ))
                    })
                    .when(!files.is_empty(), |line| {
                        line.child(
                            self.sent_chips(theme, n, files, Size::Large, Edge::Start, cx)
                                .max_w_full(),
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
                ..
            } if channel == crate::topics::TOPIC
                && crate::topics::is_reply_place(place)
                && who != "dotori" =>
            {
                return None;
            }
            ToWindow::Traffic {
                channel,
                place,
                who,
                text,
                files,
                ..
            } => self.traffic(theme, n, (channel, place, who, text), files, &pen, cx),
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
                        .child(under(head, body)),
                    meta,
                    edge,
                )
                .id(("line", n))
                .debug_selector(move || format!("line-{n}"))
                .when(reply::quote_of(shown).is_some(), |line| {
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

    fn owner_said(
        &self,
        theme: &Theme,
        n: usize,
        (text, files, quote): (&str, &[String], Option<&QuoteForm>),
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> Div {
        let widest = Widest::default();
        let said = div()
            .flex()
            .flex_col()
            .items_end()
            .gap_2()
            .when(!files.is_empty(), |line| {
                line.child(
                    self.sent_chips(theme, n, files, Size::Small, Edge::End, cx)
                        .telling(&widest)
                        .max_w(relative(0.8)),
                )
            })
            .when(!text.trim().is_empty(), |line| {
                line.child(
                    hug(
                        ("owner", n),
                        text,
                        Edge::End,
                        owner_bubble(theme, text, pen).debug_selector(move || format!("owner-{n}")),
                    )
                    .at_least(px(if quote.is_some() { QUOTE_LEAST } else { 0. }))
                    .telling(&widest)
                    .max_w(relative(0.8)),
                )
            });
        let Some(quote) = quote.cloned() else {
            return said;
        };
        let quoted = reply::quoted(theme, format!("quoted-{n}"), &quote)
            .w_full()
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.go_to_quoted(&quote, cx);
            }));
        div().child(topped(quoted, rems(0.5), px(QUOTE_LEAST), &widest, said))
    }

    fn card_result(&self, theme: &Theme, shown: Shown) -> Div {
        let chip = |words: String| outcome(theme, lock(theme, 14.), prose(&words)).into_element();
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
                first,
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
                let unlink = first.then(|| {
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

mod traffic;

#[cfg(test)]
#[path = "transcript.test.rs"]
mod tests;
