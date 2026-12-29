//! What dotori knows about document files: telling what a file is from its content, where it
//! keeps the files the model reads, and the parser process that turns a PDF, DOCX, DOC, HWP, or
//! HWPX document into Markdown page by page, reading the text of a scanned page from its picture.
//!
//! The parser runs in a process of its own that the reader starts for each read, so a file that
//! makes a parser spin or grow is ended with that process. The reader sends the file and then
//! asks for pages one at a time, so a PDF is parsed only as far as the reader needs.

#![forbid(unsafe_code)]

pub mod kept;
mod parse;
mod protocol;
pub mod received;
mod sniff;

pub use parse::serve;
pub use protocol::Answer;
pub use protocol::MAX_FILE;
pub use protocol::MAX_TEXT;
pub use protocol::ask_page;
pub use protocol::read_answer;
pub use protocol::send_file;
pub use sniff::Kind;
pub use sniff::sniff;

/// The parsers and their versions, which name what a page parsed before was parsed with, so a
/// newer parser reads a file again instead of reusing the old result.
pub const PARSERS: &str = "pdfleaf 0.1.25 with ocrleaf 0.1.5, docxleaf 0.2.4, hwpleaf 0.2.1";

/// The most memory the parser process takes, in bytes, past which it ends.
pub const MEMORY: u64 = 1024 * 1024 * 1024;

/// A document format dotori reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Pdf,
    Docx,
    Doc,
    Hwp,
    Hwpx,
}

impl Format {
    /// Every format dotori reads.
    pub const ALL: [Self; 5] = [Self::Pdf, Self::Docx, Self::Doc, Self::Hwp, Self::Hwpx];

    /// The names of every format, as the model reads them in a list such as "PDF, DOCX, or DOC".
    #[must_use]
    pub fn listed() -> String {
        let names: Vec<&str> = Self::ALL.iter().map(|format| format.name()).collect();
        match names.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{}, or {last}", rest.join(", ")),
            _ => names.concat(),
        }
    }

    /// The format's name, as the model reads it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Docx => "DOCX",
            Self::Doc => "DOC",
            Self::Hwp => "HWP",
            Self::Hwpx => "HWPX",
        }
    }

    /// The file name extension for a file in this format.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Doc => "doc",
            Self::Hwp => "hwp",
            Self::Hwpx => "hwpx",
        }
    }

    /// Whether the parser renders the whole document at once, so every page comes as cheaply as
    /// one, rather than parsing each page on its own.
    #[must_use]
    pub fn whole(self) -> bool {
        !matches!(self, Self::Pdf)
    }

    fn code(self) -> u8 {
        match self {
            Self::Pdf => b'p',
            Self::Docx => b'd',
            Self::Doc => b'w',
            Self::Hwp => b'h',
            Self::Hwpx => b'x',
        }
    }

    fn from_code(code: u8) -> Option<Self> {
        match code {
            b'p' => Some(Self::Pdf),
            b'd' => Some(Self::Docx),
            b'w' => Some(Self::Doc),
            b'h' => Some(Self::Hwp),
            b'x' => Some(Self::Hwpx),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
