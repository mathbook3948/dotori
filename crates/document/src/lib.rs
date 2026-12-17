//! What dotori knows about document files: telling what a file is from its content, where it
//! keeps the files the model reads, and the parser process that turns a PDF, DOCX, or DOC
//! document into Markdown page by page.
//!
//! The parser runs in a process of its own that the reader starts for each read, so a file that
//! makes a parser spin or grow is ended with that process. The reader sends the file and then
//! asks for pages one at a time, so a PDF is parsed only as far as the reader needs.

#![forbid(unsafe_code)]

pub mod kept;
mod parse;
mod protocol;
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
pub const PARSERS: &str = "pdfleaf 0.1.17, docxleaf 0.2.4";

/// The most memory the parser process takes, in bytes, past which it ends.
pub const MEMORY: u64 = 1024 * 1024 * 1024;

/// A document format dotori reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Pdf,
    Docx,
    Doc,
}

impl Format {
    /// The format's name, as the model reads it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Docx => "DOCX",
            Self::Doc => "DOC",
        }
    }

    /// The file name extension for a file in this format.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Doc => "doc",
        }
    }

    /// Whether the parser renders the whole document at once, so every page comes as cheaply as
    /// one, rather than parsing each page on its own.
    #[must_use]
    pub fn whole(self) -> bool {
        matches!(self, Self::Docx | Self::Doc)
    }

    fn code(self) -> u8 {
        match self {
            Self::Pdf => b'p',
            Self::Docx => b'd',
            Self::Doc => b'w',
        }
    }

    fn from_code(code: u8) -> Option<Self> {
        match code {
            b'p' => Some(Self::Pdf),
            b'd' => Some(Self::Docx),
            b'w' => Some(Self::Doc),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
