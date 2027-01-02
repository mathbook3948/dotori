//! The graph kept the same on the owner's PCs. One PC writes it and the others apply its
//! changes, which travel as bytes the caller carries. A PC whose graph cannot follow the writer's
//! takes a whole copy of it instead.

use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rhizodb::Changes;
use rhizodb::ErrorKind;
use rhizodb::History;
use rhizodb::Lineage;
use rhizodb::OpenOptions;
use rhizodb::Position;
use rhizodb::ReplicationFailure;
use rhizodb::Role;

use super::Memory;
use super::Part;
use super::graph::CACHE_BYTES;
use super::graph::Graph;
use super::graph::fail;

const CHANGES_BYTES: usize = 4 << 20;
const COPY_BUFFER: usize = 1 << 20;
const STEP_DOWN_WAIT: Duration = Duration::from_secs(5);
const PROMOTE_TRIES: usize = 3;
const ALONE: &str = "alone";

/// What a PC answers another that asks for the changes after its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The changes after that place, as bytes for [`Memory::apply`]. They hold nothing when the
    /// asker has every change.
    Changes(Vec<u8>),
    /// The asker holds changes this PC lacks, and this PC does not write the graph, so it has
    /// nothing to give.
    Behind,
    /// The asker's graph cannot follow this one and takes a whole copy, from
    /// [`Memory::copy_into`].
    Copy,
}

/// Where the graph is now and how many erasures it holds, for a writer to tell when it moved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    /// The graph's place as bytes.
    pub position: Vec<u8>,
    /// The place's number in the log.
    pub lsn: u64,
    /// How many times the writer erased something.
    pub erased: i64,
}

/// The number in the log of a place [`Memory::place`] gave.
pub fn lsn_of(position: &[u8]) -> Option<u64> {
    Position::from_bytes(position)
        .ok()
        .map(|position| position.lsn())
}

impl Memory {
    /// Whether this PC plays the writer of the graph now. It writes only while it also holds
    /// the right that [`Memory::write_only_while`] asks about.
    pub fn leads(&self) -> bool {
        *self.leading.borrow()
    }

    /// Waits until this PC plays the writer of the graph and holds the right to write it.
    pub async fn led(&self) {
        let mut leading = self.leading.subscribe();
        loop {
            let leads = *leading.borrow_and_update();
            if (leads && self.has_the_right()) || leading.changed().await.is_err() {
                return;
            }
        }
    }

    /// Tells memory that this PC holds the right to write again, after it was without it for so
    /// short a time that it never stopped playing the writer. What was passed over meanwhile
    /// goes on at once.
    pub fn right_is_back(&self) {
        self.leading.send_if_modified(|leads| *leads);
        self.wake_fill.notify_one();
    }

    /// Lets this PC write the graph only while `holds_the_right` says it may, asked at every
    /// write. A PC that lost the right while it still writes then fails at once, instead of
    /// writing past the PC that took over.
    pub fn write_only_while(&self, holds_the_right: impl Fn() -> bool + Send + Sync + 'static) {
        *self
            .holds_the_right
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::new(holds_the_right));
    }

    /// Makes this PC the writer of the graph under the name `writer`, from the changes it holds
    /// now. The background job then copies in the records the graph lacks.
    pub fn lead(&self, writer: &str) -> Result<(), String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        let mut state = self.lock();
        self.open(&mut state)?;
        let graph = state.graph.as_ref().ok_or("the memory graph is not open")?;
        graph.lead(writer)?;
        state.part = Part::Writes(writer.to_owned());
        self.leading.send_replace(true);
        drop(state);
        self.wake_fill.notify_one();
        Ok(())
    }

    /// Stops writing the graph and keeps it as a copy that follows another PC's. The log kept
    /// for the PCs `peers` is let go.
    pub fn follow(&self, peers: &[String]) -> Result<(), String> {
        if self.config.read_only {
            return Ok(());
        }
        let mut state = self.lock();
        state.part = Part::Follows;
        self.leading.send_replace(false);
        self.open(&mut state)?;
        let graph = state.graph.as_ref().ok_or("the memory graph is not open")?;
        if graph.db().role() != Role::Replica {
            graph.db().demote(STEP_DOWN_WAIT).map_err(fail)?;
        }
        forget(graph, peers);
        Ok(())
    }

    /// This graph's place and the history of its writers, as bytes another PC reads in
    /// [`Memory::answer`].
    pub fn place(&self) -> Result<(Vec<u8>, Vec<u8>), String> {
        let mut state = self.lock();
        self.open(&mut state)?;
        let graph = state.graph.as_ref().ok_or("the memory graph is not open")?;
        Ok((
            graph.db().position().to_bytes(),
            graph.db().history().to_bytes(),
        ))
    }

    /// Where the graph is now.
    pub fn mark(&self) -> Result<Mark, String> {
        let mut state = self.lock();
        self.open(&mut state)?;
        let graph = state.graph.as_ref().ok_or("the memory graph is not open")?;
        let position = graph.db().position();
        Ok(Mark {
            lsn: position.lsn(),
            position: position.to_bytes(),
            erased: graph.meta()?.erased,
        })
    }

    /// What to give the PC `peer`, whose graph is at `position` after the writers of `history`.
    /// The writer keeps its log after that place for the peer.
    pub fn answer(&self, peer: &str, position: &[u8], history: &[u8]) -> Result<Answer, String> {
        let remote = Position::from_bytes(position).map_err(fail)?;
        let remote_history = History::from_bytes(history).map_err(fail)?;
        let mut state = self.lock();
        self.open(&mut state)?;
        let leads = matches!(state.part, Part::Writes(_));
        let graph = state.graph.as_ref().ok_or("the memory graph is not open")?;
        let db = graph.db();
        match db.compare_lineage(&remote_history, &remote) {
            Lineage::Same | Lineage::Ahead => {}
            Lineage::Behind if !leads => return Ok(Answer::Behind),
            _ => return Ok(Answer::Copy),
        }
        if leads {
            db.acknowledge(peer.as_bytes(), &remote).map_err(fail)?;
        }
        match db.changes_since(&remote, CHANGES_BYTES) {
            Ok(changes) => Ok(Answer::Changes(changes.as_bytes().to_vec())),
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::TooFarBehind | ErrorKind::Diverged | ErrorKind::DifferentDatabase
                ) =>
            {
                Ok(Answer::Copy)
            }
            Err(error) => Err(fail(error)),
        }
    }

    /// Writes a whole copy of the graph for the PC `peer` to `file`, and gives its length. The
    /// writer keeps its log after the copy for the peer.
    pub fn copy_into(&self, peer: &str, file: &Path) -> Result<u64, String> {
        let mut state = self.lock();
        self.open(&mut state)?;
        let leads = matches!(state.part, Part::Writes(_));
        let graph = state.graph.as_ref().ok_or("the memory graph is not open")?;
        if leads {
            graph.compact()?;
        }
        let snapshot = graph.db().snapshot().map_err(fail)?;
        let io = |error: std::io::Error| format!("{}: {error}", file.display());
        let mut out = File::create(file).map_err(io)?;
        let mut buffer = vec![0; COPY_BUFFER];
        let mut offset = 0;
        loop {
            let read = snapshot.read_at(offset, &mut buffer).map_err(fail)?;
            if read == 0 {
                break;
            }
            out.write_all(&buffer[..read]).map_err(io)?;
            offset += read as u64;
        }
        out.sync_all().map_err(io)?;
        if leads {
            graph
                .db()
                .acknowledge(peer.as_bytes(), &snapshot.position())
                .map_err(fail)?;
        }
        Ok(offset)
    }

    /// Writes the graph as it is now to a new file at `path`, which opens as this graph, while
    /// others go on reading and writing it. Gives `false`, and writes nothing, when no graph was
    /// made yet.
    pub fn backup_to(&self, path: &Path) -> Result<bool, String> {
        let mut state = self.lock();
        self.open(&mut state)?;
        let Some(graph) = &state.graph else {
            return Ok(false);
        };
        graph.db().backup_to(path).map_err(fail)?;
        Ok(true)
    }

    /// Applies changes another PC gave in [`Answer::Changes`]. Says whether they held any. A
    /// graph that took in an erasure is compacted, so what was erased leaves the file, and so is
    /// one that took in the upgrade it waited for, whose erasures before it went unread.
    pub fn apply(&self, changes: &[u8]) -> Result<bool, String> {
        let changes = Changes::from_bytes(changes).map_err(fail)?;
        if changes.is_empty() {
            return Ok(false);
        }
        let mut state = self.lock();
        if state.part != Part::Follows {
            return Err(String::from("this PC writes the memory graph"));
        }
        self.open(&mut state)?;
        let graph = state.graph.as_ref().ok_or("the memory graph is not open")?;
        let erased = graph.meta_once_upgraded()?.map(|meta| meta.erased);
        let applied = graph.db().apply(&changes).map_err(fail);
        if graph.meta_once_upgraded()?.map(|meta| meta.erased) != erased {
            self.compacted(&mut state)?;
        }
        applied?;
        drop(state);
        self.wake_fill.notify_one();
        Ok(true)
    }

    /// Puts the whole copy of another PC's graph in `file` in place of this PC's graph. The facts
    /// this PC's graph was told or erased that the copy lacks are owed to the PC that writes the
    /// graph, as [`Memory::redo_owed`] gives them.
    pub fn install(&self, file: &Path) -> Result<(), String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        let mut state = self.lock();
        if state.part != Part::Follows {
            return Err(String::from("this PC writes the memory graph"));
        }
        let written = self.open(&mut state).and_then(|()| {
            state
                .graph
                .as_ref()
                .ok_or_else(|| String::from("the memory graph is not open"))?
                .written()
        });
        let written = written.unwrap_or_else(|error| {
            eprintln!("dotori: the memory graph gives up what it wrote here: {error}");
            Vec::new()
        });
        state.graph = None;
        let input = File::open(file).map_err(|error| format!("{}: {error}", file.display()))?;
        let owed = self.owe_all(&written)?;
        discard(&self.config.graph)?;
        let installed = OpenOptions::new()
            .cache_bytes(CACHE_BYTES)
            .install_snapshot(&self.config.graph, input)
            .map_err(fail)?;
        drop(installed);
        let graph = Graph::open(&self.config.graph, true)?;
        self.owe_lacking(owed, written, &graph)?;
        state.graph = Some(graph);
        drop(state);
        self.wake_fill.notify_one();
        Ok(())
    }

    /// Lets go of the log kept for the PCs `peers`, so what they had not taken yet no longer
    /// stays in the file. They take a whole copy when they ask next.
    pub fn forget_peers(&self, peers: &[String]) {
        let state = self.lock();
        if let Some(graph) = state.graph.as_ref() {
            forget(graph, peers);
        }
    }

    /// Moves the live data to the start of the graph file, cuts off the rest, and lets go of
    /// the log no PC needs any more.
    pub fn compact(&self) -> Result<(), String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        let mut state = self.lock();
        self.open(&mut state)?;
        self.compacted(&mut state)
    }
}

fn discard(path: &Path) -> Result<(), String> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(format!("{} names no file", path.display()));
    };
    let name = name.to_string_lossy();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Ok(());
    };
    for entry in entries.filter_map(Result::ok) {
        let found = entry.file_name().to_string_lossy().into_owned();
        let ours = found == *name
            || found == format!("{name}-shm")
            || found.starts_with(&format!("{name}-wal-"));
        if ours {
            std::fs::remove_file(entry.path())
                .map_err(|error| format!("{}: {error}", entry.path().display()))?;
        }
    }
    Ok(())
}

fn forget(graph: &Graph, peers: &[String]) {
    for peer in peers {
        if let Err(error) = graph.db().forget_peer(peer.as_bytes()) {
            eprintln!("dotori: the memory graph keeps its log for another PC: {error}");
        }
    }
}

impl Graph {
    /// Puts a graph just opened in the `part` this PC plays. One that wrote before and now
    /// follows steps down, so it takes the changes of the next writer. One that writes alone and
    /// last followed another PC's graph writes again under a term of its own.
    pub(crate) fn take(&self, part: &Part) -> Result<(), String> {
        let role = self.db().role();
        match part {
            Part::Follows if role == Role::Replica => Ok(()),
            Part::Follows => self.db().demote(STEP_DOWN_WAIT).map(drop).map_err(fail),
            Part::Writes(_) if role == Role::Writer => Ok(()),
            Part::Writes(writer) => self.lead(if writer.is_empty() { ALONE } else { writer }),
        }
    }

    /// Makes this graph the writer under `writer` and settles it. A graph that wrote under that
    /// name before it was opened again goes on in the same term, and any other takes a term past
    /// every one it has seen.
    pub(crate) fn lead(&self, writer: &str) -> Result<(), String> {
        self.promote(writer)?;
        self.settle()
    }

    fn promote(&self, writer: &str) -> Result<(), String> {
        let db = self.db();
        let history = db.history();
        let newest = history.entries().last();
        let ours = newest.is_some_and(|entry| entry.writer_id() == writer.as_bytes());
        match db.role() {
            Role::Writer if ours => return Ok(()),
            Role::Fenced if ours => {
                let term = newest.map_or(0, |entry| entry.term());
                if db.promote(term, writer.as_bytes()).is_ok() {
                    return Ok(());
                }
            }
            _ => {}
        }
        let mut term = history
            .entries()
            .iter()
            .map(|entry| entry.term())
            .max()
            .unwrap_or(0)
            .max(db.position().term())
            + 1;
        for tried in 1..=PROMOTE_TRIES {
            match db.promote(term, writer.as_bytes()) {
                Ok(_) => return Ok(()),
                Err(error) => match error.replication_failure() {
                    Some(ReplicationFailure::Fenced { seen_term, .. }) if tried < PROMOTE_TRIES => {
                        term = term.max(seen_term + 1);
                    }
                    _ => return Err(fail(error)),
                },
            }
        }
        Err(String::from("the memory graph could not take a new term"))
    }
}

#[cfg(test)]
#[path = "replication.test.rs"]
mod tests;
