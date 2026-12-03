//! The memory part of the settings: the facts dotori remembers, the records they rest on, and
//! the facts they replaced. A fact opens where it sits, and erasing it asks the chat for the
//! owner's OK. Nothing here writes the graph.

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
use crate::window::parts::CHEVRON_ICON;
use crate::window::parts::CHEVRON_UP_ICON;
use crate::window::parts::REFRESH_ICON;
use crate::window::parts::SEARCH_ICON;
use crate::window::parts::TRASH_ICON;
use crate::window::parts::prose;
use crate::window::settings::inline_field;
use crate::window::theme::Theme;
use crate::words::words;

const LIST: u64 = 60;
const SEARCH: u64 = 60;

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
            self.chosen = None;
            self.detail = None;
            self.detail_seq += 1;
            cx.notify();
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

    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
    }

    fn fact_row(
        &self,
        theme: &Theme,
        fact: &FoundFact,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = fact.id.clone();
        let chosen = self.chosen.as_deref() == Some(fact.id.as_str());
        let header = div()
            .id(SharedString::from(format!("memory-fact-head-{}", fact.id)))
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
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .line_height(px(21.))
                            .when(chosen, |text| text.font_weight(FontWeight::MEDIUM))
                            .child(prose(&fact.text)),
                    )
                    .child(fact_meta(theme, fact, chosen)),
            )
            .child(
                svg()
                    .path(if chosen {
                        CHEVRON_UP_ICON
                    } else {
                        CHEVRON_ICON
                    })
                    .size(px(14.))
                    .text_color(if chosen { theme.text } else { theme.muted }),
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

    fn expanded(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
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
                .child(notice);
        };
        let fact = &detail.fact;
        let live = fact.valid_to_ms.is_none();
        let source = match fact.source {
            FactSource::Told => said.source_told,
            FactSource::Extracted => said.source_extracted,
        };
        let mut meta = format!("{} {}", said.started, date(fact.valid_from_ms));
        if let Some(ended) = fact.valid_to_ms {
            meta.push_str(&format!("  •  {} {}", said.ended_at, date(ended)));
        }
        meta.push_str(&format!("  •  {source}"));
        let mut header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                div()
                    .px_2()
                    .py_0p5()
                    .rounded_full()
                    .bg(if live { theme.ok_soft } else { theme.canvas })
                    .text_color(if live { theme.ok } else { theme.text })
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if live { said.current } else { said.ended }),
            )
            .child(div().text_xs().text_color(theme.text).child(meta));
        if self.can_forget {
            let id = fact.id.clone();
            header = header.child(
                div().ml_auto().child(
                    div()
                        .id("memory-forget")
                        .debug_selector(|| String::from("memory-forget"))
                        .size(px(30.))
                        .rounded_md()
                        .bg(theme.danger_soft)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(
                            svg()
                                .path(TRASH_ICON)
                                .size(px(15.))
                                .text_color(theme.danger),
                        )
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(ForgetFact(id.clone()));
                        })),
                ),
            );
        }
        let mut content = div().flex().flex_col().gap_4().px_3().pb_4().child(header);
        if !fact.about.is_empty() {
            content = content.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(said.about_entity),
                    )
                    .children(fact.about.iter().map(|name| {
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .bg(theme.canvas)
                            .text_xs()
                            .child(SharedString::from(name.clone()))
                    })),
            );
        }
        content = content.child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(said.evidence),
        );
        if detail.records.is_empty() {
            content = content.child(
                div()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(said.no_evidence),
            );
        }
        for record in &detail.records {
            content = content.child(evidence_block(theme, record));
        }
        if let Some(previous) = &detail.previous {
            content = content.child(related_row(theme, said.previous, previous, cx));
        }
        if let Some(next) = &detail.next {
            content = content.child(related_row(theme, said.next, next, cx));
        }
        content.child(
            div()
                .text_size(px(11.))
                .line_height(px(14.))
                .text_color(theme.text)
                .child(if self.can_forget {
                    said.forget_note
                } else {
                    said.read_only
                }),
        )
    }
}

impl Render for MemoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let said = &words().memory;
        let mut part = div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .child(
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
                    )
                    .child(
                        div()
                            .id("memory-refresh")
                            .debug_selector(|| String::from("memory-refresh"))
                            .ml_auto()
                            .size(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|button| button.bg(theme.bubble))
                            .child(
                                svg()
                                    .path(REFRESH_ICON)
                                    .size(px(15.))
                                    .text_color(theme.muted),
                            )
                            .on_click(cx.listener(|view, _, _, cx| view.refresh(cx))),
                    ),
            )
            .child(
                div()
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
                    .text_size(px(11.))
                    .line_height(px(14.))
                    .text_color(theme.muted)
                    .child(said.words_only),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted)
                    .child(if self.searching {
                        said.results
                    } else {
                        said.recent
                    }),
            );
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
            part = part.child(self.fact_row(&theme, fact, cx));
        }
        if let Some(overview) = &self.overview {
            part = part.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .pt_1()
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
                    )),
            );
        }
        part
    }
}

fn fact_meta(theme: &Theme, fact: &FoundFact, chosen: bool) -> impl IntoElement {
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
        .text_xs()
        .text_color(if chosen { theme.text } else { theme.muted })
        .child(SharedString::from(parts.join(" • ")))
}

fn evidence_block(theme: &Theme, record: &Evidence) -> impl IntoElement {
    let said = &words().memory;
    let mut meta: Vec<String> = Vec::new();
    match record.channel.as_deref() {
        Some("app") => meta.push(String::from(said.here)),
        Some(channel) => meta.push(String::from(channel)),
        None => {}
    }
    meta.push(stamp(record.at_ms));
    div()
        .rounded_lg()
        .bg(theme.canvas)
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

fn related_row(
    theme: &Theme,
    label: &'static str,
    fact: &FoundFact,
    cx: &mut Context<MemoryView>,
) -> impl IntoElement {
    let id = fact.id.clone();
    let mut when = format!("{} {}", words().memory.started, date(fact.valid_from_ms));
    if let Some(ended) = fact.valid_to_ms {
        when.push_str(&format!("  •  {} {}", words().memory.ended_at, date(ended)));
    }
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
