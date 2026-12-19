//! The fact list and the fact opened beside the graph: the rows, the evidence behind a fact,
//! and the facts tied to it.

use dotori_memory::Evidence;
use dotori_memory::FoundFact;
use gpui::AnyElement;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Stateful;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::window::cut::cut;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folded;
use crate::window::fold::measured;
use crate::window::icons::CLOSE_ICON;
use crate::window::icons::TRASH_ICON;
use crate::window::icons::UNDO_ICON;
use crate::window::parts::icon_button;
use crate::window::parts::prose;
use crate::window::table;
use crate::window::table::Row;
use crate::window::theme::Theme;
use crate::words::words;

use super::ForgetFact;
use super::LINE;
use super::MemoryView;
use super::Open;
use super::PANEL;
use super::SplitFact;

fn fact_text(open: Option<&Folded<'_, Open>>, text: &str) -> AnyElement {
    let shown = open.map_or(0., Folded::shown);
    let cut = cut(text, 1. - shown);
    let Some(open) = open else {
        return div()
            .h(px(LINE))
            .overflow_hidden()
            .child(cut)
            .into_any_element();
    };
    let head = &open.item.head;
    let line = px(LINE);
    let tall = px(head.get()).max(line);
    div()
        .h(line + (tall - line) * shown)
        .overflow_hidden()
        .child(measured(head, div().child(cut)))
        .into_any_element()
}

fn expanded(
    theme: &Theme,
    open: &Open,
    failed: bool,
    can_split: bool,
    cx: &mut Context<MemoryView>,
) -> Div {
    let said = &words().memory;
    match &open.detail {
        Some(detail) => {
            let mut content = div().flex().flex_col().gap_4();
            for record in &detail.records {
                content = content.child(evidence_block(theme, record));
            }
            for absorbed in &detail.absorbed {
                content = content.child(absorbed_row(theme, absorbed, can_split, cx));
            }
            for previous in &detail.previous {
                let undo = (can_split && previous.by_tidying).then(|| previous.fact.id.clone());
                content =
                    content.child(related_row(theme, said.previous, &previous.fact, undo, cx));
            }
            if let Some(next) = &detail.next {
                let undo = (can_split && next.by_tidying).then(|| detail.fact.id.clone());
                content = content.child(related_row(theme, said.next, &next.fact, undo, cx));
            }
            if detail.passed
                && let Some(end) = detail.fact.valid_to_ms
            {
                content = content.child(passed_row(theme, &detail.fact.id, end, can_split, cx));
            }
            content
        }
        None => div()
            .text_xs()
            .text_color(if failed { theme.danger } else { theme.muted })
            .child(if failed { said.failed } else { said.loading }),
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

fn absorbed_row(
    theme: &Theme,
    fact: &FoundFact,
    can_split: bool,
    cx: &mut Context<MemoryView>,
) -> impl IntoElement {
    let said = &words().memory;
    let row = taken_row(
        theme,
        format!("memory-absorbed-{}", fact.id),
        said.absorbed,
        &fact.text,
        Some(date(fact.valid_from_ms)),
    );
    if !can_split {
        return row;
    }
    let id = fact.id.clone();
    row.child(
        icon_button("memory-split", UNDO_ICON, said.split, theme)
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                cx.stop_propagation();
                view.split(&id, cx);
            })),
    )
}

fn passed_row(
    theme: &Theme,
    id: &str,
    end: i64,
    can_split: bool,
    cx: &mut Context<MemoryView>,
) -> impl IntoElement {
    let said = &words().memory;
    let row = taken_row(
        theme,
        format!("memory-passed-{id}"),
        said.last_day,
        &date(end - 1),
        None,
    );
    if !can_split {
        return row;
    }
    let id = id.to_owned();
    row.child(
        icon_button("memory-keep-passed", UNDO_ICON, said.undo_change, theme)
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                cx.stop_propagation();
                view.split(&id, cx);
            })),
    )
}

fn taken_row(
    theme: &Theme,
    selector: String,
    label: &'static str,
    text: &str,
    when: Option<String>,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector.clone())
        .flex()
        .items_start()
        .gap_2()
        .px_3()
        .py_2()
        .rounded_lg()
        .bg(theme.canvas)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted)
                        .child(label),
                )
                .child(
                    div().flex().child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.text)
                            .child(prose(text)),
                    ),
                )
                .children(when.map(|when| {
                    div()
                        .text_xs()
                        .text_color(theme.muted)
                        .child(SharedString::from(when))
                })),
        )
}

fn related_row(
    theme: &Theme,
    label: &'static str,
    fact: &FoundFact,
    undo: Option<String>,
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
        .items_start()
        .gap_2()
        .px_3()
        .py_2()
        .rounded_lg()
        .bg(theme.canvas)
        .cursor_pointer()
        .hover(|row| row.bg(theme.bubble))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted)
                        .child(label),
                )
                .child(
                    div().flex().child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.text)
                            .child(prose(&fact.text)),
                    ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted)
                        .child(SharedString::from(when)),
                ),
        )
        .children(undo.map(|undo| {
            icon_button(
                "memory-undo-change",
                UNDO_ICON,
                words().memory.undo_change,
                theme,
            )
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                cx.stop_propagation();
                view.split(&undo, cx);
            }))
        }))
        .in_tab_order(theme)
        .on_click(cx.listener(move |view, _, _, cx| view.choose(id.clone(), cx)))
}

pub(super) fn date(at_ms: i64) -> String {
    stamp_with(at_ms, "%Y-%m-%d")
}

pub(super) fn stamp(at_ms: i64) -> String {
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

impl MemoryView {
    pub(super) fn panel(&self, theme: &Theme, picked: &Open, cx: &mut Context<Self>) -> Div {
        let said = &words().memory;
        let close = icon_button("memory-map-close-fact", CLOSE_ICON, said.close_fact, theme)
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, _, cx| {
                if let Some(map) = &view.map {
                    map.update(cx, |map, cx| map.choose_fact(None, cx));
                }
                view.pick(None, cx);
            }));
        let text = picked
            .detail
            .as_ref()
            .map(|detail| detail.fact.text.clone())
            .unwrap_or_default();
        let mut tools = div().flex().items_center().gap_1();
        if self.can_forget {
            let id = picked.id.clone();
            let erased = text.clone();
            tools = tools.child(
                icon_button("memory-map-forget", TRASH_ICON, said.erase, theme)
                    .in_tab_order(theme)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(ForgetFact {
                            id: id.clone(),
                            text: erased.clone(),
                        });
                    })),
            );
        }
        tools = tools.child(close);
        div()
            .debug_selector(|| "memory-map-panel".to_owned())
            .flex_none()
            .w(px(PANEL))
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div().flex().flex_col().flex_1().min_w_0().pt_1().child(
                            div()
                                .text_size(px(15.))
                                .line_height(px(LINE))
                                .child(prose(&text)),
                        ),
                    )
                    .child(tools),
            )
            .child(div().w_full().flex().flex_col().child(
                expanded(theme, picked, self.failed.is_some(), self.can_forget, cx).w_full(),
            ))
    }

    fn split(&mut self, id: &str, cx: &mut Context<Self>) {
        for open in [self.open.get_mut(), self.picked.as_mut()]
            .into_iter()
            .flatten()
        {
            if let Some(detail) = &mut open.detail {
                detail.absorbed.retain(|fact| fact.id != id);
                detail
                    .previous
                    .retain(|previous| !(previous.by_tidying && previous.fact.id == id));
                if detail.fact.id == id && detail.next.as_ref().is_some_and(|next| next.by_tidying)
                {
                    detail.next = None;
                    detail.fact.valid_to_ms = None;
                }
                if detail.fact.id == id && detail.passed {
                    detail.passed = false;
                    detail.fact.valid_to_ms = None;
                }
            }
        }
        cx.emit(SplitFact { id: id.to_owned() });
        cx.notify();
    }

    pub(super) fn fact_row(&self, theme: &Theme, fact: &FoundFact, cx: &mut Context<Self>) -> Row {
        let said = &words().memory;
        let id = fact.id.clone();
        let open = self.open.find(&fact.id, cx);
        let text = div()
            .flex_1()
            .min_w_0()
            .text_size(px(15.))
            .line_height(px(LINE))
            .child(fact_text(open.as_ref(), &fact.text))
            .into_any_element();
        let row = Row::new(
            format!("memory-fact-{}", fact.id),
            vec![
                text,
                table::said(stamp_with(fact.created_ms, "%Y-%m-%d"), theme.muted),
            ],
        )
        .opens(cx.listener({
            let id = id.clone();
            move |view, _, _, cx| view.choose(id.clone(), cx)
        }))
        .folds(open, |open| {
            expanded(theme, open, self.failed.is_some(), self.can_forget, cx)
        });
        if !self.can_forget {
            return row;
        }
        let text = fact.text.clone();
        row.removed_by(
            table::remove(
                theme,
                SharedString::from(format!("memory-forget-{}", fact.id)),
                said.erase,
            )
            .in_tab_order(theme)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(ForgetFact {
                    id: id.clone(),
                    text: text.clone(),
                });
            })),
        )
    }
}
