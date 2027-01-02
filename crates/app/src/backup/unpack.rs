//! Reading a backup back. Everything in it is unpacked and checked beside the data first, and only
//! files a backup is known to hold are taken, so a file that is damaged, made to do harm or from a
//! newer dotori changes nothing here.

use std::collections::BTreeSet;
use std::fs;
use std::fs::File;
use std::fs::OpenOptions;
use std::io;
use std::io::BufReader;
use std::io::Read;
use std::io::Seek;
use std::path::Component;
use std::path::Path;
use std::path::PathBuf;

use dotori_connectors::record;
use dotori_core::clock::now_ms;
use dotori_memory::Memory;
use dotori_secret::Secret;
use rusqlite::Connection;
use rusqlite::OpenFlags;
use serde::Deserialize;
use zip::CompressionMethod;
use zip::ZipArchive;

use super::ABOUT;
use super::DATA;
use super::FORMAT;
use super::SEALED;
use super::SQLITE;
use super::VAULT;
use super::listed;
use super::name_of;
use super::sealed::Lock;
use super::sealed::Opening;
use crate::about::VERSION;
use crate::home::Home;
use crate::pc_store::PcStore;
use crate::refill;
use crate::releases::numbers;
use crate::routines;
use crate::script_connectors;
use crate::settings;
use crate::settings::Settings;
use crate::settings::let_go;
use crate::settings::time_shared;
use crate::skills;
use crate::topics;
use crate::usage;
use crate::vault::SecretCopy;
use crate::vault::Vault;

const MOST_ENTRIES: usize = 200_000;
const MOST_BYTES: u64 = 64 << 30;
const MOST_SAID: u64 = 64 << 10;
const MOST_SECRETS: u64 = 64 << 20;

/// Why a backup was not restored.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The password does not open it.
    Password,
    /// A newer dotori made it.
    Newer,
    Failed(String),
}

impl From<String> for Refused {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

/// What a backup says of itself before it is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) made_ms: i64,
    pub(crate) sealed: bool,
}

#[derive(Deserialize)]
struct Told {
    format: u32,
}

#[derive(Deserialize)]
struct About {
    dotori: String,
    made_ms: i64,
    sealed: Option<Lock>,
}

type Zip = ZipArchive<BufReader<File>>;

/// Reads what the backup at `from` says of itself.
pub(crate) fn look(from: &Path) -> Result<Found, Refused> {
    let (_, _, about) = opened(from)?;
    Ok(Found {
        made_ms: about.made_ms,
        sealed: about.sealed.is_some(),
    })
}

fn opened(from: &Path) -> Result<(Zip, Vec<u8>, About), Refused> {
    let fail = |error: io::Error| format!("{}: {error}", from.display());
    let file = File::open(from).map_err(fail)?;
    let mut zip =
        ZipArchive::new(BufReader::new(file)).map_err(|error| fail(io::Error::from(error)))?;
    let told = small(&mut zip, ABOUT, MOST_SAID)?;
    let unread = |error: serde_json::Error| fail(io::Error::from(error));
    if serde_json::from_slice::<Told>(&told)
        .map_err(unread)?
        .format
        > FORMAT
    {
        return Err(Refused::Newer);
    }
    let about: About = serde_json::from_slice(&told).map_err(unread)?;
    if numbers(&about.dotori) > numbers(VERSION) {
        return Err(Refused::Newer);
    }
    Ok((zip, told, about))
}

fn small<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    name: &str,
    most: u64,
) -> Result<Vec<u8>, String> {
    let fail = |error: io::Error| format!("{name}: {error}");
    let entry = zip.by_name(name).map_err(|error| fail(error.into()))?;
    let mut bytes = Vec::new();
    entry.take(most + 1).read_to_end(&mut bytes).map_err(fail)?;
    if bytes.len() as u64 > most {
        return Err(format!("{name} is too large"));
    }
    Ok(bytes)
}

/// Unpacks and checks the backup at `from`, fills the names the vault has no value for, and with
/// `ask` has dotori start again with it. What this PC held until then is set aside.
pub(crate) fn restore(
    home: &Home,
    from: &Path,
    password: Option<&Secret<String>>,
    ask: impl FnOnce() -> Result<(), String>,
) -> Result<(), Refused> {
    let (mut zip, told, about) = opened(from)?;
    refill::asked_to_restore(home, ask, |to| {
        let secrets = match &about.sealed {
            None => {
                unpack(home, &mut zip, to, &[ABOUT])?;
                Vec::new()
            }
            Some(lock) => {
                let key = lock.key(password.ok_or(Refused::Password)?)?;
                let (start, length) = place_of_sealed(&mut zip)?;
                let fail = |error: io::Error| format!("{}: {error}", from.display());
                let file = BufReader::new(File::open(from).map_err(fail)?);
                let inner = Opening::new(&key, told, file, start, length)
                    .map_err(fail)?
                    .ok_or(Refused::Password)?;
                let mut inner = ZipArchive::new(inner).map_err(|error| fail(error.into()))?;
                unpack(home, &mut inner, to, &[VAULT])?;
                let secrets = small(&mut inner, VAULT, MOST_SECRETS)?;
                serde_json::from_slice::<Vec<SecretCopy>>(&secrets)
                    .map_err(|error| format!("{VAULT}: {error}"))?
            }
        };
        ready(home, to)?;
        fill_vault(&Vault::new(home), secrets)?;
        Ok(())
    })
}

/// Goes back to what this PC held before a backup was last restored here, as a restore of its own.
pub(crate) fn undo(home: &Home, ask: impl FnOnce() -> Result<(), String>) -> Result<(), Refused> {
    let aside = refill::aside(home, &PcStore::new(home).held_generation()?);
    refill::asked_to_restore(home, ask, |to| {
        copy(&aside, to)?;
        ready(home, to)?;
        Ok(())
    })
}

fn place_of_sealed(zip: &mut Zip) -> Result<(u64, u64), String> {
    let fail = |error: io::Error| format!("{SEALED}: {error}");
    let entry = zip.by_name(SEALED).map_err(|error| fail(error.into()))?;
    match entry.data_start() {
        Some(start) if entry.compression() == CompressionMethod::Stored => {
            Ok((start, entry.compressed_size()))
        }
        _ => Err(format!("{SEALED} is not as a backup keeps it")),
    }
}

fn unpack<R: Read + Seek>(
    home: &Home,
    zip: &mut ZipArchive<R>,
    to: &Path,
    beside: &[&str],
) -> Result<(), String> {
    if zip.len() > MOST_ENTRIES {
        return Err(String::from("the backup holds too many files"));
    }
    let places = Places::of(home)?;
    let mut left = MOST_BYTES;
    for at in 0..zip.len() {
        let entry = zip.by_index(at).map_err(|error| error.to_string())?;
        let name = entry
            .name()
            .map_err(|error| error.to_string())?
            .into_owned();
        if beside.contains(&name.as_str()) {
            continue;
        }
        let inside = places
            .of_entry(&name)
            .filter(|_| !entry.is_dir() && !entry.is_symlink())
            .ok_or_else(|| format!("a backup holds no {name}"))?;
        let path = to.join(inside);
        let fail = |error: io::Error| format!("{name}: {error}");
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(fail)?;
        }
        let mut file = created(&path).map_err(fail)?;
        let written = io::copy(&mut entry.take(left + 1), &mut file).map_err(fail)?;
        left = left
            .checked_sub(written)
            .ok_or("the backup is too large to unpack")?;
    }
    Ok(())
}

fn created(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

struct Places {
    record: String,
    files: BTreeSet<String>,
    folders: BTreeSet<String>,
}

impl Places {
    fn of(home: &Home) -> Result<Self, String> {
        let folders = [
            home.record(),
            home.routine_files(),
            home.skill_files(),
            home.connector_files(),
        ];
        let named = |paths: &mut dyn Iterator<Item = &PathBuf>| {
            paths
                .map(|path| name_of(path))
                .collect::<Result<BTreeSet<String>, String>>()
        };
        let shared = home.shared_data();
        Ok(Self {
            record: name_of(&home.record())?,
            files: named(&mut shared.iter().filter(|path| !folders.contains(path)))?,
            folders: named(&mut folders.iter())?,
        })
    }

    fn of_entry(&self, name: &str) -> Option<PathBuf> {
        let inside = name.strip_prefix(DATA)?.strip_prefix('/')?;
        let parts: Vec<&str> = inside.split('/').collect();
        if cfg!(windows) && !parts.iter().all(|part| names_a_file_on_windows(part)) {
            return None;
        }
        let path: PathBuf = parts.iter().collect();
        let plain = path
            .components()
            .map(|part| matches!(part, Component::Normal(_)))
            .eq(parts.iter().map(|part| !part.is_empty()));
        let known = match parts.as_slice() {
            [file] => self.files.contains(*file),
            [folder, file] if *folder == self.record => file
                .strip_suffix(SQLITE)
                .and_then(|year| year.strip_suffix('.'))
                .is_some_and(|year| {
                    !year.is_empty() && year.bytes().all(|byte| byte.is_ascii_digit())
                }),
            [folder, ..] => *folder != self.record && self.folders.contains(*folder),
            [] => false,
        };
        (plain && known).then_some(path)
    }
}

fn names_a_file_on_windows(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let device = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
        || stem.split_at_checked(3).is_some_and(|(port, number)| {
            ["COM", "LPT"]
                .iter()
                .any(|known| port.eq_ignore_ascii_case(known))
                && number.chars().count() == 1
                && number.contains(|digit: char| digit.is_ascii_digit() || "¹²³".contains(digit))
        });
    !device && !name.contains(['\\', ':']) && !name.ends_with(['.', ' '])
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    let fail = |path: &Path, error: io::Error| format!("{}: {error}", path.display());
    for entry in fs::read_dir(from).map_err(|error| fail(from, error))? {
        let entry = entry.map_err(|error| fail(from, error))?.path();
        let kind = fs::symlink_metadata(&entry)
            .map_err(|error| fail(&entry, error))?
            .file_type();
        let into = to.join(name_of(&entry)?);
        if kind.is_dir() {
            fs::create_dir(&into).map_err(|error| fail(&into, error))?;
            copy(&entry, &into)?;
        } else if kind.is_file() {
            fs::copy(&entry, &into).map_err(|error| fail(&entry, error))?;
        }
    }
    Ok(())
}

fn ready(home: &Home, folder: &Path) -> Result<(), String> {
    let inside = |path: PathBuf| Ok::<PathBuf, String>(folder.join(name_of(&path)?));
    let (settings, graph) = (inside(home.settings())?, inside(home.graph())?);
    let mut years = listed(&inside(home.record())?)?;
    years.retain(|year| {
        year.extension()
            .is_some_and(|extension| extension == SQLITE)
    });
    if years.is_empty() || !settings.exists() {
        return Err(String::from("there is no data to go back to"));
    }
    for (path, reads) in [
        (settings.clone(), settings::format()),
        (inside(home.topics())?, topics::format()),
        (inside(home.usage())?, usage::format()),
        (inside(home.routines())?, routines::format()),
        (inside(home.skills())?, skills::format()),
        (inside(home.connectors())?, script_connectors::format()),
    ] {
        if path.exists() {
            check(&path, reads)?;
        }
    }
    for year in years {
        record::sqlite::guard(&check(&year, record::sqlite::format())?)
            .map_err(|error| format!("{}: {error}", year.display()))?;
    }
    if graph.exists() {
        Memory::check(&graph)?;
    }
    time_shared(&settings, now_ms())?;
    let read = Settings::load(&settings).map(drop);
    let_go(&settings);
    read
}

fn check(path: &Path, reads: i64) -> Result<Connection, String> {
    let fail = |error: rusqlite::Error| format!("{}: {error}", path.display());
    let connection =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(fail)?;
    connection
        .pragma_update(None, "trusted_schema", false)
        .map_err(fail)?;
    let format: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(fail)?;
    let sound: String = connection
        .pragma_query_value(None, "quick_check", |row| row.get(0))
        .map_err(fail)?;
    if sound != "ok" {
        return Err(format!("{}: {sound}", path.display()));
    }
    if !(1..=reads).contains(&format) {
        return Err(format!(
            "{} is in format {format}, and this dotori reads up to {reads}",
            path.display()
        ));
    }
    without_code(&connection).map_err(fail)?;
    Ok(connection)
}

/// Takes the triggers and views out of a file that came from outside, as they would run with what
/// dotori writes or reads.
fn without_code(connection: &Connection) -> rusqlite::Result<()> {
    let found: Vec<(String, String)> = connection
        .prepare("SELECT type, name FROM sqlite_schema WHERE type IN ('trigger', 'view')")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (kind, name) in found {
        let name = name.replace('"', "\"\"");
        connection.execute_batch(&format!("DROP {kind} IF EXISTS \"{name}\""))?;
    }
    Ok(())
}

fn fill_vault(vault: &Vault, secrets: Vec<SecretCopy>) -> Result<(), String> {
    let held: BTreeSet<String> = vault.names()?.into_iter().collect();
    for secret in secrets {
        if let Some(value) = secret.value
            && !held.contains(&secret.name)
            && let Err(error) = vault.set(&secret.name, value.expose(), now_ms())
        {
            eprintln!("dotori: {} stays out of the vault: {error}", secret.name);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "unpack.test.rs"]
mod tests;
