//! Where the hub keeps the book of approved PCs, the invite and which PCs are linked between
//! runs, and a keeper that lasts only as long as the process.

use std::sync::Mutex;

use dotori_link::SECRET;
use dotori_link::wire::Generation;
use dotori_secret::Secret;

use crate::peer::Book;
use crate::peer::Invite;

use super::Seen;

/// Where this PC keeps what the hub needs between runs: the book of approved PCs, the invite it
/// handed out, and which PCs are linked now, for the settings window. Other processes of this PC
/// read and change them too.
pub trait Keep: Send + Sync + std::fmt::Debug {
    /// The book of approved PCs, empty before the first.
    fn book(&self) -> Result<Book, String>;

    /// Changes the book with `edit` while no other process changes it. Gives the book when
    /// `edit` says it changed.
    fn edit_book(&self, edit: &mut dyn FnMut(&mut Book) -> bool) -> Result<Option<Book>, String>;

    /// The generation of the data this PC holds.
    fn generation(&self) -> Result<Generation, String>;

    /// Counts the data this PC holds as `generation`, as a PC that joins another with no data of
    /// its own yet. A PC that has data, or counts it as a later one, leaves it as it is: it starts
    /// over once it meets a PC of a later generation.
    fn adopt(&self, generation: &Generation) -> Result<(), String>;

    /// The invite this PC handed out, while there is one.
    fn invite(&self) -> Option<Invite>;

    /// Keeps `invite` in place of any other.
    fn put_invite(&self, invite: &Invite) -> Result<(), String>;

    /// Hands out a new invite, good until `until`, and gives its secret for the code.
    fn open_invite(&self, until: u64) -> Result<Secret<[u8; SECRET]>, String> {
        let (invite, secret) = Invite::new(until)?;
        self.put_invite(&invite)?;
        Ok(secret)
    }

    /// Drops the invite, once the owner took it back or it failed to open.
    fn close_invite(&self);

    /// Drops the invite once a device joined with it. A keeper that opened a way in only for
    /// the invite leaves that way open here, since the device comes back the same way.
    fn spend_invite(&self) {
        self.close_invite();
    }

    /// Which PCs were linked when the hub last said.
    fn seen(&self) -> Seen;

    /// Keeps `seen` in place of what was there. Only the hub writes it, so it is replaced whole.
    fn keep_seen(&self, seen: &Seen) -> Result<(), String>;
}

/// A [`Keep`] that lasts only as long as the process, for a PC that keeps nothing between runs.
#[derive(Debug, Default)]
pub struct KeptInMemory {
    book: Mutex<Book>,
    generation: Mutex<Generation>,
    invite: Mutex<Option<Invite>>,
    seen: Mutex<Seen>,
}

impl Keep for KeptInMemory {
    fn book(&self) -> Result<Book, String> {
        Ok(self.book.lock().expect("unpoisoned").clone())
    }

    fn edit_book(&self, edit: &mut dyn FnMut(&mut Book) -> bool) -> Result<Option<Book>, String> {
        let mut book = self.book.lock().expect("unpoisoned");
        Ok(edit(&mut book).then(|| book.clone()))
    }

    fn generation(&self) -> Result<Generation, String> {
        Ok(self.generation.lock().expect("unpoisoned").clone())
    }

    fn adopt(&self, generation: &Generation) -> Result<(), String> {
        let mut ours = self.generation.lock().expect("unpoisoned");
        if *generation > *ours {
            ours.clone_from(generation);
        }
        Ok(())
    }

    fn invite(&self) -> Option<Invite> {
        self.invite.lock().expect("unpoisoned").clone()
    }

    fn put_invite(&self, invite: &Invite) -> Result<(), String> {
        *self.invite.lock().expect("unpoisoned") = Some(invite.clone());
        Ok(())
    }

    fn close_invite(&self) {
        *self.invite.lock().expect("unpoisoned") = None;
    }

    fn seen(&self) -> Seen {
        self.seen.lock().expect("unpoisoned").clone()
    }

    fn keep_seen(&self, seen: &Seen) -> Result<(), String> {
        self.seen.lock().expect("unpoisoned").clone_from(seen);
        Ok(())
    }
}
