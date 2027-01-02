//! Putting an unpacked backup in the place of this PC's data. A window unpacks and checks it and
//! asks dotori to start again. That start, before anything opens the data, sets what the PCs share
//! aside and moves the backup in, a step at a time, so one that was cut off goes on where it was
//! and one that fails leaves everything as it was.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::Path;

use dotori_core::clock::now_ms;
use dotori_link::wire::Generation;

use crate::home::Home;
use crate::lock::Exclusive;
use crate::pc_store::PcStore;
use crate::settings::take_own_of;

use super::aside;
use super::closed;
use super::listed;
use super::put_back;
use super::remove;
use super::set_aside;
use super::shared;

const WAITS: &str = "waits";
const GOES_IN: &str = "goes-in";

/// Says whether an unpacked backup waited, and then this PC starts with it or, when it could not
/// go in, with the data it had.
pub(super) fn settle(home: &Home, store: &PcStore) -> Result<bool, String> {
    let generation = match store.restoring() {
        Ok(Some(generation)) => generation,
        Ok(None) => {
            drop_unfinished(home);
            return Ok(false);
        }
        Err(error) => {
            eprintln!("dotori: {error}");
            return Ok(false);
        }
    };
    match go_in(home, store, &generation) {
        Ok(()) => eprintln!("dotori: this PC has the data of the restored backup"),
        Err(error) => {
            eprintln!("dotori: the backup was not restored: {error}");
            take_back(home, &generation)
                .map_err(|error| format!("the data from before is not back: {error}"))?;
            store.not_restored()?;
        }
    }
    drop_unfinished(home);
    Ok(true)
}

fn drop_unfinished(home: &Home) {
    let folder = home.restoring();
    if !folder.exists() || Exclusive::held(&home.windows_lock()).unwrap_or(true) {
        return;
    }
    if let Err(error) = fs::remove_dir_all(&folder) {
        eprintln!("dotori: {}: {error}", folder.display());
    }
}

fn go_in(home: &Home, store: &PcStore, generation: &Generation) -> Result<(), String> {
    let _closed = closed(home)?;
    let (waits, goes_in) = (home.restoring().join(WAITS), home.restoring().join(GOES_IN));
    let aside = aside(home, generation);
    let fail = |path: &Path, error: io::Error| format!("{}: {error}", path.display());
    if waits.exists() {
        let name = name_of(&home.settings())?;
        let own = [home.settings(), aside.join(&name)]
            .into_iter()
            .find(|own| own.exists());
        if let Some(own) = own {
            take_own_of(&waits.join(&name), &own)?;
        }
        set_aside(home, &aside)?;
        fs::rename(&waits, &goes_in).map_err(|error| fail(&waits, error))?;
    } else if !aside.exists() {
        return Err(String::from("the unpacked backup is gone"));
    }
    for from in listed(&goes_in).map_err(|error| fail(&goes_in, error))? {
        fs::rename(&from, home.data().join(name_of(&from)?)).map_err(|error| fail(&from, error))?;
    }
    store.restored(generation, now_ms())
}

fn take_back(home: &Home, generation: &Generation) -> Result<(), String> {
    let aside = aside(home, generation);
    let data = home.data();
    if aside.exists() && !home.restoring().join(WAITS).exists() {
        let removed = || -> io::Result<()> {
            for new in listed(&data)? {
                if new.file_name().is_some_and(|name| shared(home, name)) {
                    remove(&new)?;
                }
            }
            Ok(())
        };
        removed().map_err(|error| format!("{}: {error}", data.display()))?;
    }
    put_back(&data, &aside)
}

fn name_of(path: &Path) -> Result<String, String> {
    path.file_name()
        .and_then(OsStr::to_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{} has no name", path.display()))
}

/// Keeps that what `fill` puts in an empty folder takes the place of this PC's data once dotori
/// starts again, and asks dotori to do that. Nothing changes here when it fails.
#[cfg(feature = "window")]
pub(crate) fn asked_to_restore<E: From<String>>(
    home: &Home,
    ask: impl FnOnce() -> Result<(), String>,
    fill: impl FnOnce(&Path) -> Result<(), E>,
) -> Result<(), E> {
    let folder = home.restoring();
    let fail = |error: io::Error| E::from(format!("{}: {error}", folder.display()));
    let store = PcStore::new(home);
    if store.restoring()?.is_some() {
        return Err(E::from(String::from("another backup waits already")));
    }
    if folder.exists() {
        fs::remove_dir_all(&folder).map_err(fail)?;
    }
    let waits = folder.join(WAITS);
    super::only_the_user(&waits).map_err(fail)?;
    let asked = fill(&waits).and_then(|()| {
        store.keep_restoring(&uuid::Uuid::now_v7().simple().to_string(), now_ms())?;
        ask().map_err(|error| match store.not_restored() {
            Ok(()) => E::from(error),
            Err(kept) => E::from(format!("{error}; {kept}")),
        })
    });
    if asked.is_err() {
        let _ = fs::remove_dir_all(&folder);
    }
    asked
}

#[cfg(all(test, feature = "window"))]
#[path = "restore.test.rs"]
mod tests;
