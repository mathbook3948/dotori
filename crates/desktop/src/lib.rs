//! How dotori reads the windows on a PC: which windows there are, and each window as its tree of
//! accessibility elements, written as text with an `[n]` on each element the owner can act on.
//!
//! The operating system's accessibility API is read in a helper process of its own that the
//! daemon starts for each request, so an app that hangs or answers with a huge tree is ended
//! with that process. The helper takes one [`Request`] on its input and writes one [`Answer`].
//! Windows of dotori itself, of password managers and of security prompts are never listed or
//! read.

#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
mod atspi;
mod blocked;
mod model;
mod native;
mod protocol;
mod summary;
mod walk;

use std::io;
use std::io::Read;
use std::io::Write;
use std::path::Path;

use blocked::Program;
use blocked::blocked;
use model::Limit;
use model::Node;
use model::Tree;
use summary::summarize;

pub use model::Window;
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

/// The environment variables the helper keeps, which say where the accessibility bus is.
pub const KEPT_ENVIRONMENT: &[&str] = &[
    "DBUS_SESSION_BUS_ADDRESS",
    "AT_SPI_BUS_ADDRESS",
    "XDG_RUNTIME_DIR",
];

pub(crate) trait Desktop {
    fn windows(&mut self) -> Result<Vec<(Window, Program)>, Failure>;

    fn read(&mut self, id: &str, budget: Budget) -> Result<(Node, Vec<Limit>), Failure>;
}

/// Serves one request as the helper process: reads it from `input` and writes the answer to
/// `output`.
pub fn serve(mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    let request: Request = read_message(&mut input)?;
    let own = std::env::current_exe().ok();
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
    match request {
        Request::List => Answer::Windows(
            listed
                .into_iter()
                .filter(|(_, program)| blocked(program, own).is_none())
                .map(|(window, _)| window)
                .collect(),
        ),
        Request::Read { window, budget } => {
            let Some((window, program)) = listed.into_iter().find(|(found, _)| found.id == window)
            else {
                return Answer::Failed(Failure::Gone);
            };
            if blocked(&program, own).is_some() {
                return Answer::Failed(Failure::Refused);
            }
            let budget = budget.held();
            match desktop.read(&window.id, budget) {
                Ok((root, cut)) => {
                    let tree = Tree { window, root, cut };
                    let summary = summarize(&tree, budget.text as usize);
                    Answer::Read {
                        window: tree.window,
                        summary,
                    }
                }
                Err(failure) => Answer::Failed(failure),
            }
        }
    }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
