//! The owner looking at memory from a terminal: the latest facts, one fact with its evidence,
//! a search, and what the graph holds. It only reads, beside a daemon that may be writing.

use std::fmt::Write;

use dotori_memory::Evidence;
use dotori_memory::FactDetail;
use dotori_memory::FactSource;
use dotori_memory::FoundFact;
use dotori_memory::Memory;
use dotori_memory::MemoryConfig;
use dotori_memory::MemoryOverview;
use jiff::Timestamp;

use crate::home::Home;

const USAGE: &str = "usage: dotori memory [list [n] | show <id> | search <words> | status]";
const LIST: u64 = 20;
const MOST: u64 = 200;
const SEARCH: u64 = 20;
const SHOWN: usize = 400;

/// Reads the memory graph without a daemon and prints what it holds. The graph is only read,
/// beside the daemon that may be writing it.
pub(crate) async fn run(home: Home, args: Vec<String>) -> Result<(), String> {
    let memory = Memory::read_only(MemoryConfig {
        record: home.record(),
        graph: home.graph(),
        dictionaries: home.dictionaries(),
        embedding: None,
        follows: false,
        read_only: true,
    });
    match args.split_first() {
        None => print!("{}", listed(&memory.latest_facts(LIST)?)),
        Some((command, rest)) => match (command.as_str(), rest) {
            ("list", []) => print!("{}", listed(&memory.latest_facts(LIST)?)),
            ("list", [count]) => {
                let count = count.parse::<u64>().map_err(|_| String::from(USAGE))?;
                if !(1..=MOST).contains(&count) {
                    return Err(format!("list 1 to {MOST} facts"));
                }
                print!("{}", listed(&memory.latest_facts(count)?));
            }
            ("show", [id]) => match memory.fact_detail(id)? {
                Some(detail) => print!("{}", detailed(&detail)),
                None => return Err(format!("no fact has the number {id}")),
            },
            ("search", words) if !words.is_empty() => {
                let found = memory.search(words.join(" "), SEARCH).await?;
                println!("{found}");
            }
            ("status", []) => print!("{}", status(&memory.overview()?)),
            _ => return Err(String::from(USAGE)),
        },
    }
    Ok(())
}

fn listed(facts: &[FoundFact]) -> String {
    if facts.is_empty() {
        return String::from("No facts yet.\n");
    }
    let mut out = format!(
        "Latest {} {}:\n",
        facts.len(),
        if facts.len() == 1 { "fact" } else { "facts" }
    );
    for fact in facts {
        let _ = writeln!(out, "{}", fact.line());
    }
    out
}

fn detailed(detail: &FactDetail) -> String {
    let fact = &detail.fact;
    let mut out = format!("fact {}\n", fact.id);
    let _ = writeln!(out, "  text: {}", fact.text.replace('\n', "\n        "));
    let _ = writeln!(out, "  since: {}", stamp(fact.valid_from_ms));
    if let Some(ended) = fact.valid_to_ms {
        let _ = writeln!(out, "  ended: {}", stamp(ended));
    }
    let _ = writeln!(out, "  source: {}", source(fact.source));
    let _ = writeln!(out, "  about: {}", joined(&fact.about));
    if detail.records.is_empty() {
        let _ = writeln!(out, "  evidence: none");
    } else {
        let _ = writeln!(out, "  evidence:");
        for record in &detail.records {
            let _ = writeln!(out, "    {}", evidence(record));
        }
    }
    for previous in &detail.previous {
        let previous = &previous.fact;
        let _ = writeln!(
            out,
            "  replaced: {} since {}: {}",
            previous.id,
            stamp(previous.valid_from_ms),
            one_line(&previous.text)
        );
    }
    if let Some(next) = &detail.next {
        let next = &next.fact;
        let _ = writeln!(
            out,
            "  replaced by: {} since {}: {}",
            next.id,
            stamp(next.valid_from_ms),
            one_line(&next.text)
        );
    }
    out
}

fn status(overview: &MemoryOverview) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "facts: {} ({} still true)",
        thousands(overview.facts),
        thousands(overview.live_facts)
    );
    let _ = writeln!(
        out,
        "records: {} ({} not extracted)",
        thousands(overview.records),
        thousands(overview.unread_records)
    );
    let _ = writeln!(out, "entities: {}", thousands(overview.entities));
    match overview.latest_record_at_ms {
        Some(at) => {
            let _ = writeln!(out, "latest record: {}", stamp(at));
        }
        None => {
            let _ = writeln!(out, "latest record: none");
        }
    }
    match &overview.model {
        Some(model) => {
            let _ = writeln!(out, "vectors: {model}");
        }
        None => {
            let _ = writeln!(out, "vectors: none");
        }
    }
    out
}

fn evidence(record: &Evidence) -> String {
    let place = match (&record.channel, &record.place) {
        (Some(channel), Some(place)) => format!(" in {channel} {place}"),
        (Some(channel), None) => format!(" in {channel}"),
        _ => String::new(),
    };
    let who = record
        .sender
        .as_deref()
        .unwrap_or(match record.kind.as_str() {
            "acted" => "dotori",
            "tool_returned" => "tool result",
            "sub_task_returned" => "sub-session result",
            other => other,
        });
    let text = record
        .text
        .as_deref()
        .unwrap_or("(no text)")
        .replace('\n', " ");
    format!(
        "[record {}] {}{place}, {who}: {text}",
        record.record,
        stamp(record.at_ms)
    )
}

fn source(source: FactSource) -> &'static str {
    match source {
        FactSource::Told => "told",
        FactSource::Extracted => "extracted",
    }
}

fn joined(names: &[String]) -> String {
    if names.is_empty() {
        return String::from("-");
    }
    names.join(", ")
}

fn one_line(text: &str) -> String {
    let mut chars = text.chars();
    let mut line: String = chars.by_ref().take(SHOWN).collect();
    if chars.next().is_some() {
        line.push('…');
    }
    line
}

fn stamp(at_ms: i64) -> String {
    Timestamp::from_millisecond(at_ms)
        .map(|at| at.strftime("%Y-%m-%d %H:%M UTC").to_string())
        .unwrap_or_else(|_| String::from("-"))
}

fn thousands(count: u64) -> String {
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
#[path = "memory_cli.test.rs"]
mod tests;
