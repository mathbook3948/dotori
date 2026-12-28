//! The row of a fact and what it opens: the evidence behind the fact, and the facts tied to it.

use std::rc::Rc;

use dotori_memory::Evidence;
use dotori_memory::FoundFact;
use gpui::AnyElement;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::Rgba;
use gpui::SharedString;
use gpui::Stateful;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;

use crate::memory_book::Noted;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folded;
use crate::window::icons::UNDO_ICON;
use crate::window::line::line;
use crate::window::parts::icon_button;
use crate::window::parts::prose;
use crate::window::table;
use crate::window::theme::Theme;
use crate::window::wheel::brought_into_view;
use crate::worded::memory::date;
use crate::worded::memory::stamp;
use crate::words::words;

use super::ForgetFact;
use super::LINE;
use super::MemoryView;
use super::Open;
use super::ROW_ROOM;
use super::SplitFact;

const QUOTE: f32 = 12.;

fn faded(color: Rgba, shown: f32) -> Rgba {
    Rgba {
        a: color.a * shown,
        ..color
    }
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
            let mut content = div().flex().flex_col().gap_2();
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
                .flex_none()
                .w(px(QUOTE))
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
        .ml(px(QUOTE))
        .px_2()
        .py_1()
        .rounded_md()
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
        .ml(px(QUOTE))
        .px_2()
        .py_1()
        .rounded_md()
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
        .on_click(cx.listener(move |view, _, _, cx| view.follow(id.clone(), cx)))
}

impl MemoryView {
    fn split(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(detail) = self.open.get_mut().and_then(|open| open.detail.as_mut()) {
            detail.absorbed.retain(|fact| fact.id != id);
            detail
                .previous
                .retain(|previous| !(previous.by_tidying && previous.fact.id == id));
            if detail.fact.id == id && detail.next.as_ref().is_some_and(|next| next.by_tidying) {
                detail.next = None;
                detail.fact.valid_to_ms = None;
            }
            if detail.fact.id == id && detail.passed {
                detail.passed = false;
                detail.fact.valid_to_ms = None;
            }
        }
        cx.emit(SplitFact { id: id.to_owned() });
        cx.notify();
    }

    /// The row of `fact`: its words, what it is about when `names_subject` says so, and under
    /// them, while it is open, what it rests on.
    pub(super) fn fact_row(
        &self,
        theme: &Theme,
        fact: &Noted,
        names_subject: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = fact.id.clone();
        let key = format!("memory-fact-{id}");
        let open = self.open.find(&id, cx);
        let shown = open.as_ref().map_or(0., Folded::shown);
        let opens = open.as_ref().is_some_and(Folded::opens);
        let brought = self
            .open
            .get()
            .filter(|open| open.id == id && self.bring.get())
            .map(|_| brought_into_view(&self.page, Rc::clone(&self.bring)));
        let subject = fact
            .subject
            .as_ref()
            .filter(|_| names_subject)
            .map(|subject| {
                div()
                    .flex()
                    .flex_none()
                    .max_w(relative(0.3))
                    .text_xs()
                    .line_height(px(LINE))
                    .text_color(theme.muted)
                    .child(line(subject.clone()))
            });
        let group = SharedString::from(key.clone());
        let remove = self.can_forget.then(|| {
            let (id, text) = (id.clone(), fact.text.clone());
            table::remove(
                theme,
                SharedString::from(format!("memory-forget-{id}")),
                words().memory.erase,
            )
            .my(px((LINE - table::BUTTON) / 2.))
            .flex_none()
            .opacity(if opens { 1. } else { 0. })
            .group_hover(group.clone(), |button| button.opacity(1.))
            .in_tab_order(theme)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(ForgetFact {
                    id: id.clone(),
                    text: text.clone(),
                });
            }))
        });
        let words = div()
            .id(SharedString::from(key.clone()))
            .debug_selector({
                let key = key.clone();
                move || key.clone()
            })
            .flex()
            .items_start()
            .gap_3()
            .pl(px(ROW_ROOM))
            .pr_1()
            .py(px(6.))
            .rounded_lg()
            .cursor_pointer()
            .when(!opens, |row| row.hover(|row| row.bg(theme.bubble)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_height(px(LINE))
                    .child(prose(&fact.text)),
            )
            .children(subject)
            .children(remove)
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| view.choose(id.clone(), cx)));
        div()
            .group(group)
            .relative()
            .mx(px(-ROW_ROOM))
            .flex()
            .flex_col()
            .rounded_lg()
            .bg(faded(theme.canvas, shown))
            .children(brought)
            .child(words)
            .children(open.map(|open| {
                open.body(
                    expanded(theme, open.item, self.failed.is_some(), self.can_forget, cx)
                        .px(px(ROW_ROOM))
                        .pt_1()
                        .pb_3(),
                )
            }))
            .into_any_element()
    }
}
