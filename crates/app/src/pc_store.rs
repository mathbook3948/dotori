//! This PC's own store: what belongs to this PC alone and is never copied to the owner's other
//! PCs, and how its running processes reach and tell each other. The daemon, the MCP server and
//! the windows all read and change it, each in a transaction of its own, so none writes over
//! another's change.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;

use dotori_connectors::channel::link::Block;
use dotori_connectors::channel::link::Link;
use dotori_connectors::peer::Book;
use dotori_connectors::peer::Invite;
use dotori_connectors::peer::Peer;
use dotori_connectors::peer::Removed;
use dotori_connectors::peer::hub::Keep;
use dotori_connectors::peer::hub::LinkState;
use dotori_connectors::peer::hub::Seen;
use dotori_connectors::peer::hub::SeenPeer;
use dotori_link::Identity;
use dotori_mcp::browser::LoginCopy;
use dotori_mcp::browser::Logins;
use dotori_mcp::relay::State;
use dotori_mcp::relay::Trouble;
use dotori_mcp::trail::Footprint;
use dotori_mcp::trail::KEPT_FOR_MS;
use dotori_mcp::trail::Trail;
use dotori_secret::Secret;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;

use crate::door;
use crate::door::Door;
use crate::home::Home;
use dotori_connectors::versioned;
use dotori_connectors::versioned::immediate;

const VERSION: i64 = 1;

const PRAGMAS: &str = "PRAGMA secure_delete = ON; PRAGMA journal_size_limit = 0;";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value);
CREATE TABLE IF NOT EXISTS kept (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS peers (
    key TEXT PRIMARY KEY,
    device TEXT NOT NULL,
    name TEXT NOT NULL,
    address TEXT,
    since_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS removed_peers (key TEXT PRIMARY KEY, removed_ms INTEGER NOT NULL);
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
CREATE TABLE IF NOT EXISTS logins (side TEXT PRIMARY KEY, made_ms INTEGER NOT NULL, cookies TEXT NOT NULL);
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

const PEER_KEY: &str = "peer_key";
const VIA: &str = "via:";
const WINDOW: &str = "window:";
const FIRST_RUN: &str = "first_run";
const START_AT_LOGIN: &str = "start_at_login";
const LOGINS_TAKEN: &str = "logins_taken_ms";
const OURS: &str = "ours";
const THEIRS: &str = "theirs";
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

/// A footprint as the store numbers it, in the order the browser left them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stored {
    pub(crate) seq: i64,
    pub(crate) footprint: Footprint,
}

/// A site that has footprints the daemon has not read, and when the newest was left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unread {
    pub(crate) origin: String,
    pub(crate) newest_ms: i64,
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
}

type Held = Arc<Mutex<Option<versioned::Scrubbing>>>;

static HELD: Mutex<BTreeMap<PathBuf, Held>> = Mutex::new(BTreeMap::new());

impl PcStore {
    pub(crate) fn new(home: &Home) -> Self {
        Self { path: home.pc() }
    }

    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let held = Arc::clone(
            HELD.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(self.path.clone())
                .or_default(),
        );
        let mut connection = held.lock().unwrap_or_else(|poisoned| {
            held.clear_poison();
            let mut connection = poisoned.into_inner();
            *connection = None;
            connection
        });
        if connection.is_none() || !self.path.exists() {
            only_the_user(&self.path)?;
            *connection = Some(versioned::Scrubbing::new(versioned::open(
                &self.path, PRAGMAS, SCHEMA, VERSION,
            )?));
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

    /// This PC's lasting key, which the owner's other PCs know it by, made the first time.
    pub(crate) fn identity(&self) -> Result<Identity, String> {
        let text = self.kept_or_made(PEER_KEY, || {
            Identity::generate().map(|made| made.written().expose().clone())
        })?;
        Identity::read(&text).ok_or_else(|| format!("{} holds no key pair", self.path.display()))
    }

    /// How far the owner got through first run, as `first_run` wrote it.
    pub(crate) fn first_run(&self) -> Result<Option<String>, String> {
        self.kept(FIRST_RUN)
    }

    pub(crate) fn set_first_run(&self, code: &str) -> Result<(), String> {
        self.keep(FIRST_RUN, code)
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

    /// Where the running process `name` is reached, while it runs.
    pub(crate) fn door(&self, name: &str) -> Result<Option<Door>, String> {
        self.with(|connection| {
            connection
                .query_row(
                    "SELECT port, token FROM doors WHERE name = ?1",
                    [name],
                    |row| {
                        Ok(Door {
                            port: row.get(0)?,
                            token: Secret::new(row.get(1)?),
                        })
                    },
                )
                .optional()
        })
    }

    pub(crate) fn open_door(&self, name: &str, door: &Door) -> Result<(), String> {
        self.with(|connection| {
            connection.execute(
                "INSERT INTO doors (name, port, token) VALUES (?1, ?2, ?3) \
                 ON CONFLICT (name) DO UPDATE SET port = excluded.port, token = excluded.token",
                params![name, door.port, door.token.expose()],
            )?;
            Ok(())
        })
    }

    /// Takes the door of `name` away, unless another process of that name opened its own since.
    pub(crate) fn close_door(&self, name: &str, door: &Door) -> Result<(), String> {
        self.with(|connection| {
            connection.execute(
                "DELETE FROM doors WHERE name = ?1 AND port = ?2 AND token = ?3",
                params![name, door.port, door.token.expose()],
            )?;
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

    fn login_copy(connection: &Connection, side: &str) -> rusqlite::Result<Option<LoginCopy>> {
        let found: Option<(i64, String)> = connection
            .query_row(
                "SELECT made_ms, cookies FROM logins WHERE side = ?1",
                [side],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        Ok(found.and_then(|(at, cookies)| {
            Some(LoginCopy {
                at,
                cookies: Secret::new(serde_json::from_str(&cookies).ok()?),
            })
        }))
    }

    fn put_login_copy(
        connection: &Connection,
        side: &str,
        copy: &LoginCopy,
    ) -> rusqlite::Result<()> {
        let cookies = serde_json::to_string(copy.cookies.expose())
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
        connection.execute(
            "INSERT INTO logins (side, made_ms, cookies) VALUES (?1, ?2, ?3) \
             ON CONFLICT (side) DO UPDATE SET made_ms = excluded.made_ms, \
             cookies = excluded.cookies",
            params![side, copy.at, cookies],
        )?;
        Ok(())
    }

    fn logins_taken(connection: &Connection) -> rusqlite::Result<i64> {
        Ok(connection
            .query_row(
                "SELECT value FROM kept WHERE key = ?1",
                [LOGINS_TAKEN],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .and_then(|taken| taken.parse().ok())
            .unwrap_or(0))
    }

    /// Keeps a copy of the browser's logins another PC sent, if it is newer than any copy here
    /// and any taken in before. Says whether it was.
    pub(crate) fn keep_theirs(&self, copy: &LoginCopy) -> Result<bool, String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                let newest = [
                    Self::login_copy(connection, OURS)?.map(|copy| copy.at),
                    Self::login_copy(connection, THEIRS)?.map(|copy| copy.at),
                    Some(Self::logins_taken(connection)?),
                ]
                .into_iter()
                .flatten()
                .max()
                .unwrap_or(0);
                if copy.at <= newest {
                    return Ok(false);
                }
                Self::put_login_copy(connection, THEIRS, copy)?;
                Ok(true)
            })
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

    /// The sites with footprints after the point the daemon read each up to, with the time of the
    /// newest, oldest site first.
    pub(crate) fn unread(&self) -> Result<Vec<Unread>, String> {
        self.with(|connection| {
            let mut select = connection.prepare(
                "SELECT f.origin, MAX(f.at_ms) FROM footprints f \
                 LEFT JOIN footprint_reads r ON r.origin = f.origin \
                 WHERE f.seq > COALESCE(r.read_seq, 0) \
                 GROUP BY f.origin ORDER BY MIN(f.seq)",
            )?;
            select
                .query_map([], |row| {
                    Ok(Unread {
                        origin: row.get(0)?,
                        newest_ms: row.get(1)?,
                    })
                })?
                .collect()
        })
    }

    /// The footprints of `origin` after the point the daemon read it up to, in order.
    pub(crate) fn footprints(&self, origin: &str) -> Result<Vec<Stored>, String> {
        self.with(|connection| {
            let mut select = connection.prepare(
                "SELECT f.seq, f.at_ms, f.tool, f.input, f.ok, f.result, f.skilled \
                 FROM footprints f LEFT JOIN footprint_reads r ON r.origin = f.origin \
                 WHERE f.origin = ?1 AND f.seq > COALESCE(r.read_seq, 0) ORDER BY f.seq",
            )?;
            select
                .query_map([origin], |row| {
                    Ok(Stored {
                        seq: row.get(0)?,
                        footprint: Footprint {
                            origin: origin.to_owned(),
                            at_ms: row.get(1)?,
                            tool: row.get(2)?,
                            input: row.get(3)?,
                            ok: row.get(4)?,
                            result: row.get(5)?,
                            skilled: row.get(6)?,
                        },
                    })
                })?
                .collect()
        })
    }

    /// Marks the footprints of `origin` up to number `seq` as read, and drops the marks of sites
    /// that have no footprints left.
    pub(crate) fn mark_read(&self, origin: &str, seq: i64) -> Result<(), String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                connection.execute(
                    "INSERT INTO footprint_reads (origin, read_seq) VALUES (?1, ?2) \
                     ON CONFLICT (origin) DO UPDATE SET \
                     read_seq = MAX(read_seq, excluded.read_seq)",
                    params![origin, seq],
                )?;
                connection.execute(
                    "DELETE FROM footprint_reads WHERE origin NOT IN \
                     (SELECT origin FROM footprints)",
                    [],
                )?;
                Ok(())
            })
        })
    }

    fn read_book(connection: &Connection) -> rusqlite::Result<Book> {
        let mut peers = connection.prepare(
            "SELECT key, device, name, address, since_ms FROM peers ORDER BY since_ms, key",
        )?;
        let peers = peers
            .query_map([], |row| {
                Ok(Peer {
                    public_key: row.get(0)?,
                    device: row.get(1)?,
                    name: row.get(2)?,
                    address: row.get(3)?,
                    since: seconds(row.get(4)?),
                    window: false,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut peers = peers;
        let mut windows = connection.prepare("SELECT key FROM kept WHERE key LIKE ?1")?;
        for window in windows.query_map([format!("{WINDOW}%")], |row| row.get::<_, String>(0))? {
            let window = window?;
            if let Some(peer) = window
                .strip_prefix(WINDOW)
                .and_then(|key| peers.iter_mut().find(|peer| peer.public_key == key))
            {
                peer.window = true;
            }
        }
        let mut removed = connection
            .prepare("SELECT key, removed_ms FROM removed_peers ORDER BY removed_ms, key")?;
        let removed = removed
            .query_map([], |row| {
                Ok(Removed {
                    public_key: row.get(0)?,
                    at: seconds(row.get(1)?),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Book { peers, removed })
    }

    fn write_book(connection: &Connection, book: &Book) -> rusqlite::Result<()> {
        connection.execute_batch("DELETE FROM peers; DELETE FROM removed_peers;")?;
        connection.execute("DELETE FROM kept WHERE key LIKE ?1", [format!("{WINDOW}%")])?;
        let mut window = connection.prepare("INSERT INTO kept (key, value) VALUES (?1, '')")?;
        let mut peer = connection.prepare(
            "INSERT INTO peers (key, device, name, address, since_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for kept in &book.peers {
            peer.execute(params![
                kept.public_key,
                kept.device,
                kept.name,
                kept.address,
                ms(kept.since)
            ])?;
            if kept.window {
                window.execute([format!("{WINDOW}{}", kept.public_key)])?;
            }
        }
        let mut removed =
            connection.prepare("INSERT INTO removed_peers (key, removed_ms) VALUES (?1, ?2)")?;
        for kept in &book.removed {
            removed.execute(params![kept.public_key, ms(kept.at)])?;
        }
        Ok(())
    }
}

impl Trail for PcStore {
    fn step(&self, footprint: &Footprint) -> Result<(), String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                connection.execute(
                    "INSERT INTO footprints (origin, at_ms, tool, input, ok, result, skilled) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        footprint.origin,
                        footprint.at_ms,
                        footprint.tool,
                        footprint.input,
                        footprint.ok,
                        footprint.result,
                        footprint.skilled
                    ],
                )?;
                connection.execute(
                    "DELETE FROM footprints WHERE at_ms < ?1",
                    [footprint.at_ms.saturating_sub(KEPT_FOR_MS)],
                )?;
                Ok(())
            })
        })
    }
}

impl Keep for PcStore {
    fn book(&self) -> Result<Book, String> {
        self.with(Self::read_book)
    }

    fn edit_book(&self, edit: &mut dyn FnMut(&mut Book) -> bool) -> Result<Option<Book>, String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                let mut book = Self::read_book(connection)?;
                if !edit(&mut book) {
                    return Ok(None);
                }
                Self::write_book(connection, &book)?;
                Ok(Some(book))
            })
        })
    }

    fn invite(&self) -> Option<Invite> {
        self.with(|connection| {
            connection
                .query_row("SELECT secret, until_ms FROM invite", [], |row| {
                    Ok(Invite {
                        secret: Secret::new(row.get(0)?),
                        until: seconds(row.get(1)?),
                    })
                })
                .optional()
        })
        .ok()
        .flatten()
    }

    fn put_invite(&self, invite: &Invite) -> Result<(), String> {
        self.with(|connection| {
            connection.execute(
                "INSERT INTO invite (only, secret, until_ms) VALUES (1, ?1, ?2) \
                 ON CONFLICT (only) DO UPDATE SET secret = excluded.secret, \
                 until_ms = excluded.until_ms",
                params![invite.secret.expose(), ms(invite.until)],
            )?;
            Ok(())
        })
    }

    fn close_invite(&self) {
        if let Err(error) = self.with(|connection| connection.execute("DELETE FROM invite", [])) {
            eprintln!("dotori: the invite stays open: {error}");
        }
    }

    fn seen(&self) -> Seen {
        self.with(|connection| {
            let mut select = connection.prepare("SELECT key, state, changed_ms FROM links")?;
            let peers = select
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        SeenPeer {
                            state: LinkState::from_code(&row.get::<_, String>(1)?)
                                .unwrap_or_default(),
                            at: seconds(row.get(2)?),
                            via: None,
                        },
                    ))
                })?
                .collect::<rusqlite::Result<HashMap<String, SeenPeer>>>()?;
            let mut peers = peers;
            let mut vias = connection.prepare("SELECT key, value FROM kept WHERE key LIKE ?1")?;
            for via in vias.query_map([format!("{VIA}%")], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })? {
                let (key, via) = via?;
                if let Some(peer) = key.strip_prefix(VIA).and_then(|peer| peers.get_mut(peer)) {
                    peer.via = Some(via);
                }
            }
            Ok(Seen { peers })
        })
        .unwrap_or_default()
    }

    fn keep_seen(&self, seen: &Seen) -> Result<(), String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                connection.execute("DELETE FROM links", [])?;
                connection.execute("DELETE FROM kept WHERE key LIKE ?1", [format!("{VIA}%")])?;
                let mut insert = connection
                    .prepare("INSERT INTO links (key, state, changed_ms) VALUES (?1, ?2, ?3)")?;
                let mut via =
                    connection.prepare("INSERT INTO kept (key, value) VALUES (?1, ?2)")?;
                for (key, peer) in &seen.peers {
                    insert.execute(params![key, peer.state.code(), ms(peer.at)])?;
                    if let Some(through) = &peer.via {
                        via.execute(params![format!("{VIA}{key}"), through])?;
                    }
                }
                Ok(())
            })
        })
    }
}

impl Logins for PcStore {
    fn ours(&self) -> Option<LoginCopy> {
        self.with(|connection| Self::login_copy(connection, OURS))
            .ok()
            .flatten()
    }

    fn keep_ours(&self, copy: &LoginCopy) -> Result<(), String> {
        self.with(|connection| Self::put_login_copy(connection, OURS, copy))
    }

    fn newer(&self) -> Option<LoginCopy> {
        self.with(|connection| {
            let ours = Self::login_copy(connection, OURS)?.map_or(0, |ours| ours.at);
            let taken = Self::logins_taken(connection)?;
            Ok(Self::login_copy(connection, THEIRS)?.filter(|theirs| theirs.at > ours.max(taken)))
        })
        .ok()
        .flatten()
    }

    fn taken(&self, at: i64) -> Result<(), String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                let taken = Self::logins_taken(connection)?.max(at);
                connection.execute(
                    "INSERT INTO kept (key, value) VALUES (?1, ?2) \
                     ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                    params![LOGINS_TAKEN, taken.to_string()],
                )?;
                connection.execute(
                    "DELETE FROM logins WHERE side = ?1 AND made_ms <= ?2",
                    params![THEIRS, taken],
                )?;
                Ok(())
            })
        })
    }
}

fn ms(seconds: u64) -> i64 {
    i64::try_from(seconds.saturating_mul(MS)).unwrap_or(i64::MAX)
}

fn seconds(ms: i64) -> u64 {
    u64::try_from(ms).unwrap_or(0) / MS
}

fn only_the_user(path: &Path) -> Result<(), String> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|error| format!("{}: {error}", folder.display()))?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    drop(file);
    Ok(())
}

#[cfg(test)]
#[path = "pc_store.test.rs"]
mod tests;
