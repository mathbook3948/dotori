use std::env;
use std::path::PathBuf;

/// Overrides the folder that holds every dotori file, such as for a second instance or tests.
pub(crate) const HOME_VARIABLE: &str = "DOTORI_HOME";

const FOLDER: &str = if cfg!(debug_assertions) {
    "dotori-dev"
} else {
    "dotori"
};

/// The folder that holds the settings, the raw record, and how windows reach the daemon.
#[derive(Clone, Debug)]
pub(crate) struct Home {
    pub(crate) root: PathBuf,
}

impl Home {
    pub(crate) fn find() -> Result<Self, String> {
        if let Some(root) = env::var_os(HOME_VARIABLE) {
            return Ok(Self { root: root.into() });
        }
        platform_root()
            .map(|base| Self {
                root: base.join(FOLDER),
            })
            .ok_or_else(|| format!("cannot find a home folder; set {HOME_VARIABLE}"))
    }

    /// The owner's settings, which only the settings window changes.
    pub(crate) fn settings(&self) -> PathBuf {
        self.root.join("settings.sqlite3")
    }

    /// The raw record, one SQLite file per year.
    pub(crate) fn record(&self) -> PathBuf {
        self.root.join("record")
    }

    /// Earlier forms of the raw record, newest first: one SQLite file, and before that JSON Lines.
    /// Either is copied over once and then renamed.
    pub(crate) fn old_records(&self) -> [PathBuf; 2] {
        [
            self.root.join("record.sqlite3"),
            self.root.join("record.jsonl"),
        ]
    }

    /// This PC's name in the records it makes, chosen once.
    pub(crate) fn device(&self) -> PathBuf {
        self.root.join("device")
    }

    /// This PC's lasting key, which the owner's other PCs know it by.
    pub(crate) fn peer_key(&self) -> PathBuf {
        self.root.join("peer.key")
    }

    /// The owner's other PCs this one may link with.
    pub(crate) fn peers(&self) -> PathBuf {
        self.root.join("peers.json")
    }

    /// The invite this PC handed out for another PC to join it, while it is open.
    pub(crate) fn invite(&self) -> PathBuf {
        self.root.join("invite.json")
    }

    /// Which of the other PCs are linked now. The daemon writes it.
    pub(crate) fn peers_seen(&self) -> PathBuf {
        self.root.join("peers-seen.json")
    }

    /// Which jobs that one PC at a time does this PC holds now, for the MCP server. The daemon
    /// writes it.
    pub(crate) fn jobs(&self) -> PathBuf {
        self.root.join("jobs.json")
    }

    /// The browser's cookies, for the owner's other PCs, while this PC holds the browser.
    pub(crate) fn logins_out(&self) -> PathBuf {
        self.root.join("logins-out.json")
    }

    /// Another PC's browser cookies, taken in when the browser here starts next.
    pub(crate) fn logins_in(&self) -> PathBuf {
        self.root.join("logins-in.json")
    }

    pub(crate) fn lock(&self) -> PathBuf {
        self.root.join("daemon.lock")
    }

    /// The lock a window of `name` holds while it is open.
    pub(crate) fn window_lock(&self, name: &str) -> PathBuf {
        self.root.join(format!("window-{name}.lock"))
    }

    /// Where another launch reaches the window of `name` while it is open. The window writes it.
    pub(crate) fn window_front(&self, name: &str) -> PathBuf {
        self.root.join(format!("window-{name}.json"))
    }

    /// The pictures the owner gave the assistant, each named by random letters.
    pub(crate) fn icons(&self) -> PathBuf {
        self.root.join("icons")
    }

    /// What happened while the routines ran, and the time zone they run in.
    pub(crate) fn routines(&self) -> PathBuf {
        self.root.join("routines.sqlite3")
    }

    /// The routines' files, one for each routine the owner asked dotori to do at set times.
    pub(crate) fn routine_files(&self) -> PathBuf {
        self.root.join("routines")
    }

    /// The memory graph: record nodes, which can always be made again from the record, and
    /// facts.
    pub(crate) fn graph(&self) -> PathBuf {
        self.root.join("graph.rhizodb")
    }

    /// Files of earlier versions, deleted unread: the search index that came before the graph,
    /// and the notes that facts in the graph replaced, each with its side files.
    pub(crate) fn old_memory(&self) -> [PathBuf; 6] {
        [
            "search.sqlite3",
            "search.sqlite3-wal",
            "search.sqlite3-shm",
            "notes.sqlite3",
            "notes.sqlite3-wal",
            "notes.sqlite3-shm",
        ]
        .map(|name| self.root.join(name))
    }

    /// The embedding models memory search runs on this PC, fetched on first use.
    pub(crate) fn models(&self) -> PathBuf {
        self.root.join("models")
    }

    /// Dictionaries for splitting words, fetched on first use.
    pub(crate) fn dictionaries(&self) -> PathBuf {
        self.root.join("dictionaries")
    }

    /// dotori's own Chrome for Testing, downloaded on first use.
    pub(crate) fn chrome(&self) -> PathBuf {
        self.root.join("chrome")
    }

    /// The browser profile, which keeps the owner's logins.
    pub(crate) fn browser(&self) -> PathBuf {
        self.root.join("browser")
    }

    /// The folder coding agents work in.
    pub(crate) fn work(&self) -> PathBuf {
        self.root.join("work")
    }

    /// The folder a coding agent signs in with, so several accounts can live side by side.
    pub(crate) fn account(&self, name: &str) -> PathBuf {
        self.root.join("accounts").join(name)
    }

    /// How a chat window reaches the browser's screen. The MCP server writes it when it starts.
    pub(crate) fn screen(&self) -> PathBuf {
        self.root.join("screen.json")
    }

    /// How the relayed MCP servers are doing: those that `asked` the owner, which the daemon
    /// relays, or the rest, which the MCP server relays.
    pub(crate) fn connector_states(&self, asked: bool) -> PathBuf {
        self.root.join(if asked {
            "connectors-asked.json"
        } else {
            "connectors-shared.json"
        })
    }

    pub(crate) fn door(&self) -> PathBuf {
        self.root.join("door.json")
    }

    /// How far the owner got through first run.
    pub(crate) fn first_run(&self) -> PathBuf {
        self.root.join("first-run")
    }
}

#[cfg(target_os = "windows")]
fn platform_root() -> Option<PathBuf> {
    env::var_os("APPDATA").map(PathBuf::from)
}

#[cfg(target_os = "macos")]
fn platform_root() -> Option<PathBuf> {
    env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
    })
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn platform_root() -> Option<PathBuf> {
    env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| {
        env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
    })
}
