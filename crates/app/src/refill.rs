//! Starting this PC over once a backup was restored on another. The PCs hold data of different
//! generations then and exchange nothing, as a merge would bring back what the restore undid. The
//! PC of the earlier generation quits, and as it starts again it sets what the PCs share aside and
//! takes it from the others, as a PC that just joined them does. Its own settings, its key and the
//! vault stay.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_connectors::peer::copies::Copies;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_core::clock::now_ms;
use dotori_link::wire::Generation;
use rusqlite::Connection;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::door::Opener;
use crate::first_run;
use crate::home::Home;
use crate::lock::Exclusive;
use crate::main_session::Linked;
use crate::pc_store::Behind;
use crate::pc_store::PcStore;
use crate::replication::Replication;
use crate::settings::leave_only_own;
use crate::settings::let_go;
use crate::settings_copies::SettingsCopies;

mod restore;

#[cfg(feature = "window")]
pub(crate) use restore::asked_to_restore;

const DROPPED: &str = "dropped";
const KEPT_FOR_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const LOOK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const WINDOWS_WAIT: Duration = if cfg!(test) {
    Duration::from_millis(50)
} else {
    Duration::from_secs(30)
};
const LEAVING_WAIT: Duration = Duration::from_secs(60);
const TRY_AGAIN: Duration = Duration::from_secs(10 * 60);
const ASK_EVERY: Duration = Duration::from_secs(1);
const FILLED: &str = "filled";
const DRAFT: &str = "settings.own";

/// Whether dotori quit for good or to start again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum After {
    Ends,
    StartsAgain,
}

/// Puts an unpacked backup in the place of this PC's data, or starts this PC over when it is
/// behind, before anything opens its data. Says whether a window
/// was open before and comes back. When something keeps the data in place, this PC goes on with
/// it as it was and tries again later. It fails only when the data is neither in its place nor
/// whole aside, as dotori must not start with a part of it.
pub(crate) fn settle(home: &Home) -> Result<bool, String> {
    let store = PcStore::new(home);
    if restore::settle(home, &store)? {
        return Ok(true);
    }
    let behind = match store.behind() {
        Ok(Some(behind)) => behind,
        Ok(None) => {
            drop_old(home, &store, now_ms());
            return Ok(false);
        }
        Err(error) => {
            eprintln!("dotori: {error}");
            return Ok(false);
        }
    };
    match start_over(home, &store, &behind.generation) {
        Ok(()) => {
            eprintln!("dotori: set the data here aside to take what was restored on another PC")
        }
        Err(error) => {
            eprintln!("dotori: this PC keeps its data and links with no other: {error}");
            let aside = aside(home, &behind.generation);
            put_back(&home.data(), &aside)
                .map_err(|error| format!("the data set aside is not back: {error}"))?;
        }
    }
    Ok(behind.window)
}

/// Makes way for the dotori this process starts next. It gives the windows time to close first: a
/// window that looks whether dotori still runs would otherwise take the next one for the one it
/// knew, and keep the data open.
#[cfg(feature = "window")]
pub(crate) fn make_way(home: &Home) {
    match Exclusive::try_take(&home.leaving_lock()) {
        Ok(lock) => std::mem::forget(lock),
        Err(error) => eprintln!("dotori: {error}"),
    }
    if let Err(error) = Opener::Windows.take_within(home, WINDOWS_WAIT) {
        eprintln!("dotori: cannot see whether a window is open: {error}");
    }
}

/// Where this PC set aside what it held before it took the data of `generation`.
pub(crate) fn aside(home: &Home, generation: &Generation) -> PathBuf {
    let id: String = generation
        .id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(32)
        .collect();
    home.put_aside()
        .join(format!("{}-{}-{id}", generation.count, generation.at_ms))
}

struct Closed {
    _left: Exclusive,
    _windows: Exclusive,
}

fn closed(home: &Home) -> Result<Closed, String> {
    let_go(&home.settings());
    Ok(Closed {
        _left: Exclusive::try_take_within(&home.leaving_lock(), LEAVING_WAIT)?
            .ok_or("the dotori before this one is still ending")?,
        _windows: Opener::Windows
            .take_within(home, WINDOWS_WAIT)?
            .ok_or("a window is still open")?,
    })
}

fn start_over(home: &Home, store: &PcStore, generation: &Generation) -> Result<(), String> {
    let _closed = closed(home)?;
    let aside = aside(home, generation);
    set_aside(home, &aside)?;
    keep_own_settings(home, &aside)?;
    first_run::start_over(store, generation, now_ms())
}

fn set_aside(home: &Home, aside: &Path) -> Result<(), String> {
    let fail = |path: &Path, error: io::Error| format!("{}: {error}", path.display());
    for old in listed(&home.put_aside()).map_err(|error| fail(&home.put_aside(), error))? {
        if old != aside {
            fs::remove_dir_all(&old).map_err(|error| fail(&old, error))?;
        }
    }
    only_the_user(aside).map_err(|error| fail(aside, error))?;
    let data = home.data();
    for from in listed(&data).map_err(|error| fail(&data, error))? {
        let Some(name) = from.file_name().filter(|name| shared(home, name)) else {
            continue;
        };
        let to = aside.join(name);
        let moved = if to.exists() {
            remove(&from)
        } else {
            fs::rename(&from, &to)
        };
        moved.map_err(|error| fail(&from, error))?;
    }
    Ok(())
}

fn shared(home: &Home, name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    home.shared_data()
        .iter()
        .filter_map(|path| path.file_name()?.to_str())
        .any(|known| {
            name.strip_prefix(known)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '.']))
        })
}

fn keep_own_settings(home: &Home, aside: &Path) -> Result<(), String> {
    let settings = home.settings();
    let Some(from) = settings
        .file_name()
        .map(|name| aside.join(name))
        .filter(|from| from.exists())
    else {
        return Ok(());
    };
    let draft = home.data().join(DRAFT);
    let fail = |error: io::Error| format!("{}: {error}", draft.display());
    if draft.exists() {
        fs::remove_file(&draft).map_err(fail)?;
    }
    let to = draft
        .to_str()
        .ok_or_else(|| format!("{} is no path SQLite can write to", draft.display()))?;
    Connection::open(&from)
        .and_then(|connection| connection.execute("VACUUM INTO ?1", [to]))
        .map_err(|error| format!("{}: {error}", from.display()))?;
    leave_only_own(&draft)?;
    fs::rename(&draft, &settings).map_err(fail)
}

fn put_back(data: &Path, aside: &Path) -> Result<(), String> {
    let back = || -> io::Result<()> {
        for from in listed(aside)? {
            let Some(name) = from.file_name() else {
                continue;
            };
            let to = data.join(name);
            if to.exists() {
                remove(&to)?;
            }
            fs::rename(&from, &to)?;
        }
        if aside.exists() {
            fs::remove_dir(aside)?;
        }
        Ok(())
    };
    back().map_err(|error| format!("{}: {error}", aside.display()))
}

fn listed(folder: &Path) -> io::Result<Vec<PathBuf>> {
    match fs::read_dir(folder) {
        Ok(entries) => entries.map(|entry| Ok(entry?.path())).collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn remove(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn only_the_user(folder: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

fn drop_old(home: &Home, store: &PcStore, now_ms: i64) {
    let dropped = store.put_aside_at().and_then(|at| {
        if at.is_none_or(|at| now_ms.saturating_sub(at) < KEPT_FOR_MS) {
            return Ok(());
        }
        drop_whole(&home.put_aside())?;
        store.nothing_put_aside()
    });
    if let Err(error) = dropped {
        eprintln!("dotori: what was set aside stays: {error}");
    }
}

fn drop_whole(put_aside: &Path) -> Result<(), String> {
    let fail = |path: &Path, error: io::Error| format!("{}: {error}", path.display());
    let dropped = put_aside.join(DROPPED);
    let mut asides = listed(put_aside).map_err(|error| fail(put_aside, error))?;
    asides.sort_by_key(|aside| *aside != dropped);
    for aside in asides {
        if aside != dropped {
            fs::rename(&aside, &dropped).map_err(|error| fail(&aside, error))?;
        }
        remove(&dropped).map_err(|error| fail(&dropped, error))?;
    }
    match fs::remove_dir(put_aside) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(fail(put_aside, error)),
        _ => Ok(()),
    }
}

/// Drops what this PC set aside once it was kept for a week, while dotori runs.
pub(crate) async fn drop_old_daily(home: Home) {
    let mut every = time::interval(LOOK_EVERY);
    loop {
        every.tick().await;
        let home = home.clone();
        let _ = tokio::task::spawn_blocking(move || {
            drop_old(&home, &PcStore::new(&home), now_ms());
        })
        .await;
    }
}

/// Waits until a PC with data of a later generation answers, keeps that for the next start, and
/// sets `again`. A start that could not set the data aside leaves some time before the next.
pub(crate) async fn falls_behind(home: &Home, hub: Option<Arc<Hub>>, again: &AtomicBool) {
    let Some(hub) = hub else {
        return std::future::pending().await;
    };
    let store = PcStore::new(home);
    if !matches!(store.behind(), Ok(None)) {
        time::sleep(TRY_AGAIN).await;
    }
    loop {
        let behind = Behind {
            generation: hub.behind().await,
            window: Exclusive::held(&home.windows_lock()).unwrap_or(false),
        };
        match store.keep_behind(&behind) {
            Ok(()) => break,
            Err(error) => eprintln!("dotori: cannot keep that this PC is behind: {error}"),
        }
        time::sleep(TRY_AGAIN).await;
    }
    eprintln!("dotori: a backup was restored on another PC; starting again to take its data");
    again.store(true, Ordering::SeqCst);
}

/// Follows a PC that started over until it has what the others hold, and tells the others when
/// this PC has it, so none takes a PC that is still empty for one that has all there is.
#[derive(Debug)]
pub(crate) struct Refill {
    store: PcStore,
    refilling: AtomicBool,
    filled: Mutex<BTreeSet<String>>,
}

impl Refill {
    pub(crate) fn new(store: PcStore) -> Self {
        Self {
            refilling: AtomicBool::new(store.refilling()),
            store,
            filled: Mutex::default(),
        }
    }

    /// Takes a message about which PC has all its data. Says whether it was one.
    pub(crate) fn hear(&self, hub: &Hub, heard: &Heard) -> bool {
        match heard.message.get("kind").and_then(Value::as_str) {
            Some("linked") => {
                if !self.refilling.load(Ordering::SeqCst) {
                    hub.send(&heard.public_key, json!({ "kind": FILLED }));
                }
                false
            }
            Some(FILLED) => {
                self.filled
                    .lock()
                    .expect("unpoisoned")
                    .insert(heard.public_key.clone());
                true
            }
            _ => false,
        }
    }

    /// Waits until this PC has the settings, the records and the memory of a PC that has all its
    /// data, and ends the refill. Returns at once on a PC that has its data.
    pub(crate) async fn finish(
        &self,
        linked: &Linked,
        settings: &SettingsCopies,
        copies: &Copies,
        replication: &Replication,
    ) {
        if !self.refilling.load(Ordering::SeqCst) {
            return;
        }
        while !self.has_all(linked, settings, copies, replication).await {
            time::sleep(ASK_EVERY).await;
        }
        while let Err(error) = self.store.refilled() {
            eprintln!("dotori: cannot keep that this PC has its data again: {error}");
            time::sleep(ASK_EVERY).await;
        }
        self.refilling.store(false, Ordering::SeqCst);
        linked.hub.broadcast(&json!({ "kind": FILLED }));
        eprintln!("dotori: this PC has the data of the restored backup");
    }

    async fn has_all(
        &self,
        linked: &Linked,
        settings: &SettingsCopies,
        copies: &Copies,
        replication: &Replication,
    ) -> bool {
        if !replication.follows_closely() {
            return false;
        }
        let filled = self.filled.lock().expect("unpoisoned").clone();
        for (key, _) in linked.hub.linked() {
            if filled.contains(&key) && settings.took_from(&key) && copies.holds_all_of(&key).await
            {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
#[path = "refill.test.rs"]
mod tests;
