use std::io;
use std::io::Read;
use std::io::Write;

use crate::Format;
use crate::protocol;
use crate::protocol::Answer;

const MARKER: &str = "<!-- page ";
const MARKER_END: &str = " -->";
const DOCX_PART: u64 = 128 * 1024 * 1024;
const DOCX_TOTAL: u64 = 256 * 1024 * 1024;
const DOCX_TREE: u64 = 512 * 1024 * 1024;
const HWP_STREAM: u64 = 128 * 1024 * 1024;
const HWP_TOTAL: u64 = 256 * 1024 * 1024;
const HWP_MEMORY: u64 = 512 * 1024 * 1024;

enum Opened {
    Pdf(Box<pdfleaf::Document>),
    Pages(Vec<String>),
}

/// Serves one read as the parser process: takes the file from `input`, answers with its page
/// count on `output`, and then answers each page asked for until `input` closes.
pub fn serve(mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    let (format, bytes) = protocol::read_file(&mut input)?;
    let opened = match open(format, bytes) {
        Ok(opened) => opened,
        Err(why) => return protocol::write_answer(&mut output, &Answer::Failed(why)),
    };
    let count = match &opened {
        Opened::Pdf(document) => document.page_count(),
        Opened::Pages(pages) => pages.len(),
    };
    let count = u32::try_from(count).unwrap_or(u32::MAX);
    protocol::write_answer(&mut output, &Answer::Opened(count))?;
    while let Some(number) = protocol::read_request(&mut input)? {
        let answer = match page(&opened, number, count) {
            Ok(text) => Answer::Page(text),
            Err(why) => Answer::Failed(why),
        };
        protocol::write_answer(&mut output, &answer)?;
    }
    Ok(())
}

fn open(format: Format, bytes: Vec<u8>) -> Result<Opened, String> {
    match format {
        Format::Pdf => pdfleaf::Document::from_bytes(bytes)
            .map(|document| Opened::Pdf(Box::new(document)))
            .map_err(|error| error.to_string()),
        Format::Docx | Format::Doc => {
            let mut limits = docxleaf::Limits::default();
            limits.max_part_bytes = DOCX_PART;
            limits.max_total_bytes = DOCX_TOTAL;
            limits.max_tree_bytes = DOCX_TREE;
            let options = docxleaf::Options::default().limits(limits);
            docxleaf::to_markdown_with(&bytes, &options)
                .map(|markdown| Opened::Pages(pages(&markdown)))
                .map_err(|error| error.to_string())
        }
        Format::Hwp | Format::Hwpx => {
            let mut limits = hwpleaf::Limits::default();
            limits.max_stream_bytes = HWP_STREAM;
            limits.max_total_bytes = HWP_TOTAL;
            limits.max_memory_bytes = HWP_MEMORY;
            let options = hwpleaf::Options::default().limits(limits);
            hwpleaf::to_markdown_with(&bytes, &options)
                .map(|markdown| Opened::Pages(pages(&markdown)))
                .map_err(|error| error.to_string())
        }
    }
}

fn page(opened: &Opened, number: u32, count: u32) -> Result<String, String> {
    if number == 0 || number > count {
        return Err(format!("there is no page {number} of {count}"));
    }
    let index = usize::try_from(number - 1).map_err(|error| error.to_string())?;
    match opened {
        Opened::Pdf(document) => document
            .markdown(index..=index)
            .map(|markdown| pages(&markdown).join("\n\n"))
            .map_err(|error| error.to_string()),
        Opened::Pages(pages) => Ok(pages.get(index).cloned().unwrap_or_default()),
    }
}

/// Splits Markdown at the parsers' `<!-- page N -->` markers into the text of each page, without
/// the markers and without blank lines at either end. A document without markers is one page,
/// and so is the text before the first marker when there is any.
pub(crate) fn pages(markdown: &str) -> Vec<String> {
    let mut pages = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut started = false;
    for line in markdown.lines() {
        if is_marker(line) {
            if started || current.iter().any(|line| !line.trim().is_empty()) {
                pages.push(trimmed(&current));
            }
            current.clear();
            started = true;
        } else {
            current.push(line);
        }
    }
    pages.push(trimmed(&current));
    pages
}

fn is_marker(line: &str) -> bool {
    line.strip_prefix(MARKER)
        .and_then(|rest| rest.strip_suffix(MARKER_END))
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

fn trimmed(lines: &[&str]) -> String {
    let written = |line: &&str| !line.trim().is_empty();
    let start = lines.iter().position(written).unwrap_or(lines.len());
    let end = lines.iter().rposition(written).map_or(start, |end| end + 1);
    lines[start..end].join("\n")
}

#[cfg(test)]
#[path = "parse.test.rs"]
mod tests;
