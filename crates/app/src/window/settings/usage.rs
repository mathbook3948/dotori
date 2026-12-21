//! The usage section of the settings: how many tokens the models used over a span, as totals,
//! a chart, and tables by model and by kind of work.

use dotori_core::llm::Work;
use dotori_link::window as link;
use gpui::AnyElement;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;
use jiff::ZonedDateTime;
use jiff::tz::TimeZone;

use super::SettingsView;
use crate::routines::Routines;
use crate::usage;
use crate::usage::Bar;
use crate::usage::Report;
use crate::usage::Span;
use crate::usage::Sum;
use crate::usage::Usage;
use crate::window::form;
use crate::window::line::line;
use crate::window::parts::tip;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::window::tokens::GROUP_GAP;
use crate::words::words;

const SPAN_PICKER_WIDTH: f32 = 160.;
const CHART: f32 = 132.;
const BAR_GAP: f32 = 3.;
const COUNT_COLUMN: Width = Width::Share(0.15);

/// What the section last read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Shown {
    #[default]
    Unread,
    Read(Report),
    Failed,
}

impl SettingsView {
    /// Reads the usage again for the chosen span.
    pub(super) fn read_usage(&mut self) {
        let zone = Routines::of(&self.home).zone();
        let span = self.usage_span;
        let read = Usage::of(&self.home).since(usage::since_ms(span, &zone));
        self.usage = match read {
            Ok(rows) => Shown::Read(usage::report(
                &rows,
                span,
                &ZonedDateTime::now().with_time_zone(zone),
            )),
            Err(error) => {
                eprintln!("dotori: the usage did not read: {error}");
                Shown::Failed
            }
        };
    }

    pub(super) fn show_span(&mut self, span: Span) {
        if self.usage_span != span {
            self.usage_span = span;
            self.read_usage();
        }
    }

    /// The span picker, at the right of the section's name.
    pub(super) fn usage_action(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .w(px(SPAN_PICKER_WIDTH))
            .child(self.span_picker(theme, window, cx))
    }

    pub(super) fn usage_card(&self, theme: &Theme) -> Div {
        let said = &words().usage;
        let report = match &self.usage {
            Shown::Read(report) if report.total.tokens() > 0 => report,
            Shown::Failed => return form::empty(theme, said.failed),
            _ => return form::empty(theme, said.empty),
        };
        let total = form::filled(
            theme,
            div()
                .flex()
                .flex_col()
                .gap_6()
                .child(totals(theme, report.total))
                .child(chart(theme, &report.bars, self.usage_span)),
        );
        let models = report.models.iter().map(|(model, sum)| {
            counted_row(theme, format!("usage-model-{model}"), model.clone(), *sum)
        });
        let works = report.works.iter().map(|(work, sum)| {
            counted_row(
                theme,
                format!("usage-work-{}", work.name()),
                work_name(*work).to_owned(),
                *sum,
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(GROUP_GAP))
            .child(total)
            .child(form::titled(
                theme,
                said.models_title,
                None::<Div>,
                None::<Div>,
                table(theme, &columns(said.model_column), models.collect()),
            ))
            .child(form::titled(
                theme,
                said.works_title,
                None::<Div>,
                None::<Div>,
                table(theme, &columns(said.work_column), works.collect()),
            ))
    }
}

/// The usage over `span`, worded for a window on another device, such as a phone, as this
/// section shows it.
pub(crate) fn worded(usage: &Usage, zone: &TimeZone, span: link::UsageSpan) -> link::UsageReport {
    let said = &words().usage;
    let kept = match span {
        link::UsageSpan::Today => Span::Today,
        link::UsageSpan::Week => Span::Week,
        link::UsageSpan::Month => Span::Month,
        link::UsageSpan::All => Span::All,
    };
    let spans = Span::ALL
        .into_iter()
        .zip([
            link::UsageSpan::Today,
            link::UsageSpan::Week,
            link::UsageSpan::Month,
            link::UsageSpan::All,
        ])
        .map(|(kept, span)| link::SpanName {
            span,
            label: span_label(kept).to_owned(),
        })
        .collect();
    let nothing = |why: &str| link::UsageReport {
        span,
        spans: Vec::new(),
        empty: Some(why.to_owned()),
        ..link::UsageReport::default()
    };
    let report = match usage.since(usage::since_ms(kept, zone)) {
        Ok(rows) => usage::report(
            &rows,
            kept,
            &ZonedDateTime::now().with_time_zone(zone.clone()),
        ),
        Err(error) => {
            eprintln!("dotori: the usage did not read for a phone: {error}");
            return link::UsageReport {
                spans,
                ..nothing(said.failed)
            };
        }
    };
    if report.total.tokens() == 0 {
        return link::UsageReport {
            spans,
            ..nothing(said.empty)
        };
    }
    let most = report
        .bars
        .iter()
        .map(|bar| bar.tokens)
        .max()
        .unwrap_or(0)
        .max(1);
    let row = |name: String, sum: Sum| link::CountedRow {
        name,
        figures: figures(sum),
        total: (said.total)(sum.tokens()),
    };
    link::UsageReport {
        span,
        spans,
        empty: None,
        total: (said.total)(report.total.tokens()),
        totals: figures(report.total),
        bars: report
            .bars
            .iter()
            .map(|bar| link::UsageBar {
                name: bar_name(bar, kept),
                count: (said.tokens)(bar.tokens),
                height: u16::try_from(bar.tokens.saturating_mul(1000) / most).unwrap_or(1000),
            })
            .collect(),
        models: link::Counted {
            title: said.models_title.to_owned(),
            rows: report
                .models
                .iter()
                .map(|(model, sum)| row(model.clone(), *sum))
                .collect(),
        },
        works: link::Counted {
            title: said.works_title.to_owned(),
            rows: report
                .works
                .iter()
                .map(|(work, sum)| row(work_name(*work).to_owned(), *sum))
                .collect(),
        },
    }
}

fn figures(sum: Sum) -> Vec<link::Figure> {
    let said = &words().usage;
    [
        (said.input_column, sum.input),
        (said.cache_read_column, sum.cache_read),
        (said.cache_write_column, sum.cache_write),
        (said.output_column, sum.output),
    ]
    .into_iter()
    .map(|(label, count)| link::Figure {
        label: label.to_owned(),
        value: (said.tokens)(count),
    })
    .collect()
}

fn work_name(work: Work) -> &'static str {
    let said = &words().usage;
    match work {
        Work::Reply => said.reply,
        Work::Summary => said.summary,
        Work::Task => said.task,
    }
}

fn columns(first: &'static str) -> [Column; 5] {
    let said = &words().usage;
    [
        Column {
            name: first,
            width: Width::Rest,
        },
        Column {
            name: said.input_column,
            width: COUNT_COLUMN,
        },
        Column {
            name: said.cache_read_column,
            width: COUNT_COLUMN,
        },
        Column {
            name: said.cache_write_column,
            width: COUNT_COLUMN,
        },
        Column {
            name: said.output_column,
            width: COUNT_COLUMN,
        },
    ]
}

fn counted_row(theme: &Theme, key: String, name: String, sum: Sum) -> Row {
    let tokens = words().usage.tokens;
    let count = |count: u64| table::said(tokens(count), theme.text);
    Row::new(
        key,
        vec![
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .child(line(name))
                .into_any_element(),
            count(sum.input),
            count(sum.cache_read),
            count(sum.cache_write),
            count(sum.output),
        ],
    )
}

fn totals(theme: &Theme, sum: Sum) -> Div {
    let said = &words().usage;
    let figure = |name: &'static str, count: u64| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_xs().text_color(theme.muted).child(line(name)))
            .child(
                div()
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(line((said.tokens)(count))),
            )
    };
    div()
        .flex()
        .gap_4()
        .child(figure(said.input_column, sum.input))
        .child(figure(said.cache_read_column, sum.cache_read))
        .child(figure(said.cache_write_column, sum.cache_write))
        .child(figure(said.output_column, sum.output))
}

pub(super) fn span_label(span: Span) -> &'static str {
    let said = &words().usage;
    match span {
        Span::Today => said.today,
        Span::Week => said.week,
        Span::Month => said.month,
        Span::All => said.all,
    }
}

fn bar_name(bar: &Bar, span: Span) -> String {
    let said = &words().usage;
    match span {
        Span::Today => (said.hour)(bar.start.hour()),
        Span::Week | Span::Month => (said.day)(bar.start.date()),
        Span::All => (said.month_of)(bar.start.date()),
    }
}

fn chart(theme: &Theme, bars: &[Bar], span: Span) -> Div {
    let most = bars.iter().map(|bar| bar.tokens).max().unwrap_or(0).max(1);
    let tokens = words().usage.tokens;
    let columns = bars.iter().enumerate().map(|(at, bar)| {
        let name = bar_name(bar, span);
        let share = bar.tokens as f32 / most as f32;
        div()
            .id(SharedString::from(format!("usage-bar-{at}")))
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .justify_end()
            .tooltip(tip(vec![
                SharedString::from(name),
                SharedString::from(tokens(bar.tokens)),
            ]))
            .child(
                div()
                    .w_full()
                    .h(relative(share))
                    .when(bar.tokens > 0, |fill| fill.min_h(px(2.)))
                    .rounded_t(px(3.))
                    .bg(theme.primary),
            )
            .into_any_element()
    });
    let ends = match (bars.first(), bars.last()) {
        (Some(first), Some(last)) => [bar_name(first, span), bar_name(last, span)],
        _ => [String::new(), String::new()],
    };
    let [first, last] = ends;
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .h(px(CHART))
                .flex()
                .items_end()
                .gap(px(BAR_GAP))
                .border_b_1()
                .border_color(theme.line)
                .children(columns.collect::<Vec<AnyElement>>()),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .text_xs()
                .text_color(theme.muted)
                .child(line(first))
                .child(line(last)),
        )
}
