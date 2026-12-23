//! The usage section in words.

use dotori_core::llm::Work;
use dotori_link::window as link;
use jiff::ZonedDateTime;
use jiff::tz::TimeZone;

use crate::usage;
use crate::usage::Bar;
use crate::usage::Span;
use crate::usage::Sum;
use crate::usage::Usage;
use crate::words::words;

/// The usage over `span`, worded for a window on another device, such as a phone, as this
/// section shows it.
pub(crate) fn shown(usage: &Usage, zone: &TimeZone, span: link::UsageSpan) -> link::UsageReport {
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

pub(crate) fn work_name(work: Work) -> &'static str {
    let said = &words().usage;
    match work {
        Work::Reply => said.reply,
        Work::Summary => said.summary,
        Work::Task => said.task,
    }
}

pub(crate) fn span_label(span: Span) -> &'static str {
    let said = &words().usage;
    match span {
        Span::Today => said.today,
        Span::Week => said.week,
        Span::Month => said.month,
        Span::All => said.all,
    }
}

pub(crate) fn bar_name(bar: &Bar, span: Span) -> String {
    let said = &words().usage;
    match span {
        Span::Today => (said.hour)(bar.start.hour()),
        Span::Week | Span::Month => (said.day)(bar.start.date()),
        Span::All => (said.month_of)(bar.start.date()),
    }
}
