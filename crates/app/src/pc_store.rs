//! This PC's own store: what belongs to this PC alone and is never copied to the owner's other
//! PCs, and how its running processes reach and tell each other. The daemon, the MCP server and
//! the windows all read and change it, each in a transaction of its own, so none writes over
//! another's change.

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

use dotori_connectors::channel::link::Block;
use dotori_connectors::channel::link::Link;
use dotori_core::lock::locked;
use dotori_link::Identity;
use dotori_mcp::relay::State;
use dotori_mcp::relay::Trouble;
use dotori_secret::Secret;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;

use crate::door;
use crate::door::Door;
use crate::door::Name;
use crate::home::Home;
use crate::keychain;
use dotori_connectors::versioned;
use dotori_connectors::versioned::immediate;

pub(crate) use footprints::Stored;
pub(crate) use generation::Behind;
pub(crate) use moves::Moved;
pub(crate) use moves::Mover;
pub(crate) use seats::KeptSeat;
pub(crate) use sites::Visited;

const PRAGMAS: &str = "PRAGMA secure_delete = ON; PRAGMA journal_size_limit = 0;";

const PLAIN: [&str; 9] = [
    "peers",
    "removed_peers",
    "links",
    "jobs",
    "job_moves",
    "connector_states",
    "channel_states",
    "footprint_reads",
    "window_places",
];

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value);
CREATE TABLE IF NOT EXISTS kept (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sealed (name TEXT PRIMARY KEY, sealed BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS peers (
    key TEXT PRIMARY KEY,
    device TEXT NOT NULL,
    name TEXT NOT NULL,
    address TEXT,
    since_ms INTEGER NOT NULL,
    heard_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS removed_peers (key TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS push_seats (
    phone TEXT PRIMARY KEY,
    said_ms INTEGER NOT NULL,
    address TEXT,
    seal TEXT,
    pusher TEXT CHECK (pusher IN ('apple', 'google')),
    CHECK ((address IS NULL) = (seal IS NULL) AND (address IS NULL) = (pusher IS NULL))
);
CREATE TABLE IF NOT EXISTS invite (
    only INTEGER PRIMARY KEY CHECK (only = 1),
    secret TEXT NOT NULL,
    until_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS links (
    key TEXT PRIMARY KEY,
    state TEXT NOT NULL CHECK (state IN ('linked', 'dropped', 'other_version')),
    changed_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS doors (name TEXT PRIMARY KEY, port INTEGER NOT NULL, token TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS jobs (name TEXT PRIMARY KEY, held INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS job_moves (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    job TEXT NOT NULL,
    at_ms INTEGER NOT NULL,
    was TEXT,
    was_name TEXT,
    now TEXT,
    now_name TEXT,
    why TEXT
);
CREATE TABLE IF NOT EXISTS connector_states (
    relay TEXT NOT NULL,
    name TEXT NOT NULL,
    state TEXT NOT NULL,
    tools INTEGER,
    status INTEGER,
    icon TEXT,
    PRIMARY KEY (relay, name)
);
CREATE TABLE IF NOT EXISTS channel_states (kind TEXT PRIMARY KEY, state TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS accounts (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    email TEXT,
    plan TEXT
);
CREATE TABLE IF NOT EXISTS footprints (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    origin TEXT NOT NULL,
    at_ms INTEGER NOT NULL,
    tool TEXT NOT NULL,
    input TEXT,
    ok INTEGER NOT NULL,
    result TEXT,
    skilled INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS footprints_origin ON footprints (origin, seq);
CREATE TABLE IF NOT EXISTS footprint_reads (origin TEXT PRIMARY KEY, read_seq INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS site_browsers (
    site TEXT NOT NULL,
    host TEXT NOT NULL,
    pc TEXT NOT NULL,
    opened_ms INTEGER NOT NULL,
    logged_in_ms INTEGER,
    shut_ms INTEGER,
    PRIMARY KEY (site, host, pc)
);
CREATE TABLE IF NOT EXISTS window_places (
    window TEXT PRIMARY KEY,
    x REAL NOT NULL,
    y REAL NOT NULL,
    width REAL NOT NULL,
    height REAL NOT NULL,
    maximized INTEGER NOT NULL
);
";

const DEVICE: &str = "device";

const LINKS: [(&str, Link); 8] = [
    ("starting", Link::Starting),
    ("up", Link::Up),
    ("retrying", Link::Retrying),
    ("token", Link::Blocked(Block::Token)),
    ("permission", Link::Blocked(Block::Permission)),
    ("content_intent", Link::Blocked(Block::ContentIntent)),
    ("elsewhere", Link::Blocked(Block::Elsewhere)),
    ("refused", Link::Blocked(Block::Refused)),
];

const IDENTITY: &str = "identity";
const FIRST_RUN: &str = "first_run";
const START_AT_LOGIN: &str = "start_at_login";
#[cfg(target_os = "linux")]
const SERVER: &str = "server";
const REACH_OPENED: &str = "reach_opened_until";
const WEB: &str = "web";
const WEB_OPEN: &str = "open";
const WEB_FAILED: &str = "failed";
const MS: u64 = 1000;

/// Who relays an MCP server, and so keeps its state here: the daemon relays those that ask the
/// owner, and the MCP server the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Relayer {
    Daemon,
    McpServer,
}

impl Relayer {
    fn code(self) -> &'static str {
        match self {
            Relayer::Daemon => "daemon",
            Relayer::McpServer => "mcp",
        }
    }
}

/// One account a coding agent signed in with, by the name of its folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AccountCard {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) email: Option<String>,
    pub(crate) plan: Option<String>,
}

/// Where a window was last left on this PC's screens: its bounds when not maximized, and
/// whether it was maximized.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WindowPlace {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) maximized: bool,
}

/// The store of the dotori home it was made for. Every process keeps one connection to it.
#[derive(Clone, Debug)]
pub(crate) struct PcStore {
    path: PathBuf,
    keychain: bool,
    key_file: PathBuf,
    lock_file: PathBuf,
}

type Held = Arc<Mutex<Option<versioned::Scrubbing>>>;

static HELD: Mutex<BTreeMap<PathBuf, Held>> = Mutex::new(BTreeMap::new());

/// Whether browsers can open the page on this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Web {
    /// Not yet, or not at all while the owner lets none in.
    Waiting,
    Open,
    /// The port could not be opened.
    Failed,
}

impl PcStore {
    pub(crate) fn new(home: &Home) -> Self {
        Self::at(home, keychain::usable())
    }

    /// The store of `home`, whose key goes into the keychain only when `keychain` says so.
    pub(crate) fn at(home: &Home, keychain: bool) -> Self {
        Self {
            path: home.pc(),
            keychain,
            key_file: home.pc_key(),
            lock_file: home.pc_lock(),
        }
    }

    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let held = Arc::clone(locked(&HELD).entry(self.path.clone()).or_default());
        let mut connection = held.lock().unwrap_or_else(|poisoned| {
            held.clear_poison();
            let mut connection = poisoned.into_inner();
            *connection = None;
            connection
        });
        if connection.is_none() || !self.path.exists() {
            only_the_user(&self.path)?;
            let sealing = self.sealing_for_format_1()?;
            let opened = self.with_steps(sealing.as_ref().map(|(sealing, _)| sealing), |steps| {
                versioned::open(&self.path, PRAGMAS, SCHEMA, steps)
            });
            if opened.is_err()
                && let Some((sealing, _)) = &sealing
            {
                upgrade::unused(sealing);
            }
            drop(sealing);
            let opened = opened?;
            *connection = Some(
                versioned::Scrubbing::new(opened, &PLAIN)
                    .map_err(|error| format!("{}: {error}", self.path.display()))?,
            );
        }
        let opened = connection.as_mut().expect("opened");
        opened
            .run(work)
            .map_err(|error| format!("{}: {error}", self.path.display()))
    }

    fn kept(&self, key: &str) -> Result<Option<String>, String> {
        self.with(|connection| {
            connection
                .query_row("SELECT value FROM kept WHERE key = ?1", [key], |row| {
                    row.get(0)
                })
                .optional()
        })
    }

    fn keep(&self, key: &str, value: &str) -> Result<(), String> {
        self.with(|connection| {
            connection.execute(
                "INSERT INTO kept (key, value) VALUES (?1, ?2) \
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?;
            Ok(())
        })
    }

    /// Until when an invite keeps the other PCs able to reach this one, in seconds, when making
    /// the invite is what let them: once it is past or taken back, they are stopped again. A
    /// device that joins with the invite ends this, and they stay able to.
    pub(crate) fn reach_opened_until(&self) -> Option<u64> {
        self.kept(REACH_OPENED)
            .ok()
            .flatten()
            .and_then(|until| until.parse().ok())
    }

    /// Notes that an invite good until `until` is what lets the other PCs reach this one, or
    /// with `None` that nothing has to stop them again.
    pub(crate) fn keep_reach_opened(&self, until: Option<u64>) -> Result<(), String> {
        match until {
            Some(until) => self.keep(REACH_OPENED, &until.to_string()),
            None => self.with(|connection| {
                connection.execute("DELETE FROM kept WHERE key = ?1", [REACH_OPENED])?;
                Ok(())
            }),
        }
    }

    /// Whether the other PCs are to be stopped from reaching this one at `now`: an invite is what
    /// let them, and it is past or taken back. The note of it is dropped in the same step, so a
    /// device joining meanwhile is either seen here or keeps the way in.
    pub(crate) fn take_reach_over(&self, now: u64) -> Result<bool, String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                let until = connection
                    .query_row(
                        "SELECT value FROM kept WHERE key = ?1",
                        [REACH_OPENED],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?
                    .and_then(|until| until.parse::<u64>().ok());
                let Some(until) = until else {
                    return Ok(false);
                };
                let invited: bool =
                    connection
                        .query_row("SELECT EXISTS (SELECT 1 FROM invite)", [], |row| row.get(0))?;
                if now < until && invited {
                    return Ok(false);
                }
                connection.execute("DELETE FROM kept WHERE key = ?1", [REACH_OPENED])?;
                Ok(true)
            })
        })
    }

    /// Whether browsers can open the page on this PC, as dotori last found.
    pub(crate) fn web(&self) -> Web {
        match self.kept(WEB) {
            Ok(Some(kept)) if kept == WEB_OPEN => Web::Open,
            Ok(Some(kept)) if kept == WEB_FAILED => Web::Failed,
            Ok(_) | Err(_) => Web::Waiting,
        }
    }

    /// Keeps `web` for the settings window.
    pub(crate) fn keep_web(&self, web: Web) -> Result<(), String> {
        self.keep(
            WEB,
            match web {
                Web::Waiting => "",
                Web::Open => WEB_OPEN,
                Web::Failed => WEB_FAILED,
            },
        )
    }

    fn kept_or_made(
        &self,
        key: &str,
        make: impl FnOnce() -> Result<String, String>,
    ) -> Result<String, String> {
        if let Some(value) = self.kept(key)? {
            return Ok(value);
        }
        let made = make()?;
        self.with(|connection| {
            immediate(connection, |connection| {
                connection.execute(
                    "INSERT INTO kept (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO NOTHING",
                    params![key, made],
                )?;
                connection.query_row("SELECT value FROM kept WHERE key = ?1", [key], |row| {
                    row.get(0)
                })
            })
        })
    }

    /// The name this PC writes into every record it makes, chosen at random the first time.
    pub(crate) fn device(&self) -> Result<String, String> {
        self.kept_or_made(DEVICE, door::random_hex)
    }

    /// This PC's lasting key, which the owner's other PCs know it by, made the first time. It is
    /// sealed with the key the keychain keeps, so a copy of this store is a new PC.
    pub(crate) fn identity(&self) -> Result<Identity, String> {
        let text =
            self.sealed_or_made(IDENTITY, || Identity::generate().map(|made| made.written()))?;
        Identity::read(text.expose())
            .ok_or_else(|| format!("{} holds no key pair", self.path.display()))
    }

    /// How far the owner got through first run, as `first_run` wrote it.
    pub(crate) fn first_run(&self) -> Result<Option<String>, String> {
        self.kept(FIRST_RUN)
    }

    pub(crate) fn set_first_run(&self, code: &str) -> Result<(), String> {
        self.keep(FIRST_RUN, code)
    }

    /// Keeps `code` as how far first run is, unless one of `ended` is kept.
    pub(crate) fn set_first_run_unless(&self, code: &str, ended: [&str; 2]) -> Result<(), String> {
        self.with(|connection| {
            connection.execute(
                "INSERT INTO kept (key, value) VALUES (?1, ?2) \
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value \
                 WHERE kept.value NOT IN (?3, ?4)",
                params![FIRST_RUN, code, ended[0], ended[1]],
            )?;
            Ok(())
        })
    }

    /// Keeps `code` as how far first run is, only while nothing is kept of it.
    pub(crate) fn begin_first_run(&self, code: &str) -> Result<(), String> {
        self.with(|connection| {
            connection.execute(
                "INSERT INTO kept (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO NOTHING",
                params![FIRST_RUN, code],
            )?;
            Ok(())
        })
    }

    /// Whether `dotori join` made this PC a server, which runs without a desktop.
    #[cfg(target_os = "linux")]
    pub(crate) fn is_server(&self) -> Result<bool, String> {
        Ok(self.kept(SERVER)?.is_some())
    }

    /// Keeps that this PC is a server together with its first run, `code`, so neither is ever
    /// kept without the other.
    #[cfg(target_os = "linux")]
    pub(crate) fn keep_as_server(&self, code: &str) -> Result<(), String> {
        self.with(|connection| {
            connection.execute(
                "INSERT INTO kept (key, value) VALUES (?1, 'on'), (?2, ?3) \
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![SERVER, FIRST_RUN, code],
            )?;
            Ok(())
        })
    }

    /// Whether dotori starts when the owner logs in: on until the owner turns it off.
    pub(crate) fn starts_at_login(&self) -> Result<bool, String> {
        Ok(self.kept(START_AT_LOGIN)?.as_deref() != Some("off"))
    }

    pub(crate) fn set_starts_at_login(&self, on: bool) -> Result<(), String> {
        self.keep(START_AT_LOGIN, if on { "on" } else { "off" })
    }

    /// Where the window `window` was last left, if it was ever left anywhere.
    pub(crate) fn window_place(&self, window: &str) -> Result<Option<WindowPlace>, String> {
        self.with(|connection| {
            connection
                .query_row(
                    "SELECT x, y, width, height, maximized FROM window_places WHERE window = ?1",
                    [window],
                    |row| {
                        Ok(WindowPlace {
                            x: row.get(0)?,
                            y: row.get(1)?,
                            width: row.get(2)?,
                            height: row.get(3)?,
                            maximized: row.get(4)?,
                        })
                    },
                )
                .optional()
        })
    }

    pub(crate) fn keep_window_place(&self, window: &str, place: WindowPlace) -> Result<(), String> {
        self.with(|connection| {
            connection.execute(
                "INSERT INTO window_places (window, x, y, width, height, maximized) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
                 ON CONFLICT (window) DO UPDATE SET x = excluded.x, y = excluded.y, \
                 width = excluded.width, height = excluded.height, maximized = excluded.maximized",
                params![
                    window,
                    place.x,
                    place.y,
                    place.width,
                    place.height,
                    place.maximized
                ],
            )?;
            Ok(())
        })
    }

    /// Where the running process behind the door `name` is reached, as it last wrote.
    pub(crate) fn door(&self, name: Name) -> Result<Option<Door>, String> {
        self.with(|connection| {
            connection
                .query_row(
                    "SELECT port, token FROM doors WHERE name = ?1",
                    [name.code()],
                    |row| {
                        Ok(Door {
                            name,
                            port: row.get(0)?,
                            secret: Secret::new(row.get(1)?),
                        })
                    },
                )
                .optional()
        })
    }

    pub(crate) fn open_door(&self, door: &Door) -> Result<(), String> {
        self.with(|connection| {
            connection.execute(
                "INSERT INTO doors (name, port, token) VALUES (?1, ?2, ?3) \
                 ON CONFLICT (name) DO UPDATE SET port = excluded.port, token = excluded.token",
                params![door.name.code(), door.port, door.secret.expose()],
            )?;
            Ok(())
        })
    }

    /// Takes `door` away, unless another process opened its own door of that name since.
    pub(crate) fn close_door(&self, door: &Door) -> Result<(), String> {
        self.with(|connection| {
            connection.execute(
                "DELETE FROM doors WHERE name = ?1 AND port = ?2 AND token = ?3",
                params![door.name.code(), door.port, door.secret.expose()],
            )?;
            Ok(())
        })
    }

    /// Takes away every door of `names`, whoever opened it.
    pub(crate) fn forget_doors(&self, names: &[Name]) -> Result<(), String> {
        self.with(|connection| {
            for name in names {
                connection.execute("DELETE FROM doors WHERE name = ?1", [name.code()])?;
            }
            Ok(())
        })
    }

    /// Whether this PC holds `job`, which one PC at a time does, as the daemon last said.
    pub(crate) fn job(&self, name: &str) -> Result<Option<bool>, String> {
        self.with(|connection| {
            connection
                .query_row("SELECT held FROM jobs WHERE name = ?1", [name], |row| {
                    row.get(0)
                })
                .optional()
        })
    }

    pub(crate) fn set_job(&self, name: &str, held: bool) -> Result<(), String> {
        self.with(|connection| {
            connection.execute(
                "INSERT INTO jobs (name, held) VALUES (?1, ?2) \
                 ON CONFLICT (name) DO UPDATE SET held = excluded.held",
                params![name, held],
            )?;
            Ok(())
        })
    }

    /// Keeps how the MCP servers `relayer` relays are doing, in place of what it kept before.
    pub(crate) fn keep_connector_states(
        &self,
        relayer: Relayer,
        states: &[(String, State)],
    ) -> Result<(), String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                connection.execute(
                    "DELETE FROM connector_states WHERE relay = ?1",
                    [relayer.code()],
                )?;
                let mut insert = connection.prepare(
                    "INSERT INTO connector_states (relay, name, state, tools, status, icon) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
                     ON CONFLICT (relay, name) DO UPDATE SET state = excluded.state, \
                     tools = excluded.tools, status = excluded.status, icon = excluded.icon",
                )?;
                for (name, state) in states {
                    let icon = match state {
                        State::Connected { icon, .. } => icon.as_deref(),
                        _ => None,
                    };
                    let (code, tools, status) = match state {
                        State::Connected { tools, .. } => (
                            "connected",
                            Some(i64::try_from(*tools).unwrap_or(i64::MAX)),
                            None,
                        ),
                        State::NeedsLogin => ("needs_login", None, None),
                        State::Failed(Trouble::Unreached) => ("unreached", None, None),
                        State::Failed(Trouble::Refused(status)) => {
                            ("refused", None, Some(i64::from(*status)))
                        }
                        State::Failed(Trouble::Late) => ("late", None, None),
                        State::Failed(Trouble::Unspoken) => ("unspoken", None, None),
                        State::Failed(Trouble::Other) => ("failed", None, None),
                    };
                    insert.execute(params![relayer.code(), name, code, tools, status, icon])?;
                }
                Ok(())
            })
        })
    }

    /// How every relayed MCP server is doing, by its name, as the processes that relay them last
    /// kept it.
    pub(crate) fn connector_states(&self) -> Result<BTreeMap<String, State>, String> {
        self.with(|connection| {
            let mut select = connection
                .prepare("SELECT name, state, tools, status, icon FROM connector_states")?;
            let rows = select.query_map([], |row| {
                let name: String = row.get(0)?;
                let code: String = row.get(1)?;
                let tools: Option<i64> = row.get(2)?;
                let status: Option<i64> = row.get(3)?;
                let icon: Option<String> = row.get(4)?;
                Ok((name, code, tools, status, icon))
            })?;
            let mut states = BTreeMap::new();
            for row in rows {
                let (name, code, tools, status, icon) = row?;
                let state = match code.as_str() {
                    "connected" => State::Connected {
                        tools: tools
                            .and_then(|tools| usize::try_from(tools).ok())
                            .unwrap_or(0),
                        icon,
                    },
                    "needs_login" => State::NeedsLogin,
                    "unreached" => State::Failed(Trouble::Unreached),
                    "refused" => State::Failed(Trouble::Refused(
                        status
                            .and_then(|status| u16::try_from(status).ok())
                            .unwrap_or(0),
                    )),
                    "late" => State::Failed(Trouble::Late),
                    "unspoken" => State::Failed(Trouble::Unspoken),
                    "failed" => State::Failed(Trouble::Other),
                    _ => continue,
                };
                states.insert(name, state);
            }
            Ok(states)
        })
    }

    /// Keeps how the chat channel `kind` is connected now.
    pub(crate) fn keep_channel_state(&self, kind: &str, link: Link) -> Result<(), String> {
        let code = LINKS
            .iter()
            .find(|(_, known)| *known == link)
            .map_or("starting", |(code, _)| code);
        self.with(|connection| {
            connection.execute(
                "INSERT INTO channel_states (kind, state) VALUES (?1, ?2) \
                 ON CONFLICT (kind) DO UPDATE SET state = excluded.state",
                params![kind, code],
            )?;
            Ok(())
        })
    }

    /// How each chat channel is connected, by its kind, as the daemon last kept it.
    pub(crate) fn channel_states(&self) -> Result<BTreeMap<String, Link>, String> {
        self.with(|connection| {
            let mut select = connection.prepare("SELECT kind, state FROM channel_states")?;
            let rows = select.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut states = BTreeMap::new();
            for row in rows {
                let (kind, code) = row?;
                if let Some((_, link)) = LINKS.iter().find(|(known, _)| *known == code) {
                    states.insert(kind, *link);
                }
            }
            Ok(states)
        })
    }

    /// Every account of `kind` that dotori signed in before, newest first.
    pub(crate) fn accounts(&self, kind: &str) -> Result<Vec<AccountCard>, String> {
        self.with(|connection| {
            let mut select = connection.prepare(
                "SELECT id, kind, email, plan FROM accounts WHERE kind = ?1 ORDER BY id DESC",
            )?;
            select
                .query_map([kind], |row| {
                    Ok(AccountCard {
                        id: row.get(0)?,
                        kind: row.get(1)?,
                        email: row.get(2)?,
                        plan: row.get(3)?,
                    })
                })?
                .collect()
        })
    }

    pub(crate) fn remember_account(&self, card: &AccountCard) -> Result<(), String> {
        self.with(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, kind, email, plan) VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT (id) DO UPDATE SET kind = excluded.kind, \
                 email = excluded.email, plan = excluded.plan",
                params![card.id, card.kind, card.email, card.plan],
            )?;
            Ok(())
        })
    }

    pub(crate) fn forget_account(&self, id: &str) -> Result<(), String> {
        self.with(|connection| {
            connection.execute("DELETE FROM accounts WHERE id = ?1", [id])?;
            Ok(())
        })
    }

    pub(crate) fn has_account(&self, id: &str) -> Result<bool, String> {
        self.with(|connection| {
            connection
                .query_row("SELECT 1 FROM accounts WHERE id = ?1", [id], |_| Ok(()))
                .optional()
                .map(|found| found.is_some())
        })
    }
}

fn ms(seconds: u64) -> i64 {
    i64::try_from(seconds.saturating_mul(MS)).unwrap_or(i64::MAX)
}

fn seconds(ms: i64) -> u64 {
    u64::try_from(ms).unwrap_or(0) / MS
}

#[cfg(unix)]
fn only_the_user(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("{}: {error}", path.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(not(unix))]
fn only_the_user(_: &Path) -> Result<(), String> {
    Ok(())
}

mod footprints;
mod generation;
mod moves;
mod peers;
mod sealed;
mod seats;
mod sites;
mod upgrade;

#[cfg(test)]
#[path = "pc_store.test.rs"]
mod tests;
