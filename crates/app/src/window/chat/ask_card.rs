//! The cards in the conversation that ask the owner before a tool runs, and the card that says a
//! turn failed and what the owner can do about it.

use std::sync::Arc;
use std::time::Instant;

use dotori_core::llm::Failure;
use dotori_link::window::FromWindow;
use dotori_link::window::ToWindow;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::ImageSource;
use gpui::ObjectFit;
use gpui::RenderImage;
use gpui::SharedString;
use gpui::div;
use gpui::img;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use super::ChatView;
use super::ROW_ICON;
use super::entering;
use super::tool_lines::came;
use super::tool_lines::came_view;
use super::tool_lines::output_box;
use crate::asked;
use crate::asked::asked_fields;
use crate::asked::field_label;
use crate::asked::is_own;
use crate::window::attach::Thumb;
use crate::window::focus::TabStopExt;
use crate::window::identity::Particle;
use crate::window::identity::called;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::parts::CHEVRON_ICON;
use crate::window::parts::CHEVRON_UP_ICON;
use crate::window::parts::ERROR_ICON;
use crate::window::parts::MONO;
use crate::window::parts::prose_in;
use crate::window::parts::thinking;
use crate::window::select::Pen;
use crate::window::settings::Part;
use crate::window::skeleton;
use crate::window::skill_card::skill_view;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::words;

impl ChatView {
    pub(super) fn load_spots(&mut self, cx: &mut Context<Self>) {
        let from = self.spots_looked.min(self.lines.len());
        self.spots_looked = self.lines.len();
        let wanted: Vec<(u64, String)> = self.lines[from..]
            .iter()
            .filter_map(|line| match line {
                ToWindow::Ask {
                    id, tool, input, ..
                } if tool == crate::desktop::ACT_ON_DESKTOP && !self.spots.contains_key(id) => {
                    serde_json::from_str::<serde_json::Value>(input)
                        .ok()?
                        .get(crate::desktop::shown::SPOT)?
                        .as_str()
                        .map(|spot| (*id, spot.to_owned()))
                }
                _ => None,
            })
            .collect();
        for (id, spot) in wanted {
            self.spots.insert(id, Thumb::Loading);
            cx.spawn(async move |view, cx| {
                let picture = cx
                    .background_spawn(async move { spot_picture(&spot) })
                    .await;
                let _ = view.update(cx, |view, cx| {
                    view.spots
                        .insert(id, picture.map_or(Thumb::Unreadable, Thumb::Ready));
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn spot_view(&self, theme: &Theme, id: u64) -> Option<gpui::AnyElement> {
        let (width, height) = crate::desktop_spot::SHOWN;
        match self.spots.get(&id)? {
            Thumb::Ready(picture) => {
                let size = picture.size(0);
                Some(
                    img(ImageSource::Render(Arc::clone(picture)))
                        .debug_selector(move || format!("spot-{id}"))
                        .w(px(size.width.0 as f32))
                        .h(px(size.height.0 as f32))
                        .max_w_full()
                        .object_fit(ObjectFit::Contain)
                        .rounded_lg()
                        .into_any_element(),
                )
            }
            Thumb::Loading => Some(
                skeleton::breathing(
                    ("spot-loading", id),
                    div()
                        .w(px(width as f32))
                        .h(px(height as f32))
                        .max_w_full()
                        .rounded_lg()
                        .bg(theme.selection),
                )
                .into_any_element(),
            ),
            Thumb::Unreadable => None,
        }
    }

    pub(super) fn ask_card(
        &self,
        theme: &Theme,
        (id, tool, input): (u64, &str, &str),
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (server, name) = tool.split_once("__").unwrap_or(("", tool));
        let own = is_own(tool);
        let erase = tool == crate::forget::FORGET;
        let all = self.whole.contains(&id);
        let skill = asked::skill_card(tool, input);
        let (fields, cut) = asked_fields(tool, input, erase || all || skill.is_some());
        let (lead, rest): (Vec<_>, Vec<_>) = fields.into_iter().partition(|(key, _)| {
            key == dotori_connectors::tool::basic::PURPOSE
                || key == crate::forget::FACTS_SHOWN
                || key == crate::forget::COUNTED
                || key == crate::desktop::shown::ACT
        });
        let (related, rest): (Vec<_>, Vec<_>) = if erase {
            (rest, Vec::new())
        } else {
            (Vec::new(), rest)
        };
        let folds = !lead.is_empty();
        let opened = if folds {
            self.unfolded.get(&id).copied()
        } else {
            None
        };
        let clicked = self.clicked.contains(&id);
        let decided = self.decided.get(&id).copied();
        let waiting = decided.is_none();
        let fill = if waiting {
            theme.warn_soft
        } else {
            theme.surface
        };
        let offers_app = tool == crate::desktop::ACT_ON_DESKTOP
            && serde_json::from_str::<serde_json::Value>(input).is_ok_and(|input| {
                input.get(crate::desktop::OFFERS_APP) == Some(&serde_json::Value::Bool(true))
            });
        let button = |key: &'static str,
                      label: &'static str,
                      (ok, app_wide): (bool, bool),
                      cx: &mut Context<Self>| {
            div()
                .id(SharedString::from(format!("{key}-{id}")))
                .debug_selector(|| format!("{key}-{id}"))
                .flex_none()
                .px_4()
                .py_1p5()
                .rounded_md()
                .cursor_pointer()
                .when(ok && !app_wide, |button| {
                    button
                        .main_button(theme)
                        .font_weight(FontWeight::SEMIBOLD)
                        .hover(|button| button.opacity(0.9))
                })
                .when(!ok || app_wide, |button| {
                    button
                        .bg(theme.surface)
                        .text_color(theme.text)
                        .font_weight(FontWeight::MEDIUM)
                        .hover(|button| button.bg(theme.bubble))
                })
                .child(label)
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    if view.clicked.insert(id) {
                        let _ = view.say.send(FromWindow::Decide { id, ok, app_wide });
                    }
                    cx.notify();
                }))
        };
        let pill = |ink, soft, words: &'static str| {
            div().flex().child(
                div()
                    .px_2p5()
                    .py_0p5()
                    .rounded_full()
                    .bg(soft)
                    .text_color(ink)
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .child(words),
            )
        };
        let count: usize = related.iter().map(|(_, value)| value.lines().count()).sum();
        let toggle = (folds && count > 0).then(|| {
            div().flex().child(
                div()
                    .id(SharedString::from(format!("details-{id}")))
                    .debug_selector(move || format!("details-{id}"))
                    .flex()
                    .items_center()
                    .gap_1()
                    .ml(px(-6.))
                    .px_1p5()
                    .py_0p5()
                    .rounded_md()
                    .text_xs()
                    .text_color(theme.muted)
                    .cursor_pointer()
                    .hover(|more| more.bg(theme.selection))
                    .child((words().chat.related_records)(count))
                    .child(
                        svg()
                            .path(if opened.is_some() {
                                CHEVRON_UP_ICON
                            } else {
                                CHEVRON_ICON
                            })
                            .flex_none()
                            .size(px(12.))
                            .text_color(theme.muted),
                    )
                    .in_tab_order(theme)
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        if view.unfolded.remove(&id).is_none() {
                            view.unfolded.insert(id, Instant::now());
                        }
                        cx.notify();
                    })),
            )
        });
        let footer = match (decided, self.ran.get(&id)) {
            (Some(Some(true)), Some(text)) => {
                let came = came_view(theme, came(tool, text), pen);
                if came.is_empty() {
                    None
                } else {
                    Some(div().flex().flex_col().gap_1p5().children(came))
                }
            }
            (Some(Some(true)), None) => {
                Some(div().child(thinking(theme.muted, ("card-working", id))))
            }
            (Some(Some(false)), _) => Some(pill(theme.muted, theme.canvas, words().chat.declined)),
            (Some(None), _) => Some(pill(theme.warn, theme.warn_soft, asked::lapsed())),
            (None, _) if clicked => Some(div().child(thinking(theme.muted, ("card-working", id)))),
            (None, _) => Some(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().children(toggle))
                    .child(button("decline", words().chat.decline, (false, false), cx))
                    .when(offers_app, |row| {
                        row.child(button(
                            "allow-app",
                            words().chat.allow_app,
                            (true, true),
                            cx,
                        ))
                    })
                    .child(button("allow", words().chat.allow, (true, false), cx)),
            ),
        };
        div().flex().child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .w_full()
                .px_4()
                .py_3()
                .rounded_xl()
                .bg(fill)
                .lifted(theme)
                .child(
                    div().flex().items_center().gap_2().child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(asked::title(tool, &called(Particle::Subject))),
                    ),
                )
                .when(!own, |card| {
                    card.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_xs()
                            .when(!server.is_empty(), |row| {
                                row.child(
                                    div()
                                        .px_1p5()
                                        .rounded_sm()
                                        .bg(theme.canvas)
                                        .text_color(theme.muted)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(SharedString::from(server.to_owned())),
                                )
                            })
                            .child(
                                div()
                                    .font_family(MONO)
                                    .text_color(theme.text)
                                    .child(SharedString::from(name.to_owned())),
                            ),
                    )
                })
                .child(if let Some(card) = &skill {
                    skill_view(theme, &self.wheels, id, card, pen)
                } else {
                    let field = |(key, value): &(String, String)| {
                        let code = matches!(key.as_str(), "command" | "content" | "old" | "new");
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted)
                                    .child(SharedString::from(field_label(key).to_owned())),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .when(code, |value| {
                                        value
                                            .font_family(MONO)
                                            .text_size(px(12.5))
                                            .line_height(px(19.))
                                    })
                                    .child(prose_in(value, Some(pen))),
                            )
                    };
                    let shown = if folds {
                        opened.map(|at| {
                            if MESSAGE_ENTER.moving(at.elapsed()) {
                                MESSAGE_ENTER.at(at.elapsed())
                            } else {
                                1.0
                            }
                        })
                    } else {
                        (count > 0).then_some(1.0)
                    };
                    let records = shown.map(|progress| {
                        let list = div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .when(folds, |list| {
                                list.pt_3().border_t_1().border_color(theme.line)
                            })
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .children(
                                related
                                    .iter()
                                    .flat_map(|(_, value)| value.lines())
                                    .take(if all { count } else { RECORDS_FIRST })
                                    .enumerate()
                                    .map(|(n, line)| {
                                        let (when, said) = record_parts(line);
                                        div()
                                            .debug_selector(move || format!("record-{id}-{n}"))
                                            .flex()
                                            .gap_2()
                                            .children(when.map(|when| {
                                                div()
                                                    .flex_none()
                                                    .font_family(MONO)
                                                    .text_xs()
                                                    .text_color(theme.muted)
                                                    .child(SharedString::from(when.to_owned()))
                                            }))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .child(prose_in(said, Some(pen))),
                                            )
                                    }),
                            )
                            .when(!all && count > RECORDS_FIRST, |list| {
                                list.child(
                                    div().flex().child(
                                        div()
                                            .id(SharedString::from(format!("more-{id}")))
                                            .debug_selector(move || format!("more-{id}"))
                                            .ml(px(-6.))
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_md()
                                            .text_xs()
                                            .text_color(theme.muted)
                                            .cursor_pointer()
                                            .hover(|more| more.bg(theme.selection))
                                            .child((words().chat.more_records)(
                                                count - RECORDS_FIRST,
                                            ))
                                            .in_tab_order(theme)
                                            .on_click(cx.listener(
                                                move |view, _: &ClickEvent, _, cx| {
                                                    view.whole.insert(id);
                                                    cx.notify();
                                                },
                                            )),
                                    ),
                                )
                            });
                        entering(list, progress)
                    });
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .children(
                            lead.iter()
                                .map(|(_, value)| div().child(prose_in(value, Some(pen)))),
                        )
                        .children(self.spot_view(theme, id))
                        .when(!rest.is_empty(), |body| {
                            body.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .children(rest.iter().map(&field)),
                            )
                        })
                        .children(records)
                        .when(cut, |body| {
                            body.child(
                                div().flex().justify_end().child(
                                    div()
                                        .id(SharedString::from(format!("whole-{id}")))
                                        .px_2()
                                        .py_0p5()
                                        .rounded_md()
                                        .text_xs()
                                        .text_color(theme.text)
                                        .cursor_pointer()
                                        .hover(|more| more.bg(theme.selection))
                                        .child(words().chat.show_whole)
                                        .in_tab_order(theme)
                                        .on_click(cx.listener(
                                            move |view, _: &ClickEvent, _, cx| {
                                                view.whole.insert(id);
                                                cx.notify();
                                            },
                                        )),
                                ),
                            )
                        })
                })
                .children(footer),
        )
    }

    pub(super) fn failure_card_view(
        &self,
        theme: &Theme,
        n: usize,
        (failure, detail): (Failure, &str),
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> Div {
        let chat = &words().chat;
        let (main, quiet) = remedies(failure);
        let button = |remedy: Remedy, main: bool, cx: &mut Context<Self>| {
            let (key, label) = match remedy {
                Remedy::Retry => ("failure-retry", chat.retry),
                Remedy::Settings => ("failure-settings", chat.open_settings),
            };
            div()
                .id(key)
                .debug_selector(|| key.to_owned())
                .flex_none()
                .px_4()
                .py_1p5()
                .rounded_md()
                .cursor_pointer()
                .when(main, |button| {
                    button
                        .main_button(theme)
                        .font_weight(FontWeight::SEMIBOLD)
                        .hover(|button| button.opacity(0.9))
                })
                .when(!main, |button| {
                    button
                        .bg(theme.bubble)
                        .text_color(theme.text)
                        .font_weight(FontWeight::MEDIUM)
                        .hover(|button| button.bg(theme.selection))
                })
                .child(label)
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                    match remedy {
                        Remedy::Retry => {
                            let _ = view.say.send(FromWindow::Retry);
                        }
                        Remedy::Settings => view.open_settings(Some(Part::Model), window, cx),
                    }
                    cx.notify();
                }))
        };
        let opened = self
            .failure_open
            .and_then(|(at, since)| (at == n).then_some(since));
        let toggle = div()
            .id("failure-details")
            .debug_selector(|| String::from("failure-details"))
            .flex()
            .items_center()
            .gap_1()
            .mr(px(-6.))
            .px_1p5()
            .py_0p5()
            .rounded_md()
            .text_xs()
            .text_color(theme.muted)
            .cursor_pointer()
            .hover(|more| more.bg(theme.selection))
            .child(chat.details)
            .child(
                svg()
                    .path(if opened.is_some() {
                        CHEVRON_UP_ICON
                    } else {
                        CHEVRON_ICON
                    })
                    .flex_none()
                    .size(px(12.))
                    .text_color(theme.muted),
            )
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.failure_open = match view.failure_open {
                    Some((at, _)) if at == n => None,
                    _ => Some((n, Instant::now())),
                };
                cx.notify();
            }));
        let raw = opened.map(|at| {
            let progress = if MESSAGE_ENTER.moving(at.elapsed()) {
                MESSAGE_ENTER.at(at.elapsed())
            } else {
                1.0
            };
            entering(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.line)
                    .child(output_box(theme.canvas, detail, pen)),
                progress,
            )
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .py_3()
            .rounded_xl()
            .bg(theme.danger_soft)
            .lifted(theme)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        svg()
                            .path(ERROR_ICON)
                            .flex_none()
                            .size(px(ROW_ICON))
                            .text_color(theme.danger),
                    )
                    .child(chat.no_answer),
            )
            .child(div().child((chat.failure_reason)(failure)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(button(main, true, cx))
                    .children(quiet.map(|remedy| button(remedy, false, cx)))
                    .child(div().flex_1())
                    .child(toggle),
            )
            .children(raw)
    }
}

fn remedies(failure: Failure) -> (Remedy, Option<Remedy>) {
    match failure {
        Failure::Key => (Remedy::Settings, None),
        Failure::Missing => (Remedy::Retry, Some(Remedy::Settings)),
        Failure::Busy | Failure::Unreachable | Failure::Unfinished | Failure::Other => {
            (Remedy::Retry, None)
        }
    }
}

#[derive(Clone, Copy)]
enum Remedy {
    Retry,
    Settings,
}

const RECORDS_FIRST: usize = 5;

fn spot_picture(encoded: &str) -> Option<Arc<RenderImage>> {
    let mut part = crate::desktop_spot::unmarked(encoded)?;
    for pixel in part.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(part)])))
}

fn record_parts(line: &str) -> (Option<&str>, &str) {
    let stamp = line.get(..16).filter(|stamp| {
        stamp.bytes().enumerate().all(|(n, byte)| match n {
            4 | 7 => byte == b'-',
            10 => byte == b' ',
            13 => byte == b':',
            _ => byte.is_ascii_digit(),
        })
    });
    match stamp {
        Some(stamp) => (Some(stamp), line[16..].trim_start()),
        None => (None, line),
    }
}
