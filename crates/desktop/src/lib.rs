//! How dotori reads the windows on a PC: which windows there are, and each window as its tree of
//! accessibility elements, written as text with an `[n]` on each element the owner can act on.
//! It also acts on one such element, found again by where the reading saw it, and never on a
//! terminal or a password field.
//!
//! The operating system's accessibility API is read in a helper process of its own that the
//! daemon starts for each request, so an app that hangs or answers with a huge tree is ended
//! with that process. The helper takes one [`Request`] on its input and writes one [`Answer`].
//! Windows of dotori itself, of password managers and of security prompts are never listed or
//! read.

#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_methods,
        reason = "tests start programs as they are, with no window to keep closed"
    )
)]

mod act;
#[cfg(target_os = "linux")]
mod atspi;
mod blocked;
mod model;
mod native;
mod picture;
mod protocol;
mod summary;
mod walk;
#[cfg(target_os = "linux")]
mod x11;

use std::io;
use std::io::Read;
use std::io::Write;
use std::path::Path;

use blocked::Program;
use blocked::blocked;
use blocked::terminal;
use dotori_native::desktop::Pixels;
use model::Limit;
use model::Node;
use model::Tree;
use summary::summarize;

pub use model::Action;
pub use model::Frame;
pub use model::Key;
pub use model::Near;
pub use model::Role;
pub use model::Spot;
pub use model::Step;
pub use model::Target;
pub use model::Window;
pub use picture::AROUND;
pub use picture::Around;
pub use picture::Format;
pub use picture::LONG_EDGE;
pub use picture::MOST_BYTES;
pub use picture::MOST_TOKENS;
pub use picture::Shot;
pub use picture::around;
pub use picture::fit;
pub use picture::tokens;
pub use protocol::Answer;
pub use protocol::Failure;
pub use protocol::MAX_MESSAGE;
pub use protocol::Request;
pub use protocol::read_message;
pub use protocol::write_message;
pub use summary::Summary;
pub use walk::Budget;

/// The most memory the helper process allocates itself, in bytes, past which it ends.
pub const MEMORY: u64 = 512 * 1024 * 1024;

/// The most memory the helper process takes in all, in bytes, what the operating system
/// allocates for it included, where the operating system can hold a process to that.
pub const PROCESS_MEMORY: u64 = 2 * MEMORY;

/// The environment variables the helper keeps, which say where the accessibility bus and the
/// display are.
pub const KEPT_ENVIRONMENT: &[&str] = &[
    "DBUS_SESSION_BUS_ADDRESS",
    "AT_SPI_BUS_ADDRESS",
    "XDG_RUNTIME_DIR",
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
];

pub(crate) trait Desktop {
    fn windows(&mut self) -> Result<Vec<(Window, Program)>, Failure>;

    fn read(&mut self, id: &str, budget: Budget) -> Result<(Node, Vec<Limit>), Failure>;

    fn capture(&mut self, window: &Window) -> Result<Pixels, Failure>;

    /// Whether the owner is typing or holding a mouse button on this PC now, as far as it can
    /// tell.
    fn owner_using(&mut self) -> bool;

    /// Whether the app that shows `window` runs above dotori, as one run as administrator, so
    /// the operating system keeps dotori from acting on it.
    fn runs_above(&mut self, window: &Window) -> bool;

    /// Does `action` to the element `target` names in the window with `id`, and waits a moment
    /// for the app to show what it did.
    fn act(&mut self, id: &str, target: &Target, action: &Action) -> Result<(), Failure>;

    /// Where `window` sits on screen now.
    fn frame(&mut self, window: &Window) -> Result<Frame, Failure>;

    /// Clicks `times` times at the point `at` on screen, where `window` shows, and waits a moment
    /// for the app to show what it did.
    fn click(&mut self, window: &Window, at: (i32, i32), times: usize) -> Result<(), Failure>;
}

/// Serves one request as the helper process: reads it from `input` and writes the answer to
/// `output`.
pub fn serve(mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    let request: Request = read_message(&mut input)?;
    let own = dotori_native::own_program().ok();
    let answer = answer(&mut here(), own.as_deref(), request);
    write_message(&mut output, &answer)
}

#[cfg(target_os = "linux")]
fn here() -> atspi::Atspi {
    atspi::Atspi::default()
}

#[cfg(not(target_os = "linux"))]
fn here() -> native::Native {
    native::Native
}

fn answer(desktop: &mut impl Desktop, own: Option<&Path>, request: Request) -> Answer {
    let listed = match desktop.windows() {
        Ok(listed) => listed,
        Err(failure) => return Answer::Failed(failure),
    };
    let answered = match request {
        Request::List => Ok(Answer::Windows(
            listed
                .into_iter()
                .filter(|(_, program)| blocked(program, own).is_none())
                .map(|(window, _)| window)
                .collect(),
        )),
        Request::Read { window, budget } => open(listed, &window, own)
            .and_then(|(window, _)| read(desktop, window, budget.held()))
            .map(|(window, summary)| Answer::Read { window, summary }),
        Request::Capture { window } => open(listed, &window, own).and_then(|(window, _)| {
            let picture = picture::shot(desktop.capture(&window)?)?;
            Ok(Answer::Captured { window, picture })
        }),
        Request::Act {
            window,
            program,
            target,
            action,
            budget,
        } => actable(desktop, listed, &window, &program, own).and_then(|window| {
            desktop.act(&window.id, &target, &action)?;
            reread(desktop, window, budget)
        }),
        Request::Click {
            window,
            program,
            spot,
            around,
            times,
            budget,
        } => actable(desktop, listed, &window, &program, own).and_then(|window| {
            if desktop.frame(&window)? != spot.frame {
                return Err(Failure::Moved);
            }
            let at = spot.on_screen().ok_or_else(|| {
                Failure::NoAction(String::from(
                    "the point is outside the window's picture, so nothing was clicked",
                ))
            })?;
            if picture::redrawn(desktop.capture(&window)?, &spot, &around)? {
                return Err(Failure::Redrawn);
            }
            desktop.click(&window, at, usize::from(times.clamp(1, 2)))?;
            reread(desktop, window, budget)
        }),
    };
    answered.unwrap_or_else(Answer::Failed)
}

fn actable(
    desktop: &mut impl Desktop,
    listed: Vec<(Window, Program)>,
    id: &str,
    shown_by: &str,
    own: Option<&Path>,
) -> Result<Window, Failure> {
    let (window, program) = open(listed, id, own)?;
    if window.program.is_empty() {
        return Err(Failure::Unidentified);
    }
    if window.program != shown_by {
        return Err(Failure::Gone);
    }
    if terminal(&program) {
        return Err(Failure::ReadOnly);
    }
    if desktop.runs_above(&window) {
        return Err(Failure::Elevated);
    }
    if desktop.owner_using() {
        return Err(Failure::OwnerUsing);
    }
    Ok(window)
}

fn reread(desktop: &mut impl Desktop, window: Window, budget: Budget) -> Result<Answer, Failure> {
    let (window, summary) =
        read(desktop, window, budget.held()).map_err(|failure| match failure {
            Failure::Busy => Failure::Unanswered,
            failure => failure,
        })?;
    Ok(Answer::Acted { window, summary })
}

fn open(
    listed: Vec<(Window, Program)>,
    id: &str,
    own: Option<&Path>,
) -> Result<(Window, Program), Failure> {
    let (window, program) = listed
        .into_iter()
        .find(|(found, _)| found.id == id)
        .ok_or(Failure::Gone)?;
    match blocked(&program, own) {
        Some(_) => Err(Failure::Refused),
        None => Ok((window, program)),
    }
}

fn read(
    desktop: &mut impl Desktop,
    window: Window,
    budget: Budget,
) -> Result<(Window, Summary), Failure> {
    let (root, cut) = desktop.read(&window.id, budget)?;
    let tree = Tree { window, root, cut };
    let summary = summarize(&tree, budget.text as usize);
    Ok((tree.window, summary))
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
