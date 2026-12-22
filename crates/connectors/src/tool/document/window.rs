use super::DocumentInput;
use super::LINE;
use super::SHOWN;
use super::Start;
use super::pages::Source;
use super::pages_in;

const LINES: usize = 2000;

/// The lines `input` asks for, with a marker where each page starts and where to read on.
pub(crate) fn window(
    pages: &mut impl Source,
    shown: &str,
    input: &DocumentInput,
) -> Result<String, String> {
    let Start {
        count,
        page: start_page,
        offset,
    } = match Start::of(pages, shown, input)? {
        Ok(start) => start,
        Err(empty) => return Ok(empty),
    };
    let limit = input.limit.unwrap_or(LINES).clamp(1, LINES);
    let mut out = String::new();
    let mut lines_shown = 0;
    let mut written = false;
    let mut counted = 0usize;
    let mut next = None;
    let mut stopped = None;
    'pages: for number in start_page..=count {
        let text = match pages.page(number) {
            Ok(Some(text)) => text,
            Ok(None) => {
                next = Some((number, offset.saturating_sub(counted).max(1)));
                break;
            }
            Err(why) if lines_shown > 0 => {
                stopped = Some((number, why));
                break;
            }
            Err(why) => return Err(why),
        };
        if counted + 1 >= offset {
            if lines_shown >= limit || out.len() >= SHOWN {
                next = Some((number, 1));
                break;
            }
            out.push_str(&format!("--- {number}쪽 ---\n"));
        }
        for (at, line) in lines(&text).enumerate() {
            counted += 1;
            if counted < offset {
                continue;
            }
            if at > 0 && lines_shown == 0 && out.is_empty() {
                out.push_str(&format!("--- {number}쪽 {}줄부터 ---\n", at + 1));
            }
            if lines_shown >= limit || (lines_shown > 0 && out.len() + line.len() >= SHOWN) {
                next = Some((number, at + 1));
                break 'pages;
            }
            out.push_str(line);
            out.push('\n');
            lines_shown += 1;
            written |= !line.trim().is_empty();
        }
    }
    if !written && next.is_none() && stopped.is_none() {
        return Ok(if start_page == 1 && offset == 1 {
            format!(
                "{shown} has no text in its {}, as when its pages are blank or pictures of no text",
                pages_in(count)
            )
        } else {
            format!(
                "{shown} has no text from line {offset} of page {start_page} on; it has {}",
                pages_in(count)
            )
        });
    }
    out.push_str(&match (next, stopped) {
        (_, Some((number, why))) => format!(
            "(reading stopped at page {number}: {why}; {} in all)\n",
            pages_in(count)
        ),
        (Some((number, 1)), None) => {
            format!("({} in all; read on with page {number})\n", pages_in(count))
        }
        (Some((number, line)), None) => {
            format!(
                "({} in all; read on with page {number}, offset {line})\n",
                pages_in(count)
            )
        }
        (None, None) => format!("(the end; {} in all)\n", pages_in(count)),
    });
    Ok(out)
}

pub(crate) fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().flat_map(|line| {
        let mut rest = line;
        let mut first = true;
        std::iter::from_fn(move || {
            if rest.is_empty() && !first {
                return None;
            }
            first = false;
            let cut = rest
                .char_indices()
                .nth(LINE)
                .map_or(rest.len(), |(at, _)| at);
            let (part, after) = rest.split_at(cut);
            rest = after;
            Some(part)
        })
    })
}

#[cfg(test)]
#[path = "window.test.rs"]
mod tests;
