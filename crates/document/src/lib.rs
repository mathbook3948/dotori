//! What dotori knows about document files: telling what a file is from its content, and the
//! parser process that turns a PDF or DOCX document into Markdown page by page.
//!
//! The parser runs in a process of its own that the reader starts for each read, so a file that
//! makes a parser spin or grow is ended with that process. The reader sends the file and then
//! asks for pages one at a time, so a PDF is parsed only as far as the reader needs.

#![forbid(unsafe_code)]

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
pub const PARSERS: &str = "pdfleaf 0.1.1, docxleaf 0.1.3";

/// The most memory the parser process takes, in bytes, past which it ends.
pub const MEMORY: u64 = 1024 * 1024 * 1024;

const RESERVE: &str = "MIMALLOC_RESERVE_OS_MEMORY";
const ONLY_RESERVED: &str = "MIMALLOC_DISALLOW_OS_ALLOC";

/// A document format dotori reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Pdf,
    Docx,
}

impl Format {
    /// The format's name, as the model reads it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Docx => "DOCX",
        }
    }

    /// The file name extension for a file in this format.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
        }
    }

    /// Whether the parser renders the whole document at once, so every page comes as cheaply as
    /// one, rather than parsing each page on its own.
    #[must_use]
    pub fn whole(self) -> bool {
        matches!(self, Self::Docx)
    }

    fn code(self) -> u8 {
        match self {
            Self::Pdf => b'p',
            Self::Docx => b'd',
        }
    }

    fn from_code(code: u8) -> Option<Self> {
        match code {
            b'p' => Some(Self::Pdf),
            b'd' => Some(Self::Docx),
            _ => None,
        }
    }
}

/// The environment the parser process starts with to take at most `memory` bytes: mimalloc
/// reserves that much up front and takes nothing more from the operating system, so an
/// allocation past it fails and the process ends.
#[must_use]
pub fn memory_cap(memory: u64) -> [(&'static str, String); 2] {
    [
        (RESERVE, format!("{}KiB", memory.div_ceil(1024))),
        (ONLY_RESERVED, String::from("1")),
    ]
}

/// Whether this process started with an environment [`memory_cap`] gives, so the parser may run
/// in it.
#[must_use]
pub fn memory_capped() -> bool {
    std::env::var(ONLY_RESERVED).is_ok_and(|only| only == "1")
        && std::env::var(RESERVE).is_ok_and(|reserve| {
            reserve
                .strip_suffix("KiB")
                .and_then(|kib| kib.parse::<u64>().ok())
                .is_some_and(|kib| kib > 0)
        })
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
