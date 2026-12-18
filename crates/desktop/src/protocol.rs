use std::io;
use std::io::BufRead;
use std::io::Read;
use std::io::Write;

use serde::Deserialize;
use serde::Serialize;

use crate::model::Action;
use crate::model::Spot;
use crate::model::Target;
use crate::model::Window;
use crate::picture::Around;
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
    /// Do `action` to the element `target` names in the window with this id, shown by
    /// `program`, then read the window again within `budget`.
    Act {
        window: String,
        program: String,
        target: Target,
        action: Action,
        budget: Budget,
    },
    /// Click `times` times, once or twice, at `spot` in a picture of the window with this id,
    /// shown by `program`, only while the window sits where it did in the picture and shows
    /// `around` the point what the picture showed, then read the window again within `budget`.
    Click {
        window: String,
        program: String,
        spot: Spot,
        around: Around,
        times: u8,
        budget: Budget,
    },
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
    /// The action was done, and the window as it reads after it.
    Acted {
        window: Window,
        summary: Summary,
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
    /// The window belongs to a terminal, which is read but never acted on.
    ReadOnly,
    /// The element the action names is not there, or something else sits where it was, as when
    /// the window changed since it was read.
    Changed,
    /// The element takes a password, which is never set.
    Secret,
    /// The element has no way to take this action, and why.
    NoAction(String),
    /// Which program shows the window is unknown, so nothing is done to it.
    Unidentified,
    /// The app was asked to take the action but did not answer in time, as when a press opens a
    /// dialog that waits for the owner, so the action may have been taken.
    Unanswered,
    /// The app did not answer in time, as when it is busy or still starting, so the window was
    /// not read and nothing was done to it.
    Busy,
    /// The window's app runs with more rights than dotori, as administrator or as another user, so
    /// the operating system keeps dotori from acting on it.
    Elevated,
    /// The owner was typing or holding a mouse button on the PC, so nothing was done, as the act
    /// could land between their keystrokes or in the middle of a drag.
    OwnerUsing,
    /// The window moved or changed size since the picture a click was aimed in, so nothing was
    /// clicked.
    Moved,
    /// What the window shows around the point of a click changed since its picture, as when a
    /// list scrolled, so nothing was clicked.
    Redrawn,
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
                "this PC cannot take pictures of its windows, as on a Wayland desktop, an X \
                 desktop without a compositing manager or macOS before 14; read the window as \
                 text instead",
            ),
            Self::ReadOnly => {
                String::from("this window belongs to a terminal, which is read but never acted on")
            }
            Self::Changed => String::from(
                "the element is no longer where the last reading saw it, as the window changed; \
                 read the window again and use the new number",
            ),
            Self::Secret => String::from("this element takes a password, which is never set"),
            Self::NoAction(why) => why.clone(),
            Self::Unidentified => String::from(
                "which program shows this window is unknown, so dotori does not act on it",
            ),
            Self::Unanswered => String::from(
                "the app was asked but did not answer in time, as when the press opened a dialog \
                 that waits for the owner, so it may have been done; read the window again before \
                 trying again",
            ),
            Self::Busy => String::from(
                "the app did not answer in time, as when it is busy or still starting, so nothing \
                 was read or done; ask again in a moment",
            ),
            Self::Elevated => String::from(
                "this window's app runs with more rights than dotori, as administrator or as \
                 another user, and Windows keeps dotori from acting on it; tell the owner which \
                 step to do themselves",
            ),
            Self::OwnerUsing => String::from(
                "the owner was typing or holding a mouse button on this PC, so nothing was done; \
                 the owner may be doing it themselves, so read what they said, or ask, before \
                 trying again",
            ),
            Self::Moved => String::from(
                "the window moved or changed size since its picture was taken, so nothing was \
                 clicked; take a new picture and aim in it",
            ),
            Self::Redrawn => String::from(
                "what the window shows around the point changed since its picture was taken, so \
                 nothing was clicked; take a new picture and aim in it",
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
