//! A chat window in a web page. It joins and opens lines as [`crate::away`] does, but the page
//! carries its bytes over a WebSocket, so sending, waiting and timing are left to the page.

use serde_json::Value;

use crate::Identity;
use crate::KEY;
use crate::talk::Dialing;
use crate::talk::Frames;
use crate::talk::Hello;
use crate::talk::MESSAGE_LONGEST;
use crate::talk::PING_MESSAGE;
use crate::talk::Pieces;
use crate::talk::Refused;
use crate::talk::Start;
use crate::talk::Talk;
use crate::window::FromWindow;
use crate::window::ToWindow;

/// What the device id of a page in a browser starts with, which tells it from the phone app.
pub const PAGE_DEVICE: &str = "web-";

/// One line from this window to a PC. Everything it wants sent waits in [`Window::take`], from
/// the bytes that open the line on.
#[derive(Debug)]
pub struct Window {
    stage: Stage,
    frames: Frames,
    outgoing: Vec<u8>,
}

#[derive(Debug)]
enum Stage {
    Dialing(Dialing),
    Open(Talk),
    Over,
}

impl Window {
    /// Starts a line to the PC with `key`, or joins the owner's PCs through it with an invite. A
    /// PC that lets this window join hangs up once it approved it.
    pub fn start(
        identity: &Identity,
        hello: &Hello,
        key: &[u8; KEY],
        start: Start,
    ) -> Result<Self, Refused> {
        let (dialing, opening) = Dialing::start(identity, key, start, &hello.as_window())?;
        Ok(Self {
            stage: Stage::Dialing(dialing),
            frames: Frames::default(),
            outgoing: opening,
        })
    }

    /// The bytes to send now, in order. Each is given once.
    pub fn take(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.outgoing)
    }

    /// What the PC said about itself, once the line is open.
    pub fn answered(&self) -> Option<&Hello> {
        match &self.stage {
            Stage::Open(talk) => Some(&talk.hello),
            Stage::Dialing(_) | Stage::Over => None,
        }
    }

    /// Takes bytes from the PC, cut anywhere, and gives the lines they complete. A line this
    /// build does not know is passed over. After an error the line is over.
    pub fn hear(&mut self, bytes: &[u8]) -> Result<Vec<ToWindow>, Refused> {
        if matches!(self.stage, Stage::Over) {
            return Err(Refused::from("the line is over"));
        }
        self.frames.add(bytes);
        let mut heard = Vec::new();
        while let Some(frame) = self.frames.next() {
            let line = self.hear_frame(&frame)?;
            heard.extend(line.and_then(|line| serde_json::from_value(line).ok()));
        }
        Ok(heard)
    }

    fn hear_frame(&mut self, frame: &[u8]) -> Result<Option<Value>, Refused> {
        match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Dialing(dialing) => {
                let (talk, confirming) = dialing.answered(frame)?;
                self.outgoing.extend(confirming);
                self.stage = Stage::Open(talk);
                Ok(None)
            }
            Stage::Open(mut talk) => {
                let heard = talk.hear(frame)?;
                self.stage = Stage::Open(talk);
                Ok(heard)
            }
            Stage::Over => Err(Refused::from("the line is over")),
        }
    }

    /// Says `line` to the PC, and says whether it goes out.
    pub fn say(&mut self, line: &FromWindow) -> bool {
        serde_json::to_vec(line).is_ok_and(|line| self.send(&line))
    }

    /// Tells the PC this window is still there, which a quiet line needs before the PC closes it.
    pub fn ping(&mut self) -> bool {
        self.send(PING_MESSAGE)
    }

    fn send(&mut self, message: &[u8]) -> bool {
        let Stage::Open(talk) = &mut self.stage else {
            return false;
        };
        if message.len() > MESSAGE_LONGEST {
            return false;
        }
        let mut pieces = Pieces::of(message);
        while !pieces.done() {
            let Ok(frame) = talk.say(&mut pieces) else {
                self.stage = Stage::Over;
                return false;
            };
            self.outgoing.extend(frame);
        }
        true
    }
}

#[cfg(test)]
#[path = "page.test.rs"]
mod tests;
