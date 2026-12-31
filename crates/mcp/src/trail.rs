//! The footprints the browser leaves: for each call to `read_page` or `run_in_browser`, and for
//! each time the owner takes the browser over and gives it back, a line about what happened on
//! which site. The PC's daemon reads them later to learn how a site is used. Only what the
//! browser already let the model see is kept, and a code or address that holds a hidden value
//! is not.

use dotori_core::clock::now_ms;

/// The tool name of a footprint for the owner taking the browser over.
pub const TAKEOVER: &str = "owner_takeover";
/// The tool name of a footprint for the owner giving the browser back.
pub const RETURN: &str = "owner_return";
/// How long a footprint is kept, in milliseconds.
pub const KEPT_FOR_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// The most bytes of a result that are kept.
pub const RESULT_BYTES: usize = 2048;

/// One thing that happened in the browser, on the site at `origin` as the page stood after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Footprint {
    pub origin: String,
    pub at_ms: i64,
    /// `read_page`, `run_in_browser`, [`TAKEOVER`] or [`RETURN`].
    pub tool: String,
    /// The code `run_in_browser` ran or the address `read_page` opened, left out when it held a
    /// hidden value.
    pub input: Option<String>,
    pub ok: bool,
    /// The first part of what the model was shown, left out when dotori withheld the result.
    pub result: Option<String>,
    /// Whether the result came with the line that names the site's skill.
    pub skilled: bool,
}

impl Footprint {
    /// A footprint of the owner's hold on the browser.
    pub fn owner(origin: &str, tool: &str) -> Self {
        Self {
            origin: origin.to_owned(),
            at_ms: now_ms(),
            tool: tool.to_owned(),
            input: None,
            ok: true,
            result: None,
            skilled: false,
        }
    }
}

/// How a page of a site stood in the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// It showed itself.
    Open,
    /// The owner's login was typed there.
    LoggedIn,
    /// It asked for a login, or refused to show itself without one.
    Shut,
}

/// Where footprints are kept. It is the PC's own store, and only this PC's browser writes there.
pub trait Trail: Send + Sync + std::fmt::Debug {
    /// Keeps `footprint`, and forgets those older than [`KEPT_FOR_MS`].
    fn step(&self, footprint: &Footprint) -> Result<(), String>;

    /// Keeps how the page at `address` stood in this PC's browser at `at_ms`.
    fn saw(&self, address: &str, at_ms: i64, seen: Seen) -> Result<(), String>;
}

/// `text` cut to at most [`RESULT_BYTES`] bytes, at a character.
pub fn clipped(text: &str) -> String {
    let mut end = text.len().min(RESULT_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}
