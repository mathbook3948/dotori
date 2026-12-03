//! The memory part of the settings: the facts dotori remembers, the records they rest on, and
//! the facts they replaced. A fact opens where it sits, and erasing it asks the chat for the
//! owner's OK. Nothing here writes the graph.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use dotori_memory::Evidence;
use dotori_memory::FactDetail;
use dotori_memory::FoundFact;
use dotori_memory::Memory;
use dotori_memory::MemoryConfig;
use dotori_memory::MemoryOverview;
use dotori_memory::RelatedEntity;
use gpui::AnimationExt;
use gpui::AnyElement;
use gpui::App;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::MouseButton;
use gpui::PathBuilder;
use gpui::Rgba;
use gpui::SharedString;
use gpui::Task;
use gpui::Window;
use gpui::canvas;
use gpui::div;
use gpui::point;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::home::Home;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::parts::CHEVRON_ICON;
use crate::window::parts::CHEVRON_UP_ICON;
use crate::window::parts::SEARCH_ICON;
use crate::window::parts::TRASH_ICON;
use crate::window::parts::prose;
use crate::window::settings::FIELD_RADIUS;
use crate::window::surface::SurfaceExt;
use crate::window::surface::framed;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::words::words;

const LIST: u64 = 60;
const SEARCH: u64 = 60;
const REFRESH: Duration = Duration::from_secs(3);

/// Asks the settings window to offer the chosen fact for erasing in the chat.
pub(crate) struct ForgetFact(pub(crate) String);

impl gpui::EventEmitter<ForgetFact> for MemoryView {}

/// The memory part. It reads the graph in the window, beside the daemon that writes it, and
/// loads off the drawing thread. One fact opens in place, so the part reads like the rest of the
/// settings instead of a screen of its own.
pub(crate) struct MemoryView {
    memory: Arc<Memory>,
    can_forget: bool,
    overview: Option<MemoryOverview>,
    facts: Vec<FoundFact>,
    chosen: Option<String>,
    detail: Option<FactDetail>,
    query: Entity<TextInput>,
    searching: bool,
    loading: bool,
    failed: Option<SharedString>,
    load_seq: usize,
    detail_seq: usize,
    detail_height: Rc<Cell<f32>>,
    expanded_seq: usize,
    closing: Option<String>,
    close_task: Option<Task<()>>,
    shown: bool,
    expand_first: bool,
    _refresh: Task<()>,
}

impl MemoryView {
    pub(crate) fn new(home: Home, can_forget: bool, cx: &mut Context<Self>) -> Self {
        let memory = Memory::read_only(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: true,
        });
        let query = cx.new(|cx| TextInput::new(words().memory.search, cx));
        #[cfg(debug_assertions)]
        let expand_first = std::env::var_os("DOTORI_OPEN_MEMORY")
            .is_some_and(|asked| asked.to_string_lossy() == "first");
        #[cfg(not(debug_assertions))]
        let expand_first = false;
        let refresh = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(REFRESH).await;
                let keep = view.update(cx, |view, cx| {
                    if view.shown && !view.loading && view.closing.is_none() {
                        view.reload(cx);
                    }
                });
                if keep.is_err() {
                    return;
                }
            }
        });
        let mut view = Self {
            memory,
            can_forget,
            overview: None,
            facts: Vec::new(),
            chosen: None,
            detail: None,
            query,
            searching: false,
            loading: false,
            failed: None,
            load_seq: 0,
            detail_seq: 0,
            detail_height: Rc::new(Cell::new(0.)),
            expanded_seq: 0,
            closing: None,
            close_task: None,
            shown: true,
            expand_first,
            _refresh: refresh,
        };
        view.reload(cx);
        view
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.closing = None;
        self.close_task = None;
        self.load_seq += 1;
        let seq = self.load_seq;
        let memory = Arc::clone(&self.memory);
        let chosen = self.chosen.clone();
        let query = self.query.read(cx).text().trim().to_owned();
        let searching = !query.is_empty();
        self.searching = searching;
        self.loading = true;
        self.failed = None;
        cx.spawn(async move |view, cx| {
            let loaded = cx
                .background_spawn(async move {
                    let overview = memory.overview();
                    let facts = if searching {
                        memory
                            .search_facts_by_words(&query, SEARCH)
                            .map(|found| found.facts)
                    } else {
                        memory.latest_facts(LIST)
                    };
                    (overview, facts)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.load_seq != seq {
                    return;
                }
                view.loading = false;
                match loaded {
                    (Ok(overview), Ok(facts)) => {
                        view.overview = Some(overview);
                        let kept = chosen.filter(|id| facts.iter().any(|fact| &fact.id == id));
                        view.chosen = kept;
                        view.facts = facts;
                        if view.expand_first {
                            view.expand_first = false;
                            if view.chosen.is_none() {
                                view.chosen = view.facts.first().map(|fact| fact.id.clone());
                            }
                        }
                        if view.chosen.is_none() {
                            view.detail = None;
                        }
                        if let Some(id) = view.chosen.clone() {
                            view.load_detail(id, cx);
                        }
                    }
                    (Err(error), _) | (_, Err(error)) => {
                        eprintln!("dotori: memory view: {error}");
                        view.failed = Some(SharedString::from(words().memory.failed));
                        view.facts.clear();
                        view.chosen = None;
                        view.detail = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose(&mut self, id: String, cx: &mut Context<Self>) {
        if self.chosen.as_deref() == Some(id.as_str()) {
            if self.closing.is_none() {
                self.close(cx);
            }
            return;
        }
        self.closing = None;
        self.close_task = None;
        self.expanded_seq += 1;
        self.detail_height.set(0.);
        self.chosen = Some(id.clone());
        self.failed = None;
        self.load_detail(id, cx);
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.chosen.is_none() {
            return;
        }
        self.expanded_seq += 1;
        self.closing = self.chosen.clone();
        let wait = MESSAGE_ENTER.duration;
        self.close_task = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(wait).await;
            let _ = view.update(cx, |view, cx| {
                view.chosen = None;
                view.detail = None;
                view.closing = None;
                view.detail_height.set(0.);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn load_detail(&mut self, id: String, cx: &mut Context<Self>) {
        self.detail_seq += 1;
        let seq = self.detail_seq;
        let memory = Arc::clone(&self.memory);
        let wanted = id.clone();
        cx.spawn(async move |view, cx| {
            let loaded = cx
                .background_spawn(async move { memory.fact_detail(&wanted) })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.detail_seq != seq || view.chosen.as_deref() != Some(id.as_str()) {
                    return;
                }
                match loaded {
                    Ok(Some(detail)) => view.detail = Some(detail),
                    Ok(None) => {
                        view.failed = Some(SharedString::from(words().memory.no_match));
                        view.chosen = None;
                        view.detail = None;
                    }
                    Err(error) => {
                        eprintln!("dotori: memory detail: {error}");
                        view.failed = Some(SharedString::from(words().memory.failed));
                        view.detail = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
    }

    pub(crate) fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        if shown && !self.loading {
            self.reload(cx);
        }
    }

    fn fact_row(
        &self,
        theme: &Theme,
        fact: &FoundFact,
        budget: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = fact.id.clone();
        let chosen = self.chosen.as_deref() == Some(fact.id.as_str());
        let header = div()
            .id(SharedString::from(format!("memory-fact-head-{}", fact.id)))
            .debug_selector({
                let id = fact.id.clone();
                move || format!("memory-fact-head-{id}")
            })
            .flex()
            .items_start()
            .gap_3()
            .px_3()
            .py_3()
            .cursor_pointer()
            .when(!chosen, |row| {
                row.hover(|row| row.bg(theme.bubble).rounded_lg())
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(15.))
                    .line_height(px(24.))
                    .truncate()
                    .when(chosen, |text| text.font_weight(FontWeight::MEDIUM))
                    .child(SharedString::from(one_line(&fact.text, budget))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(self.can_forget, |right| {
                        let id = fact.id.clone();
                        let selector = format!("memory-forget-{}", fact.id);
                        right.child(
                            div()
                                .id(SharedString::from(selector.clone()))
                                .debug_selector(move || selector.clone())
                                .size(px(24.))
                                .rounded_md()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|button| button.bg(theme.canvas))
                                .child(svg().path(TRASH_ICON).size(px(14.)).text_color(theme.muted))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(ForgetFact(id.clone()));
                                })),
                        )
                    })
                    .child(
                        svg()
                            .path(if chosen {
                                CHEVRON_UP_ICON
                            } else {
                                CHEVRON_ICON
                            })
                            .size(px(14.))
                            .text_color(if chosen { theme.text } else { theme.muted }),
                    ),
            )
            .on_click(cx.listener(move |view, _, _, cx| view.choose(id.clone(), cx)));
        div()
            .id(SharedString::from(format!("memory-fact-{}", fact.id)))
            .debug_selector({
                let id = fact.id.clone();
                move || format!("memory-fact-{id}")
            })
            .flex()
            .flex_col()
            .rounded_lg()
            .when(chosen, |row| row.bg(theme.bubble))
            .child(header)
            .when(chosen, |row| row.child(self.expanded(theme, cx)))
    }

    fn expanded(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let said = &words().memory;
        let Some(detail) = &self.detail else {
            let notice = if self.failed.is_some() {
                said.failed
            } else {
                said.loading
            };
            return div()
                .px_3()
                .pb_3()
                .text_xs()
                .text_color(if self.failed.is_some() {
                    theme.danger
                } else {
                    theme.muted
                })
                .child(notice)
                .into_any_element();
        };
        let mut content = div()
            .flex()
            .flex_col()
            .gap_4()
            .px_3()
            .pb_4()
            .child(div().h(px(1.)).bg(theme.line));
        for record in &detail.records {
            content = content.child(evidence_block(theme, record));
        }
        if !detail.related.is_empty() {
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(said.related),
                    )
                    .child(
                        div().flex().justify_center().child(
                            div()
                                .w_full()
                                .max_w(px(440.))
                                .child(relation_star(theme, &detail.related)),
                        ),
                    ),
            );
        }
        if let Some(previous) = &detail.previous {
            content = content.child(related_row(theme, said.previous, previous, cx));
        }
        if let Some(next) = &detail.next {
            content = content.child(related_row(theme, said.next, next, cx));
        }
        let measured = self.detail_height.get();
        let seq = self.expanded_seq;
        let closing = self.closing.is_some();
        let height = self.detail_height.clone();
        let body = div().relative().flex_none().child(content).child(
            canvas(
                move |bounds, window, _| {
                    let seen: f32 = bounds.size.height.into();
                    if (height.get() - seen).abs() > 0.5 {
                        height.set(seen);
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );
        let body = if cfg!(test) {
            div().overflow_hidden().child(body)
        } else {
            div().h(px(0.)).overflow_hidden().child(body)
        };
        let sized = move |body: Div, t: f32| {
            if cfg!(test) {
                body
            } else {
                body.h(px(measured * t)).opacity(t)
            }
        };
        let body = if closing {
            body.with_animation(
                ("memory-close", seq),
                MESSAGE_ENTER.animation(),
                move |body, t| sized(body, 1. - t),
            )
        } else {
            body.with_animation(("memory-open", seq), MESSAGE_ENTER.animation(), sized)
        };
        body.into_any_element()
    }
}

impl Render for MemoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let said = &words().memory;
        let budget = one_line_budget(window);
        let mut part = div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div().flex().items_start().gap_3().child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(said.title),
                        )
                        .child(div().text_xs().text_color(theme.muted).child(said.about)),
                ),
            )
            .child(
                search_field(&theme, window, cx, &self.query)
                    .flex_1()
                    .on_action(cx.listener(|view, _: &Submit, _, cx| view.search(cx))),
            );
        if let Some(overview) = &self.overview
            && overview.records > 0
        {
            part = part.child(
                div()
                    .text_xs()
                    .text_color(theme.muted)
                    .child((said.overview)(overview.records, overview.facts)),
            );
        }
        if self.loading && self.facts.is_empty() {
            part = part.child(
                div()
                    .py_2()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(said.loading),
            );
        } else if let Some(failed) = &self.failed
            && self.facts.is_empty()
        {
            part = part.child(
                div()
                    .py_2()
                    .text_xs()
                    .text_color(theme.danger)
                    .child(prose(failed)),
            );
        } else if self.facts.is_empty() {
            part = part.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .py_2()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(if self.searching {
                        said.no_match
                    } else {
                        said.empty
                    })
                    .when(!self.searching, |empty| empty.child(said.empty_hint)),
            );
        }
        for fact in &self.facts {
            part = part.child(self.fact_row(&theme, fact, budget, cx));
        }
        part
    }
}

fn evidence_block(theme: &Theme, record: &Evidence) -> impl IntoElement {
    let mut meta = div()
        .flex()
        .gap_x(px(8.))
        .text_size(px(11.))
        .line_height(px(14.))
        .text_color(theme.muted);
    if let Some(channel) = record
        .channel
        .as_deref()
        .filter(|channel| *channel != "app")
    {
        meta = meta.child(SharedString::from(channel.to_owned()));
    }
    meta = meta.child(stamp(record.at_ms));
    div()
        .flex()
        .items_start()
        .gap_2()
        .py_1()
        .child(
            div()
                .text_size(px(20.))
                .line_height(px(20.))
                .text_color(theme.muted)
                .child("“"),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .child(prose(record.text.as_deref().unwrap_or(""))),
                )
                .child(meta),
        )
}

fn related_row(
    theme: &Theme,
    label: &'static str,
    fact: &FoundFact,
    cx: &mut Context<MemoryView>,
) -> impl IntoElement {
    let id = fact.id.clone();
    let when = match fact.valid_to_ms {
        Some(end) => format!("{} ~ {}", date(fact.valid_from_ms), date(end)),
        None => date(fact.valid_from_ms),
    };
    div()
        .id(SharedString::from(format!("memory-related-{}", fact.id)))
        .debug_selector({
            let id = fact.id.clone();
            move || format!("memory-related-{id}")
        })
        .flex()
        .flex_col()
        .gap_1()
        .px_3()
        .py_2()
        .rounded_lg()
        .bg(theme.canvas)
        .cursor_pointer()
        .hover(|row| row.bg(theme.bubble))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text)
                .child(prose(&fact.text)),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted)
                .child(SharedString::from(when)),
        )
        .on_click(cx.listener(move |view, _, _, cx| view.choose(id.clone(), cx)))
}

fn search_field(theme: &Theme, window: &Window, cx: &App, input: &Entity<TextInput>) -> Div {
    let focus = input.focus_handle(cx);
    let ring =
        (focus.is_focused(window) && window.is_window_active()).then(|| theme.primary.into());
    let width = hairline(window);
    framed(
        ring,
        FIELD_RADIUS - width,
        width,
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1p5()
            .rounded(px(FIELD_RADIUS - width))
            .bg(theme.canvas)
            .text_size(px(13.))
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus);
                cx.stop_propagation();
            })
            .child(
                svg()
                    .path(SEARCH_ICON)
                    .size(px(15.))
                    .text_color(theme.muted),
            )
            .child(div().flex_1().min_w_0().child(input.clone())),
    )
}

fn relation_star(theme: &Theme, related: &[RelatedEntity]) -> Div {
    let Some(center) = related
        .iter()
        .find(|entity| entity.about)
        .or_else(|| related.first())
    else {
        return div();
    };
    let leaves: Vec<&RelatedEntity> = related
        .iter()
        .filter(|entity| entity.name != center.name)
        .take(3)
        .collect();
    let count = leaves.len();
    let line = Rgba {
        a: 0.45,
        ..theme.muted
    };
    let mut star = div().relative().w_full().h(px(176.));
    star = star.child(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let width = f32::from(bounds.size.width);
                let start = point(bounds.left() + px(width / 2.), bounds.top() + px(52.));
                for x in leaf_centers(width, count) {
                    let end = point(bounds.left() + px(x), bounds.top() + px(124.));
                    let mut builder = PathBuilder::stroke(px(1.2));
                    builder.move_to(start);
                    builder.line_to(end);
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, line);
                    }
                }
            },
        )
        .absolute()
        .inset_0(),
    );
    star = star.child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(entity_card(theme, center, true)),
    );
    let mut row = div().absolute().bottom_0().left_0().right_0().flex();
    row = if count == 1 {
        row.justify_center()
    } else {
        row.justify_between()
    };
    row = row.children(
        leaves
            .into_iter()
            .map(|entity| entity_card(theme, entity, false)),
    );
    star.child(row)
}

fn leaf_centers(width: f32, count: usize) -> Vec<f32> {
    match count {
        0 => Vec::new(),
        1 => vec![width / 2.],
        2 => vec![66., width - 66.],
        _ => vec![66., width / 2., width - 66.],
    }
}

fn entity_card(theme: &Theme, entity: &RelatedEntity, center: bool) -> Div {
    let said = &words().memory;
    let kind = match entity.kind.as_str() {
        "person" => said.person,
        "place" => said.place,
        _ => said.thing,
    };
    let relation = if entity.about {
        said.about_label
    } else {
        said.mentioned_label
    };
    let initial = entity
        .name
        .chars()
        .next()
        .map(|first| first.to_string())
        .unwrap_or_default();
    div()
        .w(px(132.))
        .h(px(52.))
        .flex_none()
        .rounded_lg()
        .bg(theme.raised)
        .lifted(theme)
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py_1p5()
        .child(
            div()
                .size(px(28.))
                .rounded_md()
                .bg(if center { theme.primary } else { theme.canvas })
                .text_color(if center { theme.canvas } else { theme.muted })
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .line_height(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(SharedString::from(initial)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(SharedString::from(entity.name.clone())),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .line_height(px(12.))
                        .text_color(theme.muted)
                        .truncate()
                        .child(SharedString::from(format!("{kind}, {relation}"))),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .line_height(px(12.))
                        .text_color(theme.muted)
                        .child(SharedString::from((said.related_facts)(entity.facts))),
                ),
        )
}

fn one_line_budget(window: &Window) -> f32 {
    (f32::from(window.viewport_size().width) - 390.).max(160.)
}

fn one_line(text: &str, budget: f32) -> String {
    let text = text.replace('\n', " ");
    let mut used = 0.0;
    let mut line = String::new();
    for ch in text.chars() {
        let width = char_width(ch);
        if used + width > budget - 13. {
            line.push('…');
            return line;
        }
        used += width;
        line.push(ch);
    }
    line
}

fn char_width(ch: char) -> f32 {
    if ch.is_ascii() { 7.5 } else { 13.5 }
}

fn date(at_ms: i64) -> String {
    stamp_with(at_ms, "%Y-%m-%d")
}

fn stamp(at_ms: i64) -> String {
    stamp_with(at_ms, "%Y-%m-%d %H:%M")
}

fn stamp_with(at_ms: i64, format: &str) -> String {
    Timestamp::from_millisecond(at_ms)
        .map(|at| {
            at.to_zoned_datetime(TimeZone::system())
                .strftime(format)
                .to_string()
        })
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "memory.test.rs"]
mod tests;
