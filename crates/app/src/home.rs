use std::env;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use dotori_reach::Private;

/// Overrides the folder that holds every dotori file, such as for a second instance or tests.
pub(crate) const HOME_VARIABLE: &str = "DOTORI_HOME";

const FOLDER: &str = if cfg!(debug_assertions) {
    "dotori-dev"
} else {
    "dotori"
};

/// The folder that holds every dotori file, split by what each is: the owner's data, which the
/// owner's PCs copy to each other record by record, this PC's own store, the browser, the coding
/// agents' folders, what is fetched again when lost, the locks of running processes, and reports
/// of what went wrong.
#[derive(Clone, Debug)]
pub(crate) struct Home {
    pub(crate) root: PathBuf,
}

impl Home {
    /// The home this user's dotori runs in, made private to this user before anything in it is
    /// opened.
    pub(crate) fn find() -> Result<Self, String> {
        let root = match env::var_os(HOME_VARIABLE) {
            Some(root) => PathBuf::from(root),
            None => platform_root()
                .map(|base| base.join(FOLDER))
                .ok_or_else(|| format!("cannot find a home folder; set {HOME_VARIABLE}"))?,
        };
        Self::closed(root)
    }

    /// The home at `root`, with it and its top folders made or closed so that only this user can
    /// go in, whatever made them before. Every file inside is then the user's alone, whatever
    /// mode it was made with. On Windows the user's profile already keeps it so.
    pub(crate) fn closed(root: PathBuf) -> Result<Self, String> {
        let home = Self { root };
        for folder in [home.root.clone(), home.data(), home.run(), home.cache()] {
            only_the_user(&folder)?;
        }
        Ok(home)
    }

    /// The owner's data and the keys that open it.
    pub(crate) fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    fn cache(&self) -> PathBuf {
        self.root.join("cache")
    }

    fn agents(&self) -> PathBuf {
        self.root.join("agents")
    }

    fn run(&self) -> PathBuf {
        self.root.join("run")
    }

    /// The owner's settings, which only the settings window changes.
    pub(crate) fn settings(&self) -> PathBuf {
        self.data().join("settings.sqlite3")
    }

    /// The owner's secrets, sealed with this PC's key.
    pub(crate) fn vault(&self) -> PathBuf {
        self.data().join("vault.sqlite3")
    }

    /// The vault's key on a PC whose keychain cannot keep it.
    pub(crate) fn vault_key(&self) -> PathBuf {
        self.data().join("vault.key")
    }

    /// The lock a process holds while it makes the vault's key.
    pub(crate) fn vault_lock(&self) -> PathBuf {
        self.run().join("vault.lock")
    }

    /// The raw record, one SQLite file per year.
    pub(crate) fn record(&self) -> PathBuf {
        self.data().join("record")
    }

    /// The memory graph: record nodes, which can always be made again from the record, and
    /// facts.
    pub(crate) fn graph(&self) -> PathBuf {
        self.data().join("graph.rhizodb")
    }

    /// What happened while the routines ran, and the time zone they run in.
    pub(crate) fn routines(&self) -> PathBuf {
        self.data().join("routines.sqlite3")
    }

    /// The tokens the models used, counted by the hour.
    pub(crate) fn usage(&self) -> PathBuf {
        self.data().join("usage.sqlite3")
    }

    /// The routines' files, one for each routine the owner asked dotori to do at set times.
    pub(crate) fn routine_files(&self) -> PathBuf {
        self.data().join("routines")
    }

    /// What is known about each skill: its hash, and when it last changed or was removed.
    pub(crate) fn skills(&self) -> PathBuf {
        self.data().join("skills.sqlite3")
    }

    /// The lock a process holds while it changes the skills.
    pub(crate) fn skills_lock(&self) -> PathBuf {
        self.run().join("skills.lock")
    }

    /// The skills' folders, one for each way of doing something that dotori kept.
    pub(crate) fn skill_files(&self) -> PathBuf {
        self.data().join("skills")
    }

    /// What is known about each script connector: hash, state, ask setting, and replication times.
    pub(crate) fn connectors(&self) -> PathBuf {
        self.data().join("connectors.sqlite3")
    }

    /// The lock a process holds while it changes the script connectors.
    pub(crate) fn connectors_lock(&self) -> PathBuf {
        self.run().join("connectors.lock")
    }

    /// The script connectors' files, one JavaScript file per connector.
    pub(crate) fn connector_files(&self) -> PathBuf {
        self.data().join("connectors")
    }

    /// The conversation topics the owner created, replicated across linked PCs.
    pub(crate) fn topics(&self) -> PathBuf {
        self.data().join("topics.sqlite3")
    }

    /// Everything in `data` that the PCs share, which a backup holds and a restore replaces. The
    /// settings are in it, though a part of them belongs to this PC alone.
    pub(crate) fn shared_data(&self) -> [PathBuf; 11] {
        [
            self.settings(),
            self.record(),
            self.graph(),
            self.routines(),
            self.usage(),
            self.routine_files(),
            self.skills(),
            self.skill_files(),
            self.connectors(),
            self.connector_files(),
            self.topics(),
        ]
    }

    /// What belongs to this PC alone and is never copied to the others: its name and key, the
    /// PCs it links with, and how its running processes reach and tell each other.
    pub(crate) fn pc(&self) -> PathBuf {
        self.root.join("pc.sqlite3")
    }

    /// The key that seals this PC's own secrets in `pc`, on a PC whose keychain cannot keep it.
    pub(crate) fn pc_key(&self) -> PathBuf {
        self.data().join("pc.key")
    }

    /// The lock a process holds while it makes the key that seals this PC's own secrets.
    pub(crate) fn pc_lock(&self) -> PathBuf {
        self.run().join("pc.lock")
    }

    /// What this PC held before a backup was restored here or on another PC, until it is certain that the
    /// owner does not miss it.
    pub(crate) fn put_aside(&self) -> PathBuf {
        self.root.join("put-aside")
    }

    /// A backup that was unpacked and checked, until it takes the place of this PC's data.
    pub(crate) fn restoring(&self) -> PathBuf {
        self.root.join("restoring")
    }

    /// The browser profile, which keeps the owner's logins.
    pub(crate) fn browser(&self) -> PathBuf {
        self.root.join("browser")
    }

    /// The folder coding agents work in.
    pub(crate) fn work(&self) -> PathBuf {
        self.agents().join("work")
    }

    /// dotori's folder as the model's tools leave it alone, apart from the work folder.
    pub(crate) fn private(&self) -> Private {
        Private {
            folder: self.root.clone(),
            open: self.work(),
        }
    }

    /// The folder a coding agent that carries the main conversation starts in and reads its
    /// instructions from.
    pub(crate) fn chat_agent(&self) -> PathBuf {
        self.agents().join("chat")
    }

    /// The folders coding agents sign in with, one for each account.
    pub(crate) fn accounts(&self) -> PathBuf {
        self.agents().join("accounts")
    }

    /// The folder a coding agent signs in with, so several accounts can live side by side.
    pub(crate) fn account(&self, name: &str) -> PathBuf {
        self.accounts().join(name)
    }

    /// The models memory search and dictation run on this PC, fetched on first use.
    pub(crate) fn models(&self) -> PathBuf {
        self.cache().join("models")
    }

    /// The Markdown of the documents read before, by a hash of each file, so reading one again
    /// parses no page twice.
    pub(crate) fn documents(&self) -> PathBuf {
        self.cache().join("documents.sqlite3")
    }

    /// Dictionaries for splitting words, fetched on first use.
    pub(crate) fn dictionaries(&self) -> PathBuf {
        self.cache().join("dictionaries")
    }

    /// The icons of the linked sites, read from each site when the vault first shows it.
    pub(crate) fn site_icons(&self) -> PathBuf {
        self.cache().join("sites")
    }

    /// Where the icons of the connectors are kept, apart from the sites', so each folder holds
    /// only what its own page shows.
    pub(crate) fn connector_icons(&self) -> PathBuf {
        self.cache().join("connectors")
    }

    /// The installer of a newer dotori, fetched when the owner asks to update.
    pub(crate) fn updates(&self) -> PathBuf {
        self.cache().join("updates")
    }

    /// dotori's own Chrome for Testing, downloaded on first use.
    pub(crate) fn chrome(&self) -> PathBuf {
        self.cache().join("chrome")
    }

    /// Where a backup is put together before it is written to the file the owner chose.
    #[cfg(feature = "window")]
    pub(crate) fn backup_draft(&self) -> PathBuf {
        self.cache().join("backup")
    }

    /// The lock the daemon holds while it runs.
    pub(crate) fn lock(&self) -> PathBuf {
        self.run().join("daemon.lock")
    }

    /// The lock a dotori that starts again holds until its process is gone, since it may have the
    /// data open until then.
    pub(crate) fn leaving_lock(&self) -> PathBuf {
        self.run().join("leaving.lock")
    }

    /// The lock the process that holds the windows keeps while any window is open.
    pub(crate) fn windows_lock(&self) -> PathBuf {
        self.run().join("windows.lock")
    }

    /// Where the windows were each time they stopped answering, for whoever looks into it.
    pub(crate) fn stalls(&self) -> PathBuf {
        self.root.join("reports").join("stalls.txt")
    }
}

#[cfg(unix)]
fn only_the_user(folder: &Path) -> Result<(), String> {
    use std::os::unix::fs::DirBuilderExt;
    use std::os::unix::fs::PermissionsExt;

    let failed = |error: std::io::Error| format!("{}: {error}", folder.display());
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
        .map_err(failed)?;
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).map_err(failed)
}

#[cfg(not(unix))]
fn only_the_user(folder: &Path) -> Result<(), String> {
    fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))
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

#[cfg(all(test, unix))]
#[path = "home.test.rs"]
mod tests;
