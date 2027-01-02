//! The tokens the models used, counted by the quarter hour for each counter, model and kind of work, and
//! summed for the settings page. A counter is one usage file: it gets a random id when it is made
//! and counts only the calls of the PC it is on, so every row has one writer and its counts only
//! grow. A PC whose file is lost starts a new counter, and its old rows come back from the other
//! PCs under the old id. Linked PCs send each other their rows: a PC sends all it holds to a PC
//! that links, and its own rows again whenever they grow. A row taken from another PC keeps the
//! larger of each count, so rows that cross on the way still end up the same.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::versioned;
use dotori_core::clock::now_ms;
use dotori_core::llm::Meter;
use dotori_core::llm::Tokens;
use dotori_core::llm::Work;
use dotori_core::lock::locked;
use jiff::Timestamp;
use jiff::ZonedDateTime;
use jiff::tz::TimeZone;
use rusqlite::Connection;
use rusqlite::params;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::sync::Notify;
use tokio::time;

use crate::home::Home;

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS usage (\
    counter INTEGER NOT NULL, hour_ms INTEGER NOT NULL, model TEXT NOT NULL, work TEXT NOT NULL, \
    calls INTEGER NOT NULL, input_tokens INTEGER NOT NULL, cache_read_tokens INTEGER NOT NULL, \
    cache_write_tokens INTEGER NOT NULL, output_tokens INTEGER NOT NULL, seq INTEGER NOT NULL, \
    PRIMARY KEY (counter, hour_ms, model, work)) WITHOUT ROWID; \
    CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL)";

const UPGRADES: &[versioned::Upgrade<'static>] = &[];

/// The latest format of the file of usage this dotori reads.
#[cfg(feature = "window")]
pub(crate) fn format() -> i64 {
    versioned::format(UPGRADES)
}
const COLUMNS: &str = "counter, hour_ms, model, work, calls, input_tokens, cache_read_tokens, \
    cache_write_tokens, output_tokens";
const QUARTER_MS: i64 = 15 * 60 * 1000;
const KIND: &str = "usage";
const BATCH: usize = 500;
const SEND_EVERY: Duration = Duration::from_secs(60);

/// What one counter's calls to one model for one kind of work used in one quarter of an hour, which every time zone's days and hours start on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Row {
    pub(crate) counter: i64,
    pub(crate) hour_ms: i64,
    pub(crate) model: String,
    pub(crate) work: String,
    pub(crate) calls: u64,
    pub(crate) input: u64,
    pub(crate) cache_read: u64,
    pub(crate) cache_write: u64,
    pub(crate) output: u64,
}

impl Row {
    fn sum(&self) -> Sum {
        Sum {
            calls: self.calls,
            input: self.input,
            cache_read: self.cache_read,
            cache_write: self.cache_write,
            output: self.output,
        }
    }
}

/// The usage file of this PC, which also holds the rows the other PCs sent.
#[derive(Debug)]
pub(crate) struct Usage {
    path: PathBuf,
    connection: Mutex<Option<Connection>>,
    grew: Notify,
}

impl Usage {
    pub(crate) fn new(path: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            path,
            connection: Mutex::new(None),
            grew: Notify::new(),
        })
    }

    /// The usage file of the PC `home` is on.
    pub(crate) fn of(home: &Home) -> Arc<Self> {
        Self::new(home.usage())
    }

    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let mut held = locked(&self.connection);
        if held.is_none() {
            let opened = versioned::open(&self.path, "", SCHEMA, UPGRADES)?;
            let counter = getrandom::u64()
                .map_err(|error| format!("no random source: {error}"))?
                .cast_signed();
            opened
                .execute(
                    "INSERT OR IGNORE INTO meta (key, value) VALUES ('counter', ?1)",
                    [counter],
                )
                .map_err(|error| format!("{}: {error}", self.path.display()))?;
            *held = Some(opened);
        }
        let opened = held.as_ref().ok_or("no connection")?;
        let done = work(opened).map_err(|error| format!("{}: {error}", self.path.display()));
        if done.is_err() {
            *held = None;
        }
        done
    }

    /// Counts one call this PC made at `at_ms`.
    pub(crate) fn add(
        &self,
        at_ms: i64,
        model: &str,
        work: Work,
        tokens: Tokens,
    ) -> Result<(), String> {
        let hour_ms = at_ms - at_ms.rem_euclid(QUARTER_MS);
        self.with(|connection| {
            versioned::immediate(connection, |connection| {
                connection.execute(
                    "INSERT INTO meta (key, value) VALUES ('seq', 1) \
                     ON CONFLICT (key) DO UPDATE SET value = meta.value + 1",
                    [],
                )?;
                connection.execute(
                    "INSERT INTO usage (counter, hour_ms, model, work, calls, input_tokens, \
                     cache_read_tokens, cache_write_tokens, output_tokens, seq) \
                     VALUES ((SELECT value FROM meta WHERE key = 'counter'), ?1, ?2, ?3, 1, \
                     ?4, ?5, ?6, ?7, (SELECT value FROM meta WHERE key = 'seq')) \
                     ON CONFLICT (counter, hour_ms, model, work) DO UPDATE SET \
                     calls = calls + 1, \
                     input_tokens = input_tokens + excluded.input_tokens, \
                     cache_read_tokens = cache_read_tokens + excluded.cache_read_tokens, \
                     cache_write_tokens = cache_write_tokens + excluded.cache_write_tokens, \
                     output_tokens = output_tokens + excluded.output_tokens, \
                     seq = excluded.seq",
                    params![
                        hour_ms,
                        model,
                        work.name(),
                        count(tokens.input),
                        count(tokens.cache_read),
                        count(tokens.cache_write),
                        count(tokens.output),
                    ],
                )
            })
        })?;
        self.grew.notify_one();
        Ok(())
    }

    /// The rows from `since_ms` on, of every counter.
    pub(crate) fn since(&self, since_ms: i64) -> Result<Vec<Row>, String> {
        self.rows(
            &format!("SELECT {COLUMNS} FROM usage WHERE hour_ms >= ?1"),
            [since_ms],
        )
    }

    fn grown_after(&self, seq: i64) -> Result<(Vec<Row>, i64), String> {
        self.with(|connection| {
            let snapshot = connection.unchecked_transaction()?;
            let rows = read(
                &snapshot,
                &format!(
                    "SELECT {COLUMNS} FROM usage WHERE seq > ?1 \
                     AND counter = (SELECT value FROM meta WHERE key = 'counter')"
                ),
                [seq],
            )?;
            Ok((rows, seq_of(&snapshot)?))
        })
    }

    fn last_seq(&self) -> Result<i64, String> {
        self.with(seq_of)
    }

    fn rows(&self, sql: &str, values: impl rusqlite::Params) -> Result<Vec<Row>, String> {
        self.with(|connection| read(connection, sql, values))
    }

    /// Takes rows another PC sent, keeping the larger of each count.
    pub(crate) fn take(&self, rows: &[Row]) -> Result<(), String> {
        self.with(|connection| {
            versioned::immediate(connection, |connection| {
                let mut statement = connection.prepare(
                    "INSERT INTO usage (counter, hour_ms, model, work, calls, input_tokens, \
                     cache_read_tokens, cache_write_tokens, output_tokens, seq) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0) \
                     ON CONFLICT (counter, hour_ms, model, work) DO UPDATE SET \
                     calls = max(calls, excluded.calls), \
                     input_tokens = max(input_tokens, excluded.input_tokens), \
                     cache_read_tokens = max(cache_read_tokens, excluded.cache_read_tokens), \
                     cache_write_tokens = max(cache_write_tokens, excluded.cache_write_tokens), \
                     output_tokens = max(output_tokens, excluded.output_tokens)",
                )?;
                for row in rows {
                    statement.execute(params![
                        row.counter,
                        row.hour_ms,
                        row.model,
                        row.work,
                        count(row.calls),
                        count(row.input),
                        count(row.cache_read),
                        count(row.cache_write),
                        count(row.output),
                    ])?;
                }
                Ok(())
            })
        })
    }
}

fn seq_of(connection: &Connection) -> rusqlite::Result<i64> {
    connection.query_row(
        "SELECT coalesce((SELECT value FROM meta WHERE key = 'seq'), 0)",
        [],
        |row| row.get(0),
    )
}

fn read(
    connection: &Connection,
    sql: &str,
    values: impl rusqlite::Params,
) -> rusqlite::Result<Vec<Row>> {
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map(values, |row| {
        Ok(Row {
            counter: row.get(0)?,
            hour_ms: row.get(1)?,
            model: row.get(2)?,
            work: row.get(3)?,
            calls: row.get::<_, i64>(4)?.unsigned_abs(),
            input: row.get::<_, i64>(5)?.unsigned_abs(),
            cache_read: row.get::<_, i64>(6)?.unsigned_abs(),
            cache_write: row.get::<_, i64>(7)?.unsigned_abs(),
            output: row.get::<_, i64>(8)?.unsigned_abs(),
        })
    })?;
    rows.collect()
}

fn count(tokens: u64) -> i64 {
    i64::try_from(tokens).unwrap_or(i64::MAX)
}

/// Counts the model calls into a usage file, writing off the async workers.
#[derive(Debug)]
pub(crate) struct Counting(pub(crate) Arc<Usage>);

impl Meter for Counting {
    fn count(&self, model: &str, work: Work, tokens: Tokens) {
        let at_ms = now_ms();
        let usage = Arc::clone(&self.0);
        let model = model.to_owned();
        let write = move || {
            if let Err(error) = usage.add(at_ms, &model, work, tokens) {
                eprintln!("dotori: a model call's tokens were not counted: {error}");
            }
        };
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => drop(runtime.spawn_blocking(write)),
            Err(_) => write(),
        }
    }
}

fn send_rows(rows: &[Row], mut send: impl FnMut(Value)) {
    for batch in rows.chunks(BATCH) {
        send(json!({ "kind": KIND, "rows": batch }));
    }
}

/// Takes what another PC says about the usage. Says whether it was about it.
pub(crate) fn hear(usage: &Usage, hub: &Hub, heard: &Heard) -> bool {
    match heard.message.get("kind").and_then(Value::as_str) {
        Some("linked") => {
            match usage.since(i64::MIN) {
                Ok(rows) => send_rows(&rows, |message| {
                    hub.send(&heard.public_key, message);
                }),
                Err(error) => eprintln!("dotori: the usage was not sent: {error}"),
            }
            false
        }
        Some(KIND) => {
            let rows = heard
                .message
                .get("rows")
                .and_then(|rows| serde_json::from_value::<Vec<Row>>(rows.clone()).ok());
            match rows.map(|rows| usage.take(&rows)) {
                Some(Ok(())) => {}
                Some(Err(error)) => eprintln!(
                    "dotori: the usage from {} was not kept: {error}",
                    heard.device
                ),
                None => eprintln!("dotori: the usage from {} did not read", heard.device),
            }
            true
        }
        _ => false,
    }
}

/// Sends this PC's rows to every linked PC soon after they grow.
pub(crate) async fn share(usage: Arc<Usage>, hub: Arc<Hub>) {
    let mut sent = usage.last_seq().unwrap_or(0);
    loop {
        usage.grew.notified().await;
        time::sleep(SEND_EVERY).await;
        match usage.grown_after(sent) {
            Ok((rows, last)) => {
                send_rows(&rows, |message| hub.broadcast(&message));
                sent = last;
            }
            Err(error) => eprintln!("dotori: the usage was not sent: {error}"),
        }
    }
}

/// The span of time the settings page sums.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Span {
    #[default]
    Today,
    Week,
    Month,
    All,
}

impl Span {
    pub(crate) const ALL: [Self; 4] = [Self::Today, Self::Week, Self::Month, Self::All];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Week => "week",
            Self::Month => "month",
            Self::All => "all",
        }
    }
}

/// Counts summed over many rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Sum {
    pub(crate) calls: u64,
    pub(crate) input: u64,
    pub(crate) cache_read: u64,
    pub(crate) cache_write: u64,
    pub(crate) output: u64,
}

impl Sum {
    fn add(&mut self, other: Sum) {
        self.calls += other.calls;
        self.input += other.input;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.output += other.output;
    }

    /// Every token, read, written or cached.
    pub(crate) fn tokens(self) -> u64 {
        self.input + self.cache_read + self.cache_write + self.output
    }
}

/// One bar of the chart: the hour, day or month it covers, and its tokens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Bar {
    pub(crate) start: ZonedDateTime,
    pub(crate) tokens: u64,
}

/// What the settings page shows for a span.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Report {
    pub(crate) total: Sum,
    /// Each model, the most tokens first.
    pub(crate) models: Vec<(String, Sum)>,
    /// Each kind of work that used any token, in the order of [`Work::ALL`].
    pub(crate) works: Vec<(Work, Sum)>,
    /// Hours for today, days for a week or a month, and months since the first row for all.
    pub(crate) bars: Vec<Bar>,
}

fn start(span: Span, now: &ZonedDateTime, rows: &[Row]) -> Result<ZonedDateTime, jiff::Error> {
    let today = now.start_of_day()?;
    Ok(match span {
        Span::Today => today,
        Span::Week => today.checked_sub(jiff::Span::new().days(6))?,
        Span::Month => today.checked_sub(jiff::Span::new().days(29))?,
        Span::All => {
            let first = rows
                .iter()
                .map(|row| row.hour_ms)
                .min()
                .map_or(Ok(now.clone()), |ms| {
                    Timestamp::from_millisecond(ms)
                        .map(|at| at.to_zoned_datetime(now.time_zone().clone()))
                })?;
            first.first_of_month()?.start_of_day()?
        }
    })
}

/// The first millisecond that `span` sums, for reading only the rows it needs.
pub(crate) fn since_ms(span: Span, zone: &TimeZone) -> i64 {
    let now = ZonedDateTime::now().with_time_zone(zone.clone());
    match span {
        Span::All => i64::MIN,
        span => start(span, &now, &[]).map_or(i64::MIN, |start| start.timestamp().as_millisecond()),
    }
}

/// Sums `rows` over `span`, which ends at `now`.
pub(crate) fn report(rows: &[Row], span: Span, now: &ZonedDateTime) -> Report {
    let Ok(start) = start(span, now, rows) else {
        return Report::default();
    };
    let step = match span {
        Span::Today => jiff::Span::new().hours(1),
        Span::Week | Span::Month => jiff::Span::new().days(1),
        Span::All => jiff::Span::new().months(1),
    };
    let mut bars = Vec::new();
    let mut at = start.clone();
    while at <= *now {
        bars.push(Bar {
            start: at.clone(),
            tokens: 0,
        });
        match at.checked_add(step) {
            Ok(next) => at = next,
            Err(_) => break,
        }
    }
    let starts: Vec<i64> = bars
        .iter()
        .map(|bar| bar.start.timestamp().as_millisecond())
        .collect();
    let from = start.timestamp().as_millisecond();
    let mut total = Sum::default();
    let mut models: BTreeMap<&str, Sum> = BTreeMap::new();
    let mut works: BTreeMap<Work, Sum> = BTreeMap::new();
    for row in rows.iter().filter(|row| row.hour_ms >= from) {
        let sum = row.sum();
        total.add(sum);
        models.entry(&row.model).or_default().add(sum);
        if let Some(work) = Work::named(&row.work) {
            works.entry(work).or_default().add(sum);
        }
        let at = starts.partition_point(|start| *start <= row.hour_ms);
        if let Some(bar) = at.checked_sub(1).and_then(|at| bars.get_mut(at)) {
            bar.tokens += sum.tokens();
        }
    }
    let mut models: Vec<(String, Sum)> = models
        .into_iter()
        .map(|(model, sum)| (model.to_owned(), sum))
        .collect();
    models.sort_by(|a, b| b.1.tokens().cmp(&a.1.tokens()).then(a.0.cmp(&b.0)));
    Report {
        total,
        models,
        works: works.into_iter().collect(),
        bars,
    }
}

#[cfg(test)]
#[path = "usage.test.rs"]
mod tests;
