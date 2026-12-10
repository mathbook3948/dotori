use std::io;
use std::io::BufRead;
use std::io::Read;
use std::io::Write;

use serde::Deserialize;
use serde::Serialize;

use crate::model::Window;
use crate::picture::Shot;
use crate::summary::Summary;
use crate::walk::Budget;

/// The most bytes one request or answer may take.
pub const MAX_MESSAGE: u64 = 4 * 1024 * 1024;

/// What the helper process is asked to do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    /// List the windows on this PC.
    List,
    /// Read the window with this id as its tree of elements.
    Read { window: String, budget: Budget },
    /// Take a picture of the window with this id, scaled down and encoded.
    Capture { window: String },
}

/// What the helper process answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Answer {
    Windows(Vec<Window>),
    /// The window read and written as text within the budget asked for, so what crosses to
    /// the asker is bounded by the text it shows rather than by the size of the tree.
    Read {
        window: Window,
        summary: Summary,
    },
    /// The window's picture, bounded in size so the answer fits the message cap.
    Captured {
        window: Window,
        picture: Shot,
    },
    Failed(Failure),
}

/// Why the helper could not do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
    /// The operating system has not let dotori read other apps' windows; on macOS, dotori is
    /// not allowed under Accessibility.
    NotAllowed,
    /// No window has the id, as when it closed.
    Gone,
    /// The window belongs to dotori, a password manager, or a security prompt.
    Refused,
    /// The operating system has not let dotori take pictures of other apps' windows; on macOS,
    /// dotori is not allowed under Screen Recording.
    ScreenNotAllowed,
    /// This PC has no way to read windows.
    Unsupported,
    /// This PC can read its windows but not take pictures of them, as on Wayland, on an X
    /// display without a compositing manager, or on macOS before 14.
    NoCapture,
    /// Something else went wrong, and what.
    Other(String),
}

impl Failure {
    /// The failure as the model reads it.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::NotAllowed => String::from(
                "the operating system does not let dotori read other apps' windows; on macOS the \
                 owner allows dotori under System Settings > Privacy & Security > Accessibility",
            ),
            Self::Gone => String::from(
                "no window has this id now; it may have closed, so list the windows again",
            ),
            Self::Refused => String::from(
                "this window belongs to dotori, a password manager or a security prompt, which \
                 are never read",
            ),
            Self::ScreenNotAllowed => String::from(
                "the operating system does not let dotori take pictures of other apps' windows; \
                 on macOS the owner allows dotori under System Settings > Privacy & Security > \
                 Screen Recording",
            ),
            Self::Unsupported => String::from("this PC has no way to read its windows"),
            Self::NoCapture => String::from(
                "this PC cannot take pictures of its windows, as on a Wayland desktop, an X desktop \
                 without a compositing manager or macOS before 14; read the window as text \
                 instead",
            ),
            Self::Other(why) => why.clone(),
        }
    }
}

/// Writes `message` as one line of JSON.
pub fn write_message(to: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *to, message).map_err(io::Error::other)?;
    to.write_all(b"\n")?;
    to.flush()
}

/// Reads one line of JSON, refusing one longer than [`MAX_MESSAGE`] or one that does not parse
/// as a `T`.
pub fn read_message<T: for<'de> Deserialize<'de>>(from: &mut impl Read) -> io::Result<T> {
    let mut line = Vec::new();
    io::BufReader::new(from.take(MAX_MESSAGE + 1)).read_until(b'\n', &mut line)?;
    if line.len() as u64 > MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the message is longer than {MAX_MESSAGE} bytes"),
        ));
    }
    if line.last() != Some(&b'\n') {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    serde_json::from_slice(&line).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

#[cfg(test)]
#[path = "protocol.test.rs"]
mod tests;
