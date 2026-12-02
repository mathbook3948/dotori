//! The memory screen in the settings window: the facts dotori remembers, the records they rest
//! on, and the facts they replaced. It only reads. Changing a fact or forgetting one is asked
//! for in the chat, where the owner sees the card that asks them to allow it.

use std::sync::Arc;

use dotori_memory::Evidence;
use dotori_memory::FactDetail;
use dotori_memory::FactSource;
use dotori_memory::FoundFact;
use dotori_memory::Memory;
use dotori_memory::MemoryConfig;
use dotori_memory::MemoryOverview;
use gpui::Context;
use gpui::Entity;
use gpui::FontWeight;
use gpui::ScrollHandle;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::home::Home;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::parts::REFRESH_ICON;
use crate::window::parts::SEARCH_ICON;
use crate::window::parts::prose;
use crate::window::parts::typeface;
use crate::window::settings::inline_field;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::words;

const RAIL: f32 = 300.;
const LIST: u64 = 60;
const SEARCH: u64 = 60;

/// Asks the settings window to offer the chosen fact for erasing in the chat.
pub(crate) struct ForgetFact(pub(crate) String);

impl gpui::EventEmitter<ForgetFact> for MemoryView {}

/// The memory screen. It reads the graph in the window, beside the daemon that writes it, and
/// loads off the drawing thread.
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
    list_scroll: ScrollHandle,
    detail_scroll: ScrollHandle,
    load_seq: usize,
    detail_seq: usize,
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
            list_scroll: ScrollHandle::new(),
            detail_scroll: ScrollHandle::new(),
            load_seq: 0,
            detail_seq: 0,
        };
        view.reload(cx);
        view
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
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
                        view.chosen = kept.or_else(|| facts.first().map(|fact| fact.id.clone()));
                        view.facts = facts;
                        view.detail = None;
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
            return;
        }
        self.chosen = Some(id.clone());
        self.failed = None;
        self.load_detail(id, cx);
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

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
    }

    fn facts_list(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let said = &words().memory;
        let mut list = div()
            .id("memory-facts")
            .debug_selector(|| String::from("memory-facts"))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .flex()
            .flex_col()
            .gap_1();
        if self.loading && self.facts.is_empty() {
            list = list.child(
                div()
                    .px_2()
                    .py_3()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(said.loading),
            );
        } else if let Some(failed) = &self.failed
            && self.facts.is_empty()
        {
            list = list.child(
                div()
                    .px_2()
                    .py_3()
                    .text_xs()
                    .text_color(theme.danger)
                    .child(prose(failed)),
            );
        } else if self.facts.is_empty() {
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_2()
                    .py_3()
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
            let id = fact.id.clone();
            let chosen = self.chosen.as_deref() == Some(fact.id.as_str());
            let row = div()
                .id(SharedString::from(format!("memory-fact-{}", fact.id)))
                .debug_selector({
                    let id = fact.id.clone();
                    move || format!("memory-fact-{id}")
                })
                .flex()
                .flex_col()
                .gap_1()
                .px_3()
                .py_2()
                .rounded_lg()
                .cursor_pointer()
                .when(chosen, |row| row.card(theme).rounded_lg())
                .when(!chosen, |row| row.hover(|row| row.bg(theme.bubble)))
                .child(
                    div()
                        .text_sm()
                        .line_height(px(21.))
                        .when(chosen, |text| text.font_weight(FontWeight::MEDIUM))
                        .child(prose(&fact.text)),
                )
                .child(fact_meta(theme, fact))
                .on_click(cx.listener(move |view, _, _, cx| view.choose(id.clone(), cx)));
            list = list.child(row);
        }
        list
    }

    fn detail_panel(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let said = &words().memory;
        let mut panel = div()
            .id("memory-detail")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_4()
            .overflow_y_scroll()
            .track_scroll(&self.detail_scroll)
            .px_6()
            .pt_5()
            .pb_4();
        let Some(detail) = &self.detail else {
            let notice = if self.failed.is_some() {
                said.failed
            } else if self.loading || !self.facts.is_empty() {
                said.loading
            } else if self.searching {
                said.no_match
            } else {
                said.empty
            };
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(if self.failed.is_some() {
                        theme.danger
                    } else {
                        theme.muted
                    })
                    .child(notice),
            );
            return panel;
        };
        let fact = &detail.fact;
        let live = fact.valid_to_ms.is_none();
        let status = div()
            .px_2()
            .py_0p5()
            .rounded_full()
            .bg(if live { theme.ok_soft } else { theme.bubble })
            .text_color(if live { theme.ok } else { theme.muted })
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .child(if live { said.current } else { said.ended });
        let source = match fact.source {
            FactSource::Told => said.source_told,
            FactSource::Extracted => said.source_extracted,
        };
        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted)
                    .child(said.fact),
            )
            .child(status);
        header = header.child(div().text_xs().text_color(theme.muted).child(format!(
            "{} {}",
            said.started,
            date(fact.valid_from_ms)
        )));
        if let Some(ended) = fact.valid_to_ms {
            header = header.child(div().text_xs().text_color(theme.muted).child(format!(
                "{} {}",
                said.ended_at,
                date(ended)
            )));
        }
        header = header.child(
            div()
                .ml_auto()
                .text_xs()
                .text_color(theme.muted)
                .child(source),
        );
        panel = panel.child(header).child(
            div()
                .text_size(px(22.))
                .line_height(px(30.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(prose(&fact.text)),
        );
        if !fact.about.is_empty() {
            panel = panel.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted)
                            .child(said.about_entity),
                    )
                    .children(fact.about.iter().map(|name| {
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .bg(theme.bubble)
                            .text_xs()
                            .child(SharedString::from(name.clone()))
                    })),
            );
        }
        panel = panel.child(div().h(px(1.)).bg(theme.line));
        panel = panel.child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(said.evidence),
        );
        if detail.records.is_empty() {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(said.no_evidence),
            );
        }
        for record in &detail.records {
            panel = panel.child(evidence_card(theme, record));
        }
        if let Some(previous) = &detail.previous {
            panel = panel.child(related_card(theme, said.previous, previous, cx));
        }
        if let Some(next) = &detail.next {
            panel = panel.child(related_card(theme, said.next, next, cx));
        }
        let mut footer = div().flex().flex_wrap().items_center().gap_3().child(
            div()
                .text_xs()
                .text_color(theme.muted)
                .child(if self.can_forget {
                    said.forget_note
                } else {
                    said.read_only
                }),
        );
        if self.can_forget {
            footer = footer.child(
                div()
                    .id("memory-forget")
                    .debug_selector(|| String::from("memory-forget"))
                    .ml_auto()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(theme.danger_soft)
                    .text_color(theme.danger)
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .child(said.forget)
                    .on_click(cx.listener(|view, _, _, cx| {
                        if let Some(detail) = &view.detail {
                            cx.emit(ForgetFact(detail.fact.id.clone()));
                        }
                    })),
            );
        }
        panel.child(footer)
    }
}

impl Render for MemoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let said = &words().memory;
        let overview = self.overview.as_ref();
        let rail = div()
            .flex_none()
            .w(px(RAIL))
            .min_h_0()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(theme.line)
            .px_3()
            .pt_3()
            .pb_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_base()
                            .line_height(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(said.title),
                    )
                    .child(
                        div()
                            .id("memory-refresh")
                            .debug_selector(|| String::from("memory-refresh"))
                            .ml_auto()
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_xs()
                            .text_color(theme.muted)
                            .hover(|button| button.bg(theme.bubble))
                            .child(
                                svg()
                                    .path(REFRESH_ICON)
                                    .size(px(13.))
                                    .text_color(theme.muted),
                            )
                            .child(said.refresh)
                            .on_click(cx.listener(|view, _, _, cx| view.refresh(cx))),
                    ),
            )
            .child(
                div()
                    .mt_0p5()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(said.about),
            )
            .child(
                div()
                    .mt_3()
                    .card(&theme)
                    .rounded_lg()
                    .px_2()
                    .py_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        svg()
                            .path(SEARCH_ICON)
                            .size(px(15.))
                            .text_color(theme.muted),
                    )
                    .child(
                        inline_field(&theme, window, cx, &self.query, false, None)
                            .flex_1()
                            .on_action(cx.listener(|view, _: &Submit, _, cx| view.search(cx))),
                    ),
            )
            .child(
                div()
                    .mt_1()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(said.words_only),
            )
            .child(
                div()
                    .mt_4()
                    .mb_1()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted)
                    .child(if self.searching {
                        said.results
                    } else {
                        said.recent
                    }),
            )
            .child(self.facts_list(&theme, cx))
            .children(overview.map(|overview| {
                div()
                    .flex_none()
                    .border_t_1()
                    .border_color(theme.line)
                    .pt_2()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(format!(
                        "{} {}  •  {} {}",
                        said.facts,
                        count(overview.facts),
                        said.records,
                        count(overview.records)
                    ))
                    .child(format!(
                        "{} {}",
                        said.unread,
                        count(overview.unread_records)
                    ))
            }));
        div()
            .flex()
            .size_full()
            .font(typeface())
            .bg(theme.canvas)
            .text_color(theme.text)
            .text_sm()
            .line_height(px(21.))
            .child(rail)
            .child(self.detail_panel(&theme, cx))
    }
}

fn fact_meta(theme: &Theme, fact: &FoundFact) -> gpui::Div {
    let said = &words().memory;
    let mut parts: Vec<String> = Vec::new();
    if !fact.about.is_empty() {
        parts.push(fact.about.join(", "));
    }
    parts.push(format!("{} {}", said.started, date(fact.valid_from_ms)));
    if fact.valid_to_ms.is_some() {
        parts.push(String::from(said.ended));
    }
    parts.push(format!("{} {}", said.sources, fact.evidence.len()));
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(4.))
        .text_xs()
        .text_color(theme.muted)
        .child(SharedString::from(parts.join(" • ")))
}

fn evidence_card(theme: &Theme, record: &Evidence) -> gpui::Div {
    let said = &words().memory;
    let mut meta: Vec<String> = Vec::new();
    match record.channel.as_deref() {
        Some("app") => meta.push(String::from(said.here)),
        Some(channel) => meta.push(String::from(channel)),
        None => {}
    }
    meta.push(stamp(record.at_ms));
    div()
        .card(theme)
        .rounded_lg()
        .p_3()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_sm()
                .line_height(px(21.))
                .child(prose(record.text.as_deref().unwrap_or(""))),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted)
                .child(SharedString::from(meta.join(" • "))),
        )
}

fn related_card(
    theme: &Theme,
    label: &'static str,
    fact: &FoundFact,
    cx: &mut Context<MemoryView>,
) -> impl IntoElement {
    let id = fact.id.clone();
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
                .text_color(theme.muted)
                .child(prose(&fact.text)),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted)
                .child(SharedString::from({
                    let mut span =
                        format!("{} {}", words().memory.started, date(fact.valid_from_ms));
                    if let Some(ended) = fact.valid_to_ms {
                        span.push_str(&format!("  •  {} {}", words().memory.ended_at, date(ended)));
                    }
                    span
                })),
        )
        .on_click(cx.listener(move |view, _, _, cx| view.choose(id.clone(), cx)))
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

fn count(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
#[path = "memory.test.rs"]
mod tests;
