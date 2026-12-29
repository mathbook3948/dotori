//! A home folder for a test daemon: its settings, and what the daemon wrote there.

use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;
use tokio::time;

use crate::support::daemon::WAIT;

pub const OFFLINE: &str = "http://127.0.0.1:9";
pub fn home(name: &str) -> PathBuf {
    let home = std::env::temp_dir().join(format!("dotori-e2e-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a home");
    home
}

pub fn settings(home: &Path, model: std::net::SocketAddr) {
    let parts = [
        (
            "model",
            serde_json::json!({
                "provider": "openai-compatible",
                "base_url": format!("http://{model}/v1"),
                "model": "fake",
            }),
        ),
        (
            "browser",
            serde_json::json!({ "path": "no-browser-in-e2e" }),
        ),
        (
            "memory",
            serde_json::json!({
                "embeddings": { "base_url": format!("http://{model}/v1"), "model": "fake" },
            }),
        ),
    ];
    std::fs::create_dir_all(home.join("data")).expect("a data folder");
    let mut store =
        rusqlite::Connection::open(home.join("data").join("settings.sqlite3")).expect("settings");
    store.busy_timeout(WAIT).expect("waits");
    store
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS parts (name TEXT PRIMARY KEY, value TEXT NOT NULL); \
             CREATE TABLE IF NOT EXISTS part_times (name TEXT PRIMARY KEY, changed_ms INTEGER NOT NULL); \
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL); \
             PRAGMA user_version = 1;",
        )
        .expect("made");
    let written = store
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .expect("writing");
    for (name, value) in parts {
        written
            .execute(
                "INSERT OR REPLACE INTO parts (name, value) VALUES (?1, ?2)",
                [name, &value.to_string()],
            )
            .expect("kept");
    }
    written
        .execute(
            "INSERT INTO meta (key, value) VALUES ('changes', 1) \
             ON CONFLICT (key) DO UPDATE SET value = meta.value + 1",
            [],
        )
        .expect("counted");
    written.commit().expect("written");
}

pub fn instructions(home: &Path) -> Option<Value> {
    let settings =
        rusqlite::Connection::open(home.join("data").join("settings.sqlite3")).expect("settings");
    let kept: Option<String> = settings
        .query_row(
            "SELECT value FROM parts WHERE name = 'instructions'",
            [],
            |row| row.get(0),
        )
        .ok();
    kept.map(|kept| serde_json::from_str(&kept).expect("json"))
}

/// Keeps the PC at `home` from storing anything in its record until the result is dropped.
#[allow(dead_code, reason = "not every test program needs it")]
pub fn record_held(home: &Path) -> Vec<rusqlite::Connection> {
    std::fs::read_dir(home.join("data").join("record"))
        .expect("a record")
        .map(|file| file.expect("a file").path())
        .filter(|file| {
            file.extension()
                .is_some_and(|extension| extension == "sqlite3")
        })
        .map(|file| {
            let record = rusqlite::Connection::open(file).expect("a record");
            record
                .busy_timeout(std::time::Duration::from_secs(5))
                .expect("set");
            record.execute_batch("BEGIN IMMEDIATE").expect("held");
            record
        })
        .collect()
}

pub fn recorded(home: &Path) -> Vec<String> {
    let mut texts = Vec::new();
    let Ok(files) = std::fs::read_dir(home.join("data").join("record")) else {
        return texts;
    };
    for file in files {
        let file = file.expect("a file").path();
        if file.extension().and_then(|extension| extension.to_str()) != Some("sqlite3") {
            continue;
        }
        let record = rusqlite::Connection::open(&file).expect("a record");
        let mut lines = record.prepare("SELECT line FROM records").expect("lines");
        texts.extend(
            lines
                .query_map([], |row| row.get::<_, String>(0))
                .expect("read")
                .map(|line| line.expect("a line")),
        );
    }
    texts
}

pub fn routines_named(home: &Path, name: &str) -> i64 {
    let named = format!("\"name\": \"{name}\"");
    let Ok(files) = std::fs::read_dir(home.join("data").join("routines")) else {
        return 0;
    };
    let count = files
        .filter_map(Result::ok)
        .filter(|file| {
            file.path()
                .extension()
                .is_some_and(|extension| extension == "js")
        })
        .filter(|file| {
            std::fs::read_to_string(file.path()).is_ok_and(|source| source.contains(&named))
        })
        .count();
    i64::try_from(count).unwrap_or(i64::MAX)
}

pub fn kept(home: &Path, key: &str) -> Option<String> {
    let store = home.join("pc.sqlite3");
    if !store.exists() {
        return None;
    }
    let store = rusqlite::Connection::open(store).ok()?;
    store.busy_timeout(WAIT).ok()?;
    store
        .query_row("SELECT value FROM kept WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .ok()
}

pub fn keep(home: &Path, key: &str, value: &str) {
    let store = rusqlite::Connection::open(home.join("pc.sqlite3")).expect("the PC's store");
    store.busy_timeout(WAIT).expect("waits");
    store
        .execute(
            "INSERT INTO kept (key, value) VALUES (?1, ?2) \
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )
        .expect("kept");
}

/// The key pair the PC at `home` links with, opened from its store with the key file a test
/// daemon keeps in place of the keychain.
pub async fn identity(home: &Path) -> dotori_link::Identity {
    use chacha20poly1305::KeyInit;
    use chacha20poly1305::XChaCha20Poly1305;
    use chacha20poly1305::XNonce;
    use chacha20poly1305::aead::Aead;
    use chacha20poly1305::aead::Payload;

    let sealed: Vec<u8> = time::timeout(WAIT, async {
        loop {
            let found = rusqlite::Connection::open(home.join("pc.sqlite3"))
                .and_then(|store| {
                    store.busy_timeout(WAIT)?;
                    store.query_row(
                        "SELECT sealed FROM sealed WHERE name = 'identity'",
                        [],
                        |row| row.get(0),
                    )
                })
                .ok();
            if let Some(found) = found {
                return found;
            }
            time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the identity kept in time");
    let key = std::fs::read(home.join("data").join("pc.key")).expect("the PC's key file");
    let (nonce, body) = sealed.split_at(24);
    let opened = XChaCha20Poly1305::new_from_slice(&key)
        .expect("a key")
        .decrypt(
            &XNonce::try_from(nonce).expect("a nonce"),
            Payload {
                msg: body,
                aad: b"identity",
            },
        )
        .expect("the identity opens");
    dotori_link::Identity::read(&String::from_utf8(opened).expect("text")).expect("a key pair")
}

pub async fn until_kept(home: &Path, key: &str) -> String {
    time::timeout(WAIT, async {
        loop {
            if let Some(value) = kept(home, key) {
                return value;
            }
            time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{key} kept in time"))
}

pub fn part(home: &Path, name: &str) -> Option<String> {
    let settings = rusqlite::Connection::open(home.join("data").join("settings.sqlite3")).ok()?;
    settings
        .query_row("SELECT value FROM parts WHERE name = ?1", [name], |row| {
            row.get(0)
        })
        .ok()
}

/// Takes the model out of the settings at `home`, so its PC waits to take one from another.
#[cfg(unix)]
pub fn drop_model(home: &Path) {
    rusqlite::Connection::open(home.join("data").join("settings.sqlite3"))
        .expect("settings")
        .execute("DELETE FROM parts WHERE name = 'model'", [])
        .expect("dropped");
}

pub fn add_part(home: &Path, name: &str, value: &Value) {
    let store =
        rusqlite::Connection::open(home.join("data").join("settings.sqlite3")).expect("settings");
    store.busy_timeout(WAIT).expect("waits");
    store
        .execute(
            "INSERT OR REPLACE INTO parts (name, value) VALUES (?1, ?2)",
            [name, &value.to_string()],
        )
        .expect("kept");
    store
        .execute(
            "UPDATE meta SET value = value + 1 WHERE key = 'changes'",
            [],
        )
        .expect("counted");
}

/// Marks every part of the settings at `home` as chosen now, as the settings window does, so
/// another PC takes them.
pub fn chosen_now(home: &Path) {
    let store =
        rusqlite::Connection::open(home.join("data").join("settings.sqlite3")).expect("settings");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after 1970")
        .as_millis();
    store
        .execute(
            "INSERT OR REPLACE INTO part_times (name, changed_ms) SELECT name, ?1 FROM parts",
            [i64::try_from(now).expect("a time")],
        )
        .expect("timed");
}
