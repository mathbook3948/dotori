use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_core::BoxFuture;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::lock::locked;
use dotori_core::message::Role;
use dotori_core::record::Marked;
use dotori_core::record::Record;
use dotori_core::record::RecordError;
use dotori_core::record::RecordStore;
use dotori_core::sub_session::CUT_OFF;
use rusqlite::Connection;
use rusqlite::OpenFlags;
use rusqlite::OptionalExtension;
use rusqlite::params;
use tokio::sync::watch;
use uuid::Uuid;

use crate::record::form::Line;
use crate::versioned;
pub use copies::Copied;
pub use forgetting::Described;
pub use forgetting::Forgot;
pub use forgetting::Forgotten;
pub use forgetting::Taken;
pub use forgetting::Told;
pub use past::Numbered;
pub use past::Past;
pub use past::Stretch;

mod cards;
mod copies;
mod earlier;
mod forgetting;
mod past;

const PRAGMAS: &str = "PRAGMA synchronous = FULL; PRAGMA secure_delete = ON;";
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS records (
    id TEXT PRIMARY KEY,
    device TEXT NOT NULL,
    at_ms INTEGER NOT NULL,
    kind TEXT NOT NULL,
    channel TEXT,
    place TEXT,
    sender_id TEXT,
    sender_name TEXT,
    role TEXT,
    text TEXT,
    line TEXT NOT NULL,
    topic TEXT
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS arrived (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE
);
CREATE TRIGGER IF NOT EXISTS records_never_change BEFORE UPDATE ON records
WHEN OLD.kind != 'unread' OR NEW.id != OLD.id OR NEW.device != OLD.device OR NEW.line != OLD.line
BEGIN SELECT RAISE(ABORT, 'the raw record never changes'); END;
CREATE TABLE IF NOT EXISTS forgotten (
    n INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    device TEXT NOT NULL,
    held INTEGER NOT NULL DEFAULT 0
);
DROP TRIGGER IF EXISTS records_never_shrink;
CREATE TRIGGER IF NOT EXISTS records_shrink_only_when_forgotten BEFORE DELETE ON records
WHEN NOT EXISTS (SELECT 1 FROM forgotten WHERE id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'the raw record loses only what the owner asked to forget'); END;
CREATE TRIGGER IF NOT EXISTS forgotten_never_changes BEFORE UPDATE ON forgotten
WHEN NEW.n != OLD.n OR NEW.id != OLD.id OR NEW.device != OLD.device OR NEW.held < OLD.held
BEGIN SELECT RAISE(ABORT, 'what was forgotten stays forgotten'); END;
CREATE TRIGGER IF NOT EXISTS forgotten_never_shrinks BEFORE DELETE ON forgotten
BEGIN SELECT RAISE(ABORT, 'what was forgotten stays forgotten'); END;
";

const UPGRADES: &[versioned::Upgrade<'static>] = &[&columns_filled_later, &topic_column];

/// The latest format of a record file this dotori reads.
pub fn format() -> i64 {
    versioned::format(UPGRADES)
}

/// Gives a record file of this or an earlier format the triggers that refuse edits, where it has
/// none.
pub fn guard(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch(SCHEMA)
}

fn columns_filled_later(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch(
        "DROP TRIGGER records_never_change;
         CREATE TRIGGER records_never_change BEFORE UPDATE ON records
         WHEN OLD.kind != 'unread' OR NEW.id != OLD.id OR NEW.device != OLD.device OR NEW.line != OLD.line
         BEGIN SELECT RAISE(ABORT, 'the raw record never changes'); END;",
    )
}

fn topic_column(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch("ALTER TABLE records ADD COLUMN topic TEXT;")
}

/// The raw record in SQLite, one file per year in one folder, such as `2026.sqlite3`.
/// Each record has a UUID v7 number that only grows on this PC, the PC that made it, its full
/// form, and its time, channel, place, sender, role, and text in their own columns for search.
/// Triggers refuse edits.
#[derive(Clone, Debug)]
pub struct SqliteStore {
    folder: Arc<PathBuf>,
    device: Arc<str>,
    book: Arc<Mutex<Book>>,
    grown: Arc<watch::Sender<()>>,
}

#[derive(Debug, Default)]
struct Book {
    years: BTreeMap<i64, Connection>,
    last: Option<Uuid>,
}

impl SqliteStore {
    /// `device` names this PC in every record it makes. The folder is created on first use.
    pub fn new(folder: impl Into<PathBuf>, device: impl Into<Arc<str>>) -> Self {
        Self {
            folder: Arc::new(folder.into()),
            device: device.into(),
            book: Arc::new(Mutex::new(Book::default())),
            grown: Arc::new(watch::Sender::new(())),
        }
    }

    fn with<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Book, &Path, &str) -> Result<T, RecordError> + Send + 'static,
    ) -> BoxFuture<'static, Result<T, RecordError>> {
        let folder = Arc::clone(&self.folder);
        let device = Arc::clone(&self.device);
        let book = Arc::clone(&self.book);
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let mut held = locked(&book);
                let done = work(&mut held, &folder, &device);
                if done.is_err() {
                    held.years.clear();
                }
                done
            })
            .await
            .unwrap_or_else(|error| Err(fail(format!("record task failed: {error}"))))
        })
    }

    /// Whether no year file holds a record yet. The files are only read, so the folder can still
    /// be replaced afterwards.
    pub async fn is_empty(&self) -> Result<bool, RecordError> {
        self.with(|_, folder, _| {
            for year in years(folder)? {
                let path = folder.join(format!("{year:04}.sqlite3"));
                let connection =
                    Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)
                        .map_err(fail)?;
                let held =
                    connection.query_row("SELECT EXISTS(SELECT 1 FROM records)", [], |row| {
                        row.get::<_, bool>(0)
                    });
                match held {
                    Ok(true) => return Ok(false),
                    Ok(false) => {}
                    Err(error) if error.to_string().contains("no such table") => {}
                    Err(error) => return Err(fail(error)),
                }
            }
            Ok(true)
        })
        .await
    }

    /// The number of the newest record of the message `message` heard on `channel`, if it is
    /// kept yet.
    pub async fn heard(&self, channel: &str, message: &str) -> Result<Option<String>, RecordError> {
        let (channel, message) = (channel.to_owned(), message.to_owned());
        self.with(move |book, folder, _| {
            for year in years(folder)?.into_iter().rev() {
                let found = book
                    .year(folder, year)?
                    .query_row(
                        "SELECT id FROM records WHERE kind = 'heard' AND channel = ?1 \
                         AND json_extract(line, '$.entry.message.id') = ?2 \
                         ORDER BY id DESC LIMIT 1",
                        [&channel, &message],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(fail)?;
                if found.is_some() {
                    return Ok(found);
                }
            }
            Ok(None)
        })
        .await
    }

    /// The newest result of a job that the sub-session provider `provider` was handed, on
    /// whichever PC it ran, leaving out the jobs that were stopped and those whose dotori quit, as
    /// they say nothing of the provider.
    pub async fn last_returned(&self, provider: &str) -> Result<Option<Record>, RecordError> {
        let provider = provider.to_owned();
        self.with(move |book, folder, _| {
            for year in years(folder)?.into_iter().rev() {
                let found: Option<String> = book
                    .year(folder, year)?
                    .query_row(
                        "SELECT line FROM records WHERE kind = 'sub_task_returned' \
                         AND json_extract(line, '$.entry.spec.provider') = ?1 \
                         AND json_extract(line, '$.entry.stopped') IS NOT TRUE \
                         AND json_extract(line, '$.entry.result.failed') IS NOT ?2 \
                         AND json_extract(line, '$.entry.result.failed') IS NOT 'stopped' \
                         ORDER BY id DESC LIMIT 1",
                        [provider.as_str(), CUT_OFF],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(fail)?;
                if let Some(line) = found {
                    return parse(&line).map(Some).map_err(fail);
                }
            }
            Ok(None)
        })
        .await
    }

    /// Like [`Self::heard`], but waits until the message is kept. The main session writes its
    /// record beside its work, so a tool can run before the message that asked for it is kept.
    pub async fn once_heard(&self, channel: &str, message: &str) -> Result<String, RecordError> {
        let mut grown = self.grown.subscribe();
        loop {
            grown.borrow_and_update();
            if let Some(found) = self.heard(channel, message).await? {
                return Ok(found);
            }
            grown.changed().await.map_err(fail)?;
        }
    }

    /// The text of the newest message heard on `channel` in `place`, if one is kept.
    pub async fn last_heard(
        &self,
        channel: &str,
        place: &str,
    ) -> Result<Option<String>, RecordError> {
        let (channel, place) = (channel.to_owned(), place.to_owned());
        self.with(move |book, folder, _| {
            for year in years(folder)?.into_iter().rev() {
                let found = book
                    .year(folder, year)?
                    .query_row(
                        "SELECT text FROM records WHERE kind = 'heard' AND channel = ?1 \
                         AND place = ?2 ORDER BY id DESC LIMIT 1",
                        [&channel, &place],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(fail)?;
                if found.is_some() {
                    return Ok(found);
                }
            }
            Ok(None)
        })
        .await
    }

    /// Whether the message `id` was heard on `channel` in `place`, on any PC.
    pub async fn was_heard(
        &self,
        channel: &str,
        place: &str,
        id: &str,
    ) -> Result<bool, RecordError> {
        let (channel, place, id) = (channel.to_owned(), place.to_owned(), id.to_owned());
        self.with(move |book, folder, _| {
            for year in years(folder)?.into_iter().rev() {
                let found = book
                    .year(folder, year)?
                    .query_row(
                        "SELECT EXISTS (SELECT 1 FROM records WHERE kind = 'heard' \
                         AND channel = ?1 AND place = ?2 \
                         AND json_extract(line, '$.entry.message.id') = ?3)",
                        [&channel, &place, &id],
                        |row| row.get(0),
                    )
                    .map_err(fail)?;
                if found {
                    return Ok(true);
                }
            }
            Ok(false)
        })
        .await
    }
}

impl Book {
    fn year(&mut self, folder: &Path, year: i64) -> Result<&mut Connection, RecordError> {
        match self.years.entry(year) {
            std::collections::btree_map::Entry::Occupied(held) => Ok(held.into_mut()),
            std::collections::btree_map::Entry::Vacant(free) => {
                Ok(free.insert(open(&folder.join(format!("{year:04}.sqlite3")))?))
            }
        }
    }

    fn seed(&mut self, folder: &Path) -> Result<(), RecordError> {
        for year in years(folder)? {
            let highest: Option<String> = self
                .year(folder, year)?
                .query_row(
                    "SELECT max(id) FROM \
                     (SELECT id FROM records UNION ALL SELECT id FROM forgotten WHERE held = 1)",
                    [],
                    |row| row.get(0),
                )
                .map_err(fail)?;
            if let Some(highest) = highest {
                let highest = Uuid::parse_str(&highest).map_err(fail)?;
                self.last = self.last.max(Some(highest));
            }
        }
        Ok(())
    }

    fn next_id(&mut self, at_ms: u64) -> Uuid {
        let secs = at_ms / 1000;
        let nanos = u32::try_from(at_ms % 1000).unwrap_or(0) * 1_000_000;
        let fresh = Uuid::new_v7(uuid::Timestamp::from_unix(uuid::NoContext, secs, nanos));
        let id = match self.last {
            Some(last) if fresh <= last => Uuid::from_u128(last.as_u128().wrapping_add(1)),
            _ => fresh,
        };
        self.last = Some(id);
        id
    }
}

fn open(path: &Path) -> Result<Connection, RecordError> {
    versioned::open(path, PRAGMAS, SCHEMA, UPGRADES).map_err(fail)
}

fn years(folder: &Path) -> Result<Vec<i64>, RecordError> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(fail(error)),
    };
    let mut years = Vec::new();
    for entry in entries {
        let name = entry.map_err(fail)?.file_name();
        let Some(year) = name
            .to_str()
            .and_then(|name| name.strip_suffix(".sqlite3"))
            .filter(|stem| stem.len() == 4 && stem.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|stem| stem.parse().ok())
        else {
            continue;
        };
        years.push(year);
    }
    years.sort_unstable();
    Ok(years)
}

/// The UTC year `at` falls in.
pub fn year_of(at: SystemTime) -> i64 {
    let seconds = match at.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_secs()).unwrap_or(i64::MAX),
        Err(before) => -i64::try_from(before.duration().as_secs()).unwrap_or(i64::MAX),
    };
    let shifted = seconds.div_euclid(86_400) + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    year_of_era + era * 400 + i64::from(month_index >= 10)
}

fn parse(line: &str) -> Result<Record, String> {
    serde_json::from_str::<Line>(line)
        .map_err(|error| error.to_string())
        .and_then(Line::into_record)
}

impl RecordStore for SqliteStore {
    fn load(&self) -> BoxFuture<'_, Result<Vec<Record>, RecordError>> {
        Box::pin(async move {
            Ok(self
                .load_marked()
                .await?
                .into_iter()
                .map(|marked| marked.record)
                .collect())
        })
    }

    fn load_marked(&self) -> BoxFuture<'_, Result<Vec<Marked>, RecordError>> {
        self.with(|book, folder, own| {
            let mut found = Vec::new();
            let mut highest = None;
            let mut unread = 0_usize;
            for year in years(folder)? {
                let connection = book.year(folder, year)?;
                let rows: Vec<(String, String, String, String)> = connection
                    .prepare("SELECT id, device, line, kind FROM records")
                    .and_then(|mut query| {
                        query
                            .query_map([], |row| {
                                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                            })?
                            .collect()
                    })
                    .map_err(fail)?;
                for (id, device, line, kind) in rows {
                    let number = Uuid::parse_str(&id)
                        .map_err(|error| fail(format!("record {id}: {error}")))?;
                    highest = highest.max(Some(number));
                    let Ok(record) = parse(&line) else {
                        unread += 1;
                        continue;
                    };
                    if kind == UNREAD {
                        fill_columns(connection, &id, &record)?;
                    }
                    found.push((
                        number,
                        Marked {
                            record,
                            here: device == own,
                            device: Some(device),
                        },
                    ));
                }
            }
            if unread > 0 {
                eprintln!(
                    "dotori: {unread} records are left unread, written by a newer dotori or damaged"
                );
            }
            found.sort_by_key(|(number, _)| *number);
            book.last = book.last.max(highest);
            Ok(found.into_iter().map(|(_, marked)| marked).collect())
        })
    }

    fn append(&self, records: Vec<Record>) -> BoxFuture<'_, Result<(), RecordError>> {
        let grown = Arc::clone(&self.grown);
        self.with(move |book, folder, device| {
            let Some(first) = records.first() else {
                return Ok(());
            };
            if book.last.is_none() {
                book.seed(folder)?;
            }
            let year = year_of(first.at);
            let lines: Vec<Line> = records.iter().map(Line::of).collect();
            let ids: Vec<Uuid> = lines
                .iter()
                .map(|line| book.next_id(line.at_ms()))
                .collect();
            let connection = book.year(folder, year)?;
            let batch = connection.transaction().map_err(fail)?;
            for ((record, line), id) in records.iter().zip(&lines).zip(&ids) {
                let text = serde_json::to_string(line).map_err(fail)?;
                insert_and_note_arrival(
                    &batch,
                    &id.to_string(),
                    device,
                    line.at_ms(),
                    &Columns::of(record),
                    &text,
                )?;
            }
            batch.commit().map_err(fail)?;
            grown.send_replace(());
            Ok(())
        })
    }
}

fn held(book: &mut Book, folder: &Path, id: &str) -> Result<Option<(i64, String)>, RecordError> {
    for year in years(folder)? {
        let device: Option<String> = book
            .year(folder, year)?
            .query_row("SELECT device FROM records WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()
            .map_err(fail)?;
        if let Some(device) = device {
            return Ok(Some((year, device)));
        }
    }
    Ok(None)
}

fn insert_and_note_arrival(
    batch: &rusqlite::Transaction<'_>,
    id: &str,
    device: &str,
    at_ms: u64,
    columns: &Columns,
    line: &str,
) -> Result<bool, RecordError> {
    let added = batch
        .execute(
            "INSERT OR IGNORE INTO records \
             (id, device, at_ms, kind, channel, place, sender_id, sender_name, role, text, line, topic) \
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12 \
             WHERE NOT EXISTS (SELECT 1 FROM forgotten WHERE id = ?1 AND device = ?2)",
            params![
                id,
                device,
                i64::try_from(at_ms).unwrap_or(i64::MAX),
                columns.kind,
                columns.channel,
                columns.place,
                columns.sender_id,
                columns.sender_name,
                columns.role,
                columns.text,
                line,
                columns.topic
            ],
        )
        .map_err(fail)?;
    if added > 0 {
        batch
            .execute("INSERT INTO arrived (id) VALUES (?1)", [id])
            .map_err(fail)?;
    }
    Ok(added > 0)
}

const UNREAD: &str = "unread";

fn fill_columns(connection: &Connection, id: &str, record: &Record) -> Result<(), RecordError> {
    let columns = Columns::of(record);
    let at_ms = record.at.duration_since(UNIX_EPOCH).map_or(0, |since| {
        i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
    });
    connection
        .execute(
            "UPDATE records SET at_ms = ?2, kind = ?3, channel = ?4, place = ?5, sender_id = ?6, \
             sender_name = ?7, role = ?8, text = ?9, topic = ?10 WHERE id = ?1",
            params![
                id,
                at_ms,
                columns.kind,
                columns.channel,
                columns.place,
                columns.sender_id,
                columns.sender_name,
                columns.role,
                columns.text,
                columns.topic
            ],
        )
        .map_err(fail)?;
    Ok(())
}

#[derive(Default)]
pub(super) struct Columns {
    kind: Cow<'static, str>,
    channel: Option<String>,
    place: Option<String>,
    sender_id: Option<String>,
    sender_name: Option<String>,
    role: Option<&'static str>,
    text: Option<String>,
    topic: Option<String>,
}

impl Columns {
    /// The columns of a line this dotori cannot read, such as one a newer dotori wrote. The line
    /// is kept as it came, and a dotori that reads it fills the columns when it loads the record.
    pub(super) fn unread() -> Self {
        Self {
            kind: Cow::Borrowed(UNREAD),
            ..Self::default()
        }
    }

    pub(super) fn of(record: &Record) -> Self {
        let mut columns = Self::of_entry(&record.entry);
        columns.topic = record.topic.clone();
        columns
    }

    fn of_entry(entry: &Entry) -> Self {
        match entry {
            Entry::Heard { message, .. } => Self {
                kind: Cow::Borrowed("heard"),
                channel: Some(message.address.channel.as_str().to_owned()),
                place: Some(message.address.place.as_str().to_owned()),
                sender_id: Some(message.sender.id.as_str().to_owned()),
                sender_name: Some(message.sender.name.clone()),
                role: Some(match message.sender.role {
                    Role::Owner | Role::Dotori | Role::Routine => "owner",
                    Role::CheckIn | Role::Other => "other",
                }),
                text: Some(message.content.as_str().to_owned()),
                ..Self::default()
            },
            Entry::Acted { actions, .. } => {
                let said: Vec<&str> = actions
                    .iter()
                    .filter_map(|action| match action {
                        Action::Say { content, .. } => Some(content.as_str()),
                        Action::UseTool(_) | Action::Delegate(_) => None,
                    })
                    .collect();
                Self {
                    kind: Cow::Borrowed("acted"),
                    role: Some("assistant"),
                    text: (!said.is_empty()).then(|| said.join("\n")),
                    ..Self::default()
                }
            }
            Entry::ToolReturned { .. } => Self {
                kind: Cow::Borrowed("tool_returned"),
                ..Self::default()
            },
            Entry::SubSessionReturned { spec, outcome, .. } => Self {
                kind: Cow::Borrowed("sub_task_returned"),
                text: Some(format!("{}\n{}", spec.title, outcome.text())),
                ..Self::default()
            },
            Entry::SubSessionAway { .. } => Self {
                kind: Cow::Borrowed("sub_session_away"),
                ..Self::default()
            },
            Entry::Refused(_) => Self {
                kind: Cow::Borrowed("refused"),
                ..Self::default()
            },
            Entry::DeliveryFailed { .. } => Self {
                kind: Cow::Borrowed("delivery_failed"),
                ..Self::default()
            },
            Entry::ModelFailed { .. } => Self {
                kind: Cow::Borrowed("model_failed"),
                ..Self::default()
            },
            Entry::ChannelEnded { channel, .. } => Self {
                kind: Cow::Borrowed("channel_ended"),
                channel: Some(channel.as_str().to_owned()),
                ..Self::default()
            },
            Entry::Unsent { .. } => Self {
                kind: Cow::Borrowed("unsent"),
                ..Self::default()
            },
            Entry::Summarized { .. } => Self {
                kind: Cow::Borrowed("summarized"),
                ..Self::default()
            },
            Entry::Card(_) => Self {
                kind: Cow::Borrowed("card"),
                ..Self::default()
            },
            Entry::Recalled { .. } => Self {
                kind: Cow::Borrowed("recalled"),
                ..Self::default()
            },
        }
    }
}

fn fail(error: impl std::fmt::Display) -> RecordError {
    RecordError {
        detail: error.to_string(),
    }
}

#[cfg(test)]
#[path = "sqlite.test.rs"]
mod tests;
