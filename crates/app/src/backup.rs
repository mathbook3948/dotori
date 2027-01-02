//! A backup of what the PCs of one owner share, as one zip file: the conversations, memory,
//! routines, skills, script connectors, channels, usage and the shared settings. What belongs to
//! this PC alone stays out of it. The vault goes in only under a password, and then the whole
//! backup is sealed with that password, so no secret ever lies open in it.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::fs::File;
use std::fs::OpenOptions;
use std::io;
use std::io::BufWriter;
use std::io::Seek;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use dotori_core::clock::now_ms;
use dotori_memory::Memory;
use dotori_secret::Secret;
use rusqlite::Connection;
use rusqlite::OpenFlags;
use serde::Serialize;
use zip::CompressionMethod;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::home::Home;
use crate::lock::Turn;
use crate::settings::leave_only_shared;
use crate::vault::SecretCopy;
use crate::vault::Vault;

mod sealed;
mod unpack;

use sealed::Lock;
use sealed::Sealing;
pub(crate) use unpack::Refused;
pub(crate) use unpack::look;
pub(crate) use unpack::restore;
pub(crate) use unpack::undo;

const FORMAT: u32 = 1;
const ABOUT: &str = "about.json";
const SEALED: &str = "sealed";
const VAULT: &str = "vault.json";
const DATA: &str = "data";
const SQLITE: &str = "sqlite3";
const WRITE_BUFFER: usize = 1 << 20;
const BUSY: Duration = Duration::from_secs(5);

#[derive(Debug, Serialize)]
struct About {
    format: u32,
    dotori: &'static str,
    made_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    sealed: Option<Lock>,
}

/// Writes a backup of `home` to `to`, whole or not at all. With a password the backup holds the
/// vault too and only the password opens it. Dotori goes on running meanwhile.
pub(crate) fn export(
    home: &Home,
    memory: &Memory,
    password: Option<&Secret<String>>,
    to: &Path,
) -> Result<(), String> {
    let gathered = Gathered::of(home, memory)?;
    let secrets = match password {
        Some(_) => Some(held(Vault::new(home).copy()?)),
        None => None,
    };
    let draft = Draft::beside(to)?;
    let file = draft.create()?;
    let mut out = ZipWriter::new(BufWriter::with_capacity(WRITE_BUFFER, file));
    let sealing = password.map(Lock::new).transpose()?;
    let (lock, key) = sealing.unzip();
    let about = About {
        format: FORMAT,
        dotori: env!("CARGO_PKG_VERSION"),
        made_ms: now_ms(),
        sealed: lock,
    };
    let fail = |error: io::Error| format!("{}: {error}", to.display());
    let about = serde_json::to_vec(&about).map_err(|error| fail(error.into()))?;
    out.start_file(ABOUT, options(CompressionMethod::Deflated))
        .map_err(io::Error::from)
        .and_then(|()| out.write_all(&about))
        .map_err(fail)?;
    match key {
        None => gathered.write(&mut out).map_err(fail)?,
        Some(key) => {
            out.start_file(SEALED, options(CompressionMethod::Stored))
                .map_err(|error| fail(error.into()))?;
            let mut inner = ZipWriter::new_stream(Sealing::new(&key, about, &mut out)?);
            gathered.write(&mut inner).map_err(fail)?;
            write_json(&mut inner, VAULT, &secrets.unwrap_or_default()).map_err(fail)?;
            inner
                .finish()
                .map_err(io::Error::from)
                .and_then(|sealing| sealing.into_inner().finish())
                .map_err(fail)?;
        }
    }
    out.finish()
        .map_err(io::Error::from)
        .and_then(|out| out.into_inner().map_err(io::IntoInnerError::into_error))
        .and_then(|file| file.sync_all())
        .map_err(fail)?;
    draft.publish(to)
}

fn held(copies: Vec<SecretCopy>) -> Vec<SecretCopy> {
    copies
        .into_iter()
        .filter(|copy| copy.value.is_some())
        .collect()
}

fn options(method: CompressionMethod) -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(method)
        .large_file(true)
        .unix_permissions(0o600)
}

fn write_json<W: Write + Seek>(
    out: &mut ZipWriter<W>,
    name: &str,
    value: &impl Serialize,
) -> io::Result<()> {
    out.start_file(name, options(CompressionMethod::Deflated))?;
    serde_json::to_writer(&mut *out, value)?;
    Ok(())
}

struct Gathered {
    folder: PathBuf,
    files: BTreeMap<String, PathBuf>,
}

impl Gathered {
    fn of(home: &Home, memory: &Memory) -> Result<Self, String> {
        let folder = home.backup_draft();
        clear(&folder)?;
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        let mut gathered = Self {
            folder,
            files: BTreeMap::new(),
        };
        builder
            .create(&gathered.folder)
            .map_err(|error| format!("{}: {error}", gathered.folder.display()))?;
        gathered.take_graph(home, memory)?;
        gathered.take_record(home)?;
        for file in [home.topics(), home.usage(), home.routines()] {
            gathered.take_sqlite(&file, "")?;
        }
        gathered.take_folder(&home.routine_files())?;
        if gathered.take_sqlite(&home.settings(), "")? {
            leave_only_shared(&gathered.folder.join(name_of(&home.settings())?))?;
        }
        let turn = Turn::wait(&home.skills_lock())?;
        gathered.take_sqlite(&home.skills(), "")?;
        gathered.take_folder(&home.skill_files())?;
        drop(turn);
        let turn = Turn::wait(&home.connectors_lock())?;
        gathered.take_sqlite(&home.connectors(), "")?;
        gathered.take_folder(&home.connector_files())?;
        drop(turn);
        Ok(gathered)
    }

    fn place(&mut self, under: &str, name: &str) -> Result<PathBuf, String> {
        let name = if under.is_empty() {
            name.to_owned()
        } else {
            format!("{under}/{name}")
        };
        let to = self.folder.join(&name);
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", to.display()))?;
        }
        self.files.insert(format!("{DATA}/{name}"), to.clone());
        Ok(to)
    }

    fn take_graph(&mut self, home: &Home, memory: &Memory) -> Result<(), String> {
        let name = name_of(&home.graph())?;
        let to = self.place("", &name)?;
        if !memory.backup_to(&to)? {
            self.files.remove(&format!("{DATA}/{name}"));
        }
        Ok(())
    }

    fn take_record(&mut self, home: &Home) -> Result<(), String> {
        let folder = home.record();
        let under = name_of(&folder)?;
        for entry in listed(&folder)? {
            if entry.extension() == Some(OsStr::new(SQLITE)) {
                self.take_sqlite(&entry, &under)?;
            }
        }
        Ok(())
    }

    fn take_sqlite(&mut self, from: &Path, under: &str) -> Result<bool, String> {
        if !from.exists() {
            return Ok(false);
        }
        let to = self.place(under, &name_of(from)?)?;
        let copy = to
            .to_str()
            .ok_or_else(|| format!("{} is no path SQLite can write to", to.display()))?;
        let connection = Connection::open_with_flags(from, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|error| format!("{}: {error}", from.display()))?;
        connection
            .busy_timeout(BUSY)
            .and_then(|()| connection.execute("VACUUM INTO ?1", [copy]))
            .map_err(|error| format!("{}: {error}", from.display()))?;
        Ok(true)
    }

    fn take_folder(&mut self, folder: &Path) -> Result<(), String> {
        self.take_files(folder, &name_of(folder)?)
    }

    fn take_files(&mut self, folder: &Path, under: &str) -> Result<(), String> {
        for entry in listed(folder)? {
            let fail = |error: io::Error| format!("{}: {error}", entry.display());
            let kind = fs::symlink_metadata(&entry).map_err(fail)?.file_type();
            let name = name_of(&entry)?;
            if kind.is_dir() {
                self.take_files(&entry, &format!("{under}/{name}"))?;
            } else if kind.is_file() {
                let to = self.place(under, &name)?;
                fs::copy(&entry, &to).map_err(fail)?;
            }
        }
        Ok(())
    }

    fn write<W: Write + Seek>(&self, out: &mut ZipWriter<W>) -> io::Result<()> {
        for (name, file) in &self.files {
            out.start_file(name.as_str(), options(CompressionMethod::Deflated))?;
            io::copy(&mut File::open(file)?, out)?;
        }
        Ok(())
    }
}

impl Drop for Gathered {
    fn drop(&mut self) {
        if let Err(error) = clear(&self.folder) {
            eprintln!("dotori: what a backup was made from stays behind: {error}");
        }
    }
}

fn clear(folder: &Path) -> Result<(), String> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(format!("{}: {error}", folder.display()))
        }
        _ => Ok(()),
    }
}

fn listed(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let fail = |error: io::Error| format!("{}: {error}", folder.display());
    match fs::read_dir(folder) {
        Ok(entries) => entries
            .map(|entry| entry.map(|entry| entry.path()).map_err(fail))
            .collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(fail(error)),
    }
}

fn name_of(path: &Path) -> Result<String, String> {
    path.file_name()
        .and_then(OsStr::to_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{} has no name a backup can keep", path.display()))
}

struct Draft(PathBuf);

impl Draft {
    fn beside(to: &Path) -> Result<Self, String> {
        Ok(Self(to.with_file_name(format!(".{}.making", name_of(to)?))))
    }

    fn create(&self) -> Result<File, String> {
        let _ = fs::remove_file(&self.0);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
            .open(&self.0)
            .map_err(|error| format!("{}: {error}", self.0.display()))
    }

    fn publish(self, to: &Path) -> Result<(), String> {
        fs::rename(&self.0, to).map_err(|error| format!("{}: {error}", to.display()))
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
#[path = "backup.test.rs"]
mod tests;
