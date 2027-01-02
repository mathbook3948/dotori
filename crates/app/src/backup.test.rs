use std::io::Cursor;
use std::io::Read;

use dotori_memory::MemoryConfig;
use serde_json::Value;
use serde_json::json;
use zip::ZipArchive;

use super::sealed::tests::key_of;
use super::sealed::tests::opened;
use super::*;
use crate::settings::Settings;
use crate::settings::kept_at;
use crate::settings_copies::SHARED_PARTS;
use crate::settings_copies::Shared;
use crate::topics::Topics;

const TOKEN: &str = "made-up-token-of-the-test";
const WORDS: &str = "sailing at noon";

pub(super) struct Pc {
    pub(super) home: Home,
    pub(super) folder: PathBuf,
}

impl Pc {
    pub(super) fn new() -> Self {
        let folder = dotori_testing::folder("backup");
        let home = Home::closed(folder.join("home")).expect("a home");
        let pc = Self { home, folder };
        kept_at(
            &pc.home.settings(),
            json!({
                "assistant": { "name": "Acorn" },
                "browser": { "path": "/opt/here/browser" },
                "mcp": [
                    { "name": "notes", "url": "https://notes.example.com/mcp" },
                    { "name": "local-tool", "command": "/opt/here/tool" }
                ],
            }),
        );
        Topics::of(&pc.home).add("travel", 10).expect("added");
        pc.record("2024", WORDS);
        pc.record("2025", "a later word");
        pc.file("routines/water.js", "export const time = '09:00';");
        pc.file("skills/packing/SKILL.md", "# Packing");
        pc.file("skills/packing/lists/summer.txt", "a hat");
        pc.file("connectors/weather.js", "export default {};");
        pc.file("vault.key", "a key of this PC");
        pc.file("pc.key", "another key of this PC");
        Vault::new(&pc.home)
            .set("weather-token", TOKEN, 20)
            .expect("kept");
        pc
    }

    pub(super) fn file(&self, name: &str, text: &str) {
        let path = self.home.settings().with_file_name("").join(name);
        fs::create_dir_all(path.parent().expect("a folder")).expect("made");
        fs::write(path, text).expect("written");
    }

    pub(super) fn record(&self, year: &str, words: &str) {
        fs::create_dir_all(self.home.record()).expect("made");
        let record =
            Connection::open(self.home.record().join(format!("{year}.sqlite3"))).expect("a record");
        record
            .execute_batch(
                "PRAGMA journal_mode = WAL; PRAGMA user_version = 3; \
                 CREATE TABLE records (text TEXT NOT NULL);",
            )
            .expect("a table");
        record
            .execute("INSERT INTO records (text) VALUES (?1)", [words])
            .expect("said");
    }

    pub(super) fn memory(&self) -> std::sync::Arc<Memory> {
        Memory::read_only(MemoryConfig {
            record: self.home.record(),
            graph: self.home.graph(),
            dictionaries: self.home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: true,
        })
    }

    pub(super) fn export(&self, password: Option<&str>) -> Vec<u8> {
        let to = self.folder.join("backup.zip");
        export(
            &self.home,
            &self.memory(),
            password.map(Secret::from).as_ref(),
            &to,
        )
        .expect("exported");
        fs::read(to).expect("a backup")
    }
}

fn entries(backup: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut archive = ZipArchive::new(Cursor::new(backup)).expect("a zip");
    (0..archive.len())
        .map(|at| {
            let mut entry = archive.by_index(at).expect("an entry");
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).expect("read");
            (entry.name().expect("a name").into_owned(), bytes)
        })
        .collect()
}

fn about(entries: &BTreeMap<String, Vec<u8>>) -> Value {
    serde_json::from_slice(&entries[ABOUT]).expect("what the backup says of itself")
}

fn laid_out(entries: &BTreeMap<String, Vec<u8>>, name: &str) -> PathBuf {
    let path = dotori_testing::folder("backup-read").join(name);
    fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    fs::write(&path, &entries[&format!("{DATA}/{name}")]).expect("laid out");
    path
}

const SHARED_FILES: [&str; 11] = [
    "about.json",
    "data/connectors/weather.js",
    "data/record/2024.sqlite3",
    "data/record/2025.sqlite3",
    "data/routines/water.js",
    "data/settings.sqlite3",
    "data/skills/packing/SKILL.md",
    "data/skills/packing/lists/summer.txt",
    "data/topics.sqlite3",
    "sealed",
    "vault.json",
];

fn without(left_out: &[&str]) -> Vec<&'static str> {
    SHARED_FILES
        .into_iter()
        .filter(|name| !left_out.contains(name))
        .collect()
}

#[test]
fn a_backup_holds_what_the_pcs_share_and_nothing_of_this_pc() {
    let pc = Pc::new();
    let found = entries(&pc.export(None));
    assert_eq!(
        found.keys().collect::<Vec<_>>(),
        without(&["sealed", "vault.json"])
    );
    assert_eq!(about(&found)["format"], 1);
    assert_eq!(about(&found).get("sealed"), None);

    let settings = Settings::load(&laid_out(&found, "settings.sqlite3")).expect("settings");
    assert_eq!(
        settings.assistant.and_then(|assistant| assistant.name),
        Some(String::from("Acorn"))
    );
    assert_eq!(settings.browser, None);
    let connectors: Vec<&str> = settings
        .mcp
        .iter()
        .map(|connector| connector.name.as_str())
        .collect();
    assert_eq!(connectors, ["notes"]);
    let raw = String::from_utf8_lossy(&found["data/settings.sqlite3"]).into_owned();
    assert!(!raw.contains("/opt/here") && !raw.contains("local-tool"));
}

#[test]
fn a_record_still_open_in_dotori_goes_in_with_its_last_words_and_its_format() {
    let pc = Pc::new();
    let open = Connection::open(pc.home.record().join("2024.sqlite3")).expect("open");
    open.execute("INSERT INTO records (text) VALUES ('just now')", [])
        .expect("said");
    let found = entries(&pc.export(None));
    let copy = Connection::open(laid_out(&found, "record/2024.sqlite3")).expect("a copy");
    let words: Vec<String> = copy
        .prepare("SELECT text FROM records ORDER BY rowid")
        .expect("a query")
        .query_map([], |row| row.get(0))
        .expect("rows")
        .collect::<rusqlite::Result<_>>()
        .expect("words");
    assert_eq!(words, [WORDS, "just now"]);
    let format: i64 = copy
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("a format");
    assert_eq!(format, 3);
}

#[test]
fn a_password_seals_everything_and_lets_the_vault_in() {
    let pc = Pc::new();
    let backup = pc.export(Some("paper lantern"));
    let outside = entries(&backup);
    assert_eq!(outside.keys().collect::<Vec<_>>(), ["about.json", "sealed"]);

    let key = key_of("paper lantern", &about(&outside));
    let inside = entries(&opened(&key, &outside[ABOUT], &outside[SEALED]).expect("opened"));
    assert_eq!(
        inside.keys().collect::<Vec<_>>(),
        without(&["about.json", "sealed"])
    );
    let secrets: Vec<SecretCopy> = serde_json::from_slice(&inside[VAULT]).expect("secrets");
    assert_eq!(
        secrets,
        [SecretCopy {
            name: String::from("weather-token"),
            value: Some(Secret::from(TOKEN)),
            changed_ms: 20,
        }]
    );

    let wrong = key_of("paper lamp", &about(&outside));
    assert!(opened(&wrong, &outside[ABOUT], &outside[SEALED]).is_none());
}

#[test]
fn a_removed_secret_leaves_no_trace_in_the_backup() {
    let pc = Pc::new();
    Vault::new(&pc.home)
        .remove("weather-token", 30)
        .expect("removed");
    let outside = entries(&pc.export(Some("paper lantern")));
    let key = key_of("paper lantern", &about(&outside));
    let inside = entries(&opened(&key, &outside[ABOUT], &outside[SEALED]).expect("opened"));
    assert_eq!(inside[VAULT], b"[]");
}

#[test]
fn exporting_leaves_only_the_backup_and_takes_the_place_of_an_older_one() {
    let pc = Pc::new();
    fs::write(pc.folder.join("backup.zip"), "an older one").expect("written");
    assert!(pc.export(None).starts_with(b"PK"));
    let left: Vec<String> = listed(&pc.folder)
        .expect("listed")
        .iter()
        .map(|path| name_of(path).expect("a name"))
        .filter(|name| name != "home")
        .collect();
    assert_eq!(left, ["backup.zip"]);
    assert!(!pc.home.backup_draft().exists());
}

#[test]
fn a_backup_that_cannot_be_made_keeps_the_older_one() {
    let pc = Pc::new();
    let to = pc.folder.join("backup.zip");
    fs::write(&to, "an older one").expect("written");
    fs::write(pc.home.record().join("2026.sqlite3"), "no database").expect("written");
    assert!(export(&pc.home, &pc.memory(), None, &to).is_err());
    assert_eq!(fs::read(&to).expect("kept"), b"an older one");
    assert!(!pc.home.backup_draft().exists());
}

#[cfg(unix)]
#[test]
fn only_the_owner_can_read_a_backup() {
    use std::os::unix::fs::PermissionsExt;

    let pc = Pc::new();
    pc.export(None);
    let found = fs::metadata(pc.folder.join("backup.zip")).expect("a backup");
    assert_eq!(found.permissions().mode() & 0o777, 0o600);
}

#[cfg(unix)]
#[test]
fn a_link_in_a_skill_brings_in_nothing_from_outside() {
    let pc = Pc::new();
    let outside = pc.folder.join("outside.txt");
    fs::write(&outside, "elsewhere").expect("written");
    std::os::unix::fs::symlink(&outside, pc.home.skill_files().join("packing/linked.txt"))
        .expect("linked");
    let found = entries(&pc.export(None));
    assert!(!found.contains_key("data/skills/packing/linked.txt"));
}

#[test]
fn every_part_the_pcs_share_is_named_for_the_backup() {
    let shared: Shared = serde_json::from_value(json!({
        "chat_agent": "claude-code",
        "commands_ask": true,
        "slack": {},
        "memory": {},
        "telegram": {},
        "discord": {},
        "assistant": {},
        "instructions": "Be brief.",
        "language": "en",
    }))
    .expect("every shared part");
    let Value::Object(parts) = serde_json::to_value(shared).expect("parts") else {
        panic!("the shared settings are made of parts");
    };
    assert_eq!(parts.keys().collect::<Vec<_>>(), SHARED_PARTS);
}

#[test]
fn a_backup_holds_everything_a_restore_replaces() {
    let pc = Pc::new();
    let shared = pc.home.shared_data();
    for path in shared.iter().filter(|path| !path.exists()) {
        if path.extension() == Some(OsStr::new(SQLITE)) {
            Connection::open(path)
                .and_then(|store| store.execute_batch("CREATE TABLE made_up (one TEXT);"))
                .expect("made");
        }
    }

    let entries = entries(&pc.export(None));

    for path in shared.iter().filter(|path| **path != pc.home.graph()) {
        let name = format!("{DATA}/{}", name_of(path).expect("a name"));
        assert!(
            entries
                .keys()
                .any(|entry| *entry == name || entry.starts_with(&format!("{name}/"))),
            "{name} is in no backup"
        );
    }
}
