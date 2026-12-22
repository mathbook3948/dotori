use std::collections::BTreeSet;

use regex::Regex;
use regex::RegexBuilder;

use super::DocumentInput;
use super::SHOWN;
use super::Start;
use super::pages::Source;
use super::pages_in;
use super::window::lines;

const MATCHES: usize = 100;
const MOST_MATCHES: usize = 1000;
const MOST_CONTEXT: usize = 20;
const PATTERN: usize = 1024 * 1024;

/// The lines from `input`'s start to the end of the document that match `pattern`, each named
/// by its page and its line in that page, with `context` lines around them.
pub(crate) fn find(
    pages: &mut impl Source,
    shown: &str,
    pattern: &str,
    input: &DocumentInput,
) -> Result<String, String> {
    let wanted = matcher(pattern, input)?;
    let Start {
        count,
        page: start_page,
        offset,
    } = match Start::of(pages, shown, input)? {
        Ok(start) => start,
        Err(empty) => return Ok(empty),
    };
    let most = input.limit.unwrap_or(MATCHES).clamp(1, MOST_MATCHES);
    let context = input.context.unwrap_or(0).min(MOST_CONTEXT);
    let mut out = String::new();
    let mut found = 0;
    let mut next = None;
    let mut later = None;
    let mut stopped = None;
    'pages: for number in start_page..=count {
        let text = match pages.page(number) {
            Ok(Some(text)) => text,
            Ok(None) => {
                later = Some(number);
                break;
            }
            Err(why) => {
                stopped = Some((number, why));
                break;
            }
        };
        let page: Vec<&str> = lines(&text).collect();
        let first = if number == start_page { offset } else { 1 };
        let mut shown_here = BTreeSet::new();
        let mut last = None;
        for (at, line) in page.iter().enumerate().skip(first - 1) {
            if !wanted.is_match(line) {
                continue;
            }
            if found == most || out.len() >= SHOWN {
                next = Some((number, at + 1));
                break 'pages;
            }
            found += 1;
            let from = at.saturating_sub(context).max(first - 1);
            let to = (at + context).min(page.len() - 1);
            for (near, text) in page.iter().enumerate().take(to + 1).skip(from) {
                if !shown_here.insert(near) {
                    continue;
                }
                if last.is_some_and(|last| near > last + 1) || (last.is_none() && !out.is_empty()) {
                    out.push_str("--\n");
                }
                let mark = if near == at || wanted.is_match(text) {
                    ':'
                } else {
                    '-'
                };
                out.push_str(&format!("{number}쪽 {}줄{mark} {text}\n", near + 1));
                last = Some(near);
            }
        }
    }
    if found == 0 && stopped.is_none() && later.is_none() {
        let from = if start_page == 1 && offset == 1 {
            String::new()
        } else {
            format!(" from line {offset} of page {start_page} on")
        };
        return Ok(format!(
            "no line of {shown}{from} matches `{pattern}`; it has {}",
            pages_in(count)
        ));
    }
    if let (Some((number, why)), 0) = (&stopped, found) {
        return Err(format!("page {number}: {why}"));
    }
    if let Some(number) = later {
        out.push_str(&format!(
            "({} before page {number} of {count}; find on with page {number})\n",
            matches(found)
        ));
        return Ok(out);
    }
    out.push_str(&match (next, stopped) {
        (_, Some((number, why))) => format!(
            "(searching stopped at page {number}: {why}; {} before it)\n",
            matches(found)
        ),
        (Some((number, line)), None) => {
            format!("(the first {found} matches; find on with page {number}, offset {line})\n")
        }
        (None, None) => format!("({} in {})\n", matches(found), pages_in(count)),
    });
    Ok(out)
}

fn matches(found: usize) -> String {
    if found == 1 {
        String::from("1 match")
    } else {
        format!("{found} matches")
    }
}

fn matcher(pattern: &str, input: &DocumentInput) -> Result<Regex, String> {
    if pattern.is_empty() {
        return Err(String::from("`find` is empty"));
    }
    let pattern = if input.literal {
        regex::escape(pattern)
    } else {
        pattern.to_owned()
    };
    RegexBuilder::new(&pattern)
        .case_insensitive(input.ignore_case)
        .size_limit(PATTERN)
        .build()
        .map_err(|error| format!("`find` is not a regular expression this reads: {error}"))
}

#[cfg(test)]
#[path = "find.test.rs"]
mod tests;
