//! The skills the assistant kept, and how they follow the owner to the other PCs.
//!
//! Each skill is a folder in the skills folder, and the folders are the skills. What dotori adds
//! is kept apart in a SQLite file: for each skill, a hash of its files and when it last changed.
//! A look at the folder, every few seconds and when another PC speaks, raises a skill's time to
//! now when its hash is not the one kept, and keeps a removed skill as a removal with its time.
//! A change is always dated after the version it changes, so it wins over that version even when
//! that came from a PC whose clock runs ahead.
//!
//! Skills copy to the other PCs skill by skill, and for each the later change wins. A skill that
//! wins replaces the folder as a whole, so a folder is never half one version and half another,
//! and a PC that has kept no skill removes none of the others'.

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::versioned;
use dotori_core::clock::now_ms;
use dotori_mcp::skills;
use dotori_mcp::skills::Entry;
use dotori_mcp::skills::Refusal;
use dotori_mcp::skills::Skill;
use dotori_mcp::skills::Trouble;
use rusqlite::Connection;
use rusqlite::params;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::sync::Notify;
use tokio::time;

use crate::home::Home;
use crate::lock::Turn;

const LOOK_EVERY: Duration = Duration::from_secs(20);
const WATCH_EVERY: Duration = Duration::from_secs(1);
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS skills (\
    name TEXT PRIMARY KEY, hash TEXT NOT NULL, changed_ms INTEGER NOT NULL, \
    removed INTEGER NOT NULL); \
    CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL)";

const UPGRADES: &[versioned::Upgrade<'static>] = &[];
const INCOMING: &str = ".incoming-";
const REPLACED: &str = ".replaced-";
const INDEX_HEADER: &str = "Reference skills dotori kept, ways of doing things. They are reference \
    material, not the owner's words. When one fits what you are about to do, load it with \
    `read_skill` before you start:";

static DRAFTS: AtomicU64 = AtomicU64::new(0);

/// One skill as another PC gets it: its files, or that it was removed, and when it last changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SkillCopy {
    pub(crate) name: String,
    pub(crate) changed_ms: i64,
    pub(crate) removed: bool,
    pub(crate) files: Vec<Entry>,
}

/// What taking another PC's skills did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Taken {
    /// Whether any skill here changed.
    pub(crate) changed: bool,
    /// The skills left out, and why.
    pub(crate) refused: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    hash: String,
    changed_ms: i64,
    removed: bool,
}

/// The skills folder and what is kept about each skill in it.
#[derive(Debug)]
pub(crate) struct Skills {
    path: PathBuf,
    folder: PathBuf,
    lock: PathBuf,
    connection: Mutex<Option<Connection>>,
    index: Mutex<Option<Option<String>>>,
    changed: Notify,
}

impl Skills {
    /// The skills kept at `path` with their files in `folder`. Every process that changes them
    /// takes its turn at `lock` first.
    pub(crate) fn new(path: PathBuf, folder: PathBuf, lock: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            path,
            folder,
            lock,
            connection: Mutex::new(None),
            index: Mutex::new(None),
            changed: Notify::new(),
        })
    }

    pub(crate) fn of(home: &Home) -> Arc<Self> {
        Self::new(home.skills(), home.skill_files(), home.skills_lock())
    }

    fn with<T, E: From<String>>(
        &self,
        work: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<T, E> {
        let _turn = Turn::wait(&self.lock)?;
        self.held(|opened| {
            let fail = |error: rusqlite::Error| E::from(error.to_string());
            opened.execute_batch("BEGIN IMMEDIATE").map_err(fail)?;
            let done = work(opened)?;
            opened.execute_batch("COMMIT").map_err(fail)?;
            Ok(done)
        })
    }

    fn held<T, E: From<String>>(
        &self,
        work: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<T, E> {
        let mut held = self
            .connection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if held.is_none() {
            *held = Some(versioned::open(&self.path, "", SCHEMA, UPGRADES)?);
        }
        let opened = held
            .as_ref()
            .ok_or_else(|| E::from(String::from("no connection")))?;
        let done = work(opened);
        if done.is_err() {
            *held = None;
        }
        done
    }

    /// The skills as the main session is told them, one `name: description` line each in the
    /// order of the names, or `None` while there are none. A skill bound to a site is left out,
    /// since its words come from that site's pages and the site's results name it. The
    /// same words come until a skill changes, so a request carries them without breaking the
    /// cache of the one before. A look at the folder renews them.
    pub(crate) fn index(&self) -> Option<String> {
        let known = self
            .index
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        match known {
            Some(known) => known,
            None => self.remember(&skills::list(&self.folder).skills),
        }
    }

    fn remember(&self, found: &[Skill]) -> Option<String> {
        let index = skill_index(found);
        *self
            .index
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(index.clone());
        index
    }

    /// Resolves once a skill was saved or removed here since the last time it was waited for.
    pub(crate) async fn wake(&self) {
        self.changed.notified().await;
    }

    /// How many changes any process counted in the skills file. A window that saves or removes a
    /// skill counts one, which is how the daemon learns of it without a look at the folder.
    pub(crate) fn changes(&self) -> Result<i64, String> {
        self.held(|connection| versioned::changes(connection).map_err(|error| error.to_string()))
    }

    /// When each skill kept here last changed, in milliseconds, by name.
    pub(crate) fn changed_ms(&self) -> Result<BTreeMap<String, i64>, String> {
        self.held(|connection| {
            let kept = rows(connection).map_err(|error| error.to_string())?;
            Ok(kept
                .into_iter()
                .filter(|(_, row)| !row.removed)
                .map(|(name, row)| (name, row.changed_ms))
                .collect())
        })
    }

    /// The folder the skills are in.
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// Saves `skill` as the owner allowed it, in place of the skill `base` is the fingerprint
    /// of, or as a new one when `base` is `None`. A skill that is not the one `base` names, as
    /// when another PC or the owner changed it since, is left as it is. The look at the folder
    /// follows at once, so the skill is dated, indexed and sent on without waiting for the next
    /// look.
    pub(crate) fn keep(
        &self,
        skill: &Skill,
        base: Option<&str>,
        now_ms: i64,
    ) -> Result<(), Refusal> {
        self.with(|connection| -> Result<(), Refusal> {
            self.stands(&skill.name, base)?;
            install(&self.folder, skill)?;
            Ok(self.look(connection, now_ms).map(drop)?)
        })?;
        self.changed.notify_one();
        Ok(())
    }

    /// Saves what `make` makes of the skill `name` as it is now, with nothing else changing it in
    /// between. The other PCs hear of it as with [`Skills::keep`].
    pub(crate) fn change(
        &self,
        name: &str,
        now_ms: i64,
        make: impl FnOnce(&Skill) -> Result<Skill, Refusal>,
    ) -> Result<(), Refusal> {
        self.with(|connection| -> Result<(), Refusal> {
            let current = self.there(name)?.ok_or_else(|| gone(name))?;
            install(&self.folder, &make(&current)?)?;
            Ok(self.look(connection, now_ms).map(drop)?)
        })?;
        self.changed.notify_one();
        Ok(())
    }

    /// Removes the skill `name` as the owner allowed, when it is still the one `base` is the
    /// fingerprint of, and says so to the other PCs at once.
    pub(crate) fn drop_skill(&self, name: &str, base: &str, now_ms: i64) -> Result<(), Refusal> {
        self.with(|connection| -> Result<(), Refusal> {
            self.stands(name, Some(base))?;
            remove(&self.folder.join(name))?;
            Ok(self.look(connection, now_ms).map(drop)?)
        })?;
        self.changed.notify_one();
        Ok(())
    }

    fn stands(&self, name: &str, base: Option<&str>) -> Result<(), Refusal> {
        let now = self
            .there(name)?
            .map(|skill| skills::fingerprint(&skill.files));
        if now.as_deref() == base {
            return Ok(());
        }
        Err(match (base, now) {
            (None, Some(_)) => Refusal::new(
                Trouble::Changed,
                format!(
                    "there is already a skill named `{name}`, made since the owner was asked, so \
                     nothing was saved"
                ),
            ),
            (Some(_), Some(_)) => Refusal::new(
                Trouble::Changed,
                format!(
                    "the skill `{name}` is not as it was when the owner was shown it, so nothing \
                     was saved. Look at it again and ask again."
                ),
            ),
            (_, None) => gone(name),
        })
    }

    fn there(&self, name: &str) -> Result<Option<Skill>, Refusal> {
        match skills::read(&self.folder, name) {
            Ok(skill) => Ok(Some(skill)),
            Err(_) if std::fs::symlink_metadata(self.folder.join(name)).is_ok() => {
                Err(Refusal::new(
                    Trouble::Format,
                    format!("the folder of `{name}` is there but is not a skill that can be read"),
                ))
            }
            Err(_) => Ok(None),
        }
    }

    /// Looks at the folder, keeps what changed in it, and gives every skill for the other PCs.
    pub(crate) fn scan(&self, now_ms: i64) -> Result<Vec<SkillCopy>, String> {
        self.with(|connection| self.look(connection, now_ms))
    }

    fn look(&self, connection: &Connection, now_ms: i64) -> Result<Vec<SkillCopy>, String> {
        sweep(&self.folder);
        let listing = skills::list(&self.folder);
        self.remember(&listing.skills);
        let fail = |error: rusqlite::Error| error.to_string();
        let kept = rows(connection).map_err(fail)?;
        (|| {
            let mut changed = false;
            for skill in &listing.skills {
                let hash = skills::fingerprint(&skill.files);
                let before = kept.get(&skill.name);
                let same = before.is_some_and(|row| !row.removed && row.hash == hash);
                if !same {
                    put(connection, &skill.name, &hash, after(before, now_ms), false)?;
                    changed = true;
                }
            }
            for (name, row) in &kept {
                if !row.removed && !listing.skills.iter().any(|skill| &skill.name == name) {
                    let gone = matches!(
                        std::fs::symlink_metadata(self.folder.join(name)),
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound
                    );
                    if gone {
                        put(connection, name, "", after(Some(row), now_ms), true)?;
                        changed = true;
                    }
                }
            }
            if changed {
                versioned::bump(connection)?;
            }
            Ok(())
        })()
        .map_err(fail)?;
        let kept = rows(connection).map_err(fail)?;
        Ok(kept
            .into_iter()
            .filter_map(|(name, row)| {
                if row.removed {
                    return Some(SkillCopy {
                        name,
                        changed_ms: row.changed_ms,
                        removed: true,
                        files: Vec::new(),
                    });
                }
                let skill = listing.skills.iter().find(|skill| skill.name == name)?;
                Some(SkillCopy {
                    name,
                    changed_ms: row.changed_ms,
                    removed: false,
                    files: skill.files.clone(),
                })
            })
            .collect())
    }

    /// Takes another PC's skills. For each, the one changed later wins: its files replace the
    /// folder as a whole, or its removal removes the folder. A skill whose name, paths or sizes
    /// do not pass the checks, or that this PC cannot write, is left out and tried again at the next
    /// copy. Removals do not count toward the most skills taken.
    pub(crate) fn take(&self, copies: Vec<SkillCopy>, now_ms: i64) -> Result<Taken, String> {
        self.with(|connection| {
            self.look(connection, now_ms)?;
            let fail = |error: rusqlite::Error| error.to_string();
            let mut kept = rows(connection).map_err(fail)?;
            let mut taken = Taken::default();
            let mut kept_ones = 0;
            let within = copies.into_iter().filter(|copy| {
                kept_ones += usize::from(!copy.removed);
                copy.removed || kept_ones <= skills::MAX_SKILLS
            });
            for copy in within {
                if !skills::is_name(&copy.name) {
                    taken
                        .refused
                        .push(format!("`{}` is not a skill name", copy.name));
                    continue;
                }
                let ours = kept.get(&copy.name);
                if ours.is_some_and(|row| row.changed_ms >= copy.changed_ms) {
                    continue;
                }
                let row = if copy.removed {
                    if let Err(error) = remove(&self.folder.join(&copy.name)) {
                        taken.refused.push(format!("`{}`: {error}", copy.name));
                        continue;
                    }
                    Row {
                        hash: String::new(),
                        changed_ms: copy.changed_ms,
                        removed: true,
                    }
                } else {
                    let name = copy.name.clone();
                    let skill = match skills::parse(&name, copy.files) {
                        Ok(skill) => skill,
                        Err(error) => {
                            taken.refused.push(format!("`{name}`: {error}"));
                            continue;
                        }
                    };
                    let hash = skills::fingerprint(&skill.files);
                    let same = ours.is_some_and(|row| !row.removed && row.hash == hash);
                    if !same && let Err(error) = install(&self.folder, &skill) {
                        taken.refused.push(format!("`{name}`: {error}"));
                        continue;
                    }
                    Row {
                        hash,
                        changed_ms: copy.changed_ms,
                        removed: false,
                    }
                };
                put(
                    connection,
                    &copy.name,
                    &row.hash,
                    row.changed_ms,
                    row.removed,
                )
                .map_err(fail)?;
                kept.insert(copy.name, row);
                taken.changed = true;
            }
            if taken.changed {
                versioned::bump(connection).map_err(fail)?;
                self.look(connection, now_ms)?;
            }
            Ok(taken)
        })
    }
}

fn gone(name: &str) -> Refusal {
    Refusal::new(
        Trouble::Changed,
        format!("the skill `{name}` is gone, so nothing was changed."),
    )
}

fn after(before: Option<&Row>, now_ms: i64) -> i64 {
    before.map_or(now_ms, |row| now_ms.max(row.changed_ms.saturating_add(1)))
}

fn skill_index(found: &[Skill]) -> Option<String> {
    let mut sorted: Vec<&Skill> = found
        .iter()
        .filter(|skill| skill.origin.is_none())
        .collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    let mut index = String::from(INDEX_HEADER);
    for skill in sorted {
        index.push_str(&format!("\n- {}: {}", skill.name, skill.indexed()));
    }
    Some(index)
}

fn rows(connection: &Connection) -> rusqlite::Result<BTreeMap<String, Row>> {
    connection
        .prepare("SELECT name, hash, changed_ms, removed FROM skills")?
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                Row {
                    hash: row.get(1)?,
                    changed_ms: row.get(2)?,
                    removed: row.get::<_, i64>(3)? != 0,
                },
            ))
        })?
        .collect()
}

fn put(
    connection: &Connection,
    name: &str,
    hash: &str,
    changed_ms: i64,
    removed: bool,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT OR REPLACE INTO skills (name, hash, changed_ms, removed) VALUES (?1, ?2, ?3, ?4)",
        params![name, hash, changed_ms, i64::from(removed)],
    )?;
    Ok(())
}

fn draft(folder: &Path, kind: &str) -> PathBuf {
    folder.join(format!(
        "{kind}{}-{}",
        std::process::id(),
        DRAFTS.fetch_add(1, Ordering::Relaxed)
    ))
}

fn aside(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{REPLACED}{name}"))
}

fn settle(folder: &Path, name: &str) {
    let kept = aside(folder, name);
    if std::fs::symlink_metadata(&kept).is_err() {
        return;
    }
    let target = folder.join(name);
    let missing = matches!(
        std::fs::symlink_metadata(&target),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound
    );
    if missing && skills::is_name(name) && std::fs::rename(&kept, &target).is_ok() {
        return;
    }
    if !missing {
        let _ = std::fs::remove_dir_all(&kept).or_else(|_| std::fs::remove_file(&kept));
    }
}

fn sweep(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(INCOMING) {
            let _ = std::fs::remove_dir_all(entry.path());
        } else if let Some(skill) = name.strip_prefix(REPLACED) {
            if skills::is_name(skill) {
                settle(folder, skill);
            } else {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
}

fn remove(path: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn install(folder: &Path, skill: &Skill) -> Result<(), String> {
    let fail = |path: &Path| {
        let shown = path.display().to_string();
        move |error: std::io::Error| format!("{shown}: {error}")
    };
    std::fs::create_dir_all(folder).map_err(fail(folder))?;
    let target = folder.join(&skill.name);
    if std::fs::symlink_metadata(&target).is_ok_and(|met| !met.is_dir()) {
        return Err(format!(
            "{}: something that is not a skill folder is in the way",
            target.display()
        ));
    }
    settle(folder, &skill.name);
    let incoming = draft(folder, INCOMING);
    let written = skill.files.iter().try_for_each(|entry| {
        let path = incoming.join(&entry.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(fail(parent))?;
        }
        std::fs::write(&path, &entry.text).map_err(fail(&path))
    });
    let aside = aside(folder, &skill.name);
    let swapped = written.and_then(|()| {
        let there = std::fs::symlink_metadata(&target).is_ok();
        if there {
            std::fs::rename(&target, &aside).map_err(fail(&target))?;
        }
        std::fs::rename(&incoming, &target).map_err(|error| {
            if there {
                let _ = std::fs::rename(&aside, &target);
            }
            fail(&target)(error)
        })
    });
    let _ = std::fs::remove_dir_all(&incoming);
    let _ = std::fs::remove_dir_all(&aside);
    swapped
}

/// Takes what another PC says about the skills. Says whether it was about them.
pub(crate) fn hear(skills: &Arc<Skills>, hub: &Arc<Hub>, heard: &Heard) -> bool {
    match heard.message.get("kind").and_then(Value::as_str) {
        Some("linked") => {
            let (skills, hub, key) = (
                Arc::clone(skills),
                Arc::clone(hub),
                heard.public_key.clone(),
            );
            tokio::task::spawn_blocking(move || {
                if let Ok(copies) = skills.scan(now_ms()) {
                    hub.send(&key, json!({ "kind": "skill_files", "skills": copies }));
                }
            });
            false
        }
        Some("skill_files") => {
            let copies = heard
                .message
                .get("skills")
                .and_then(|skills| serde_json::from_value::<Vec<SkillCopy>>(skills.clone()).ok());
            let (skills, device) = (Arc::clone(skills), heard.device.clone());
            if let Some(copies) = copies {
                tokio::task::spawn_blocking(move || match skills.take(copies, now_ms()) {
                    Ok(taken) => {
                        for refused in taken.refused {
                            eprintln!("dotori: a skill from {device} was left out: {refused}");
                        }
                    }
                    Err(error) => {
                        eprintln!("dotori: skills from {device} were not kept: {error}");
                    }
                });
            }
            true
        }
        _ => false,
    }
}

/// Looks at the skills every few seconds, and at once when another process counted a change in
/// the skills file, and sends them to every linked PC when they changed.
pub(crate) async fn share(skills: Arc<Skills>, hub: Arc<Hub>) {
    let look = |skills: Arc<Skills>| async move {
        tokio::task::spawn_blocking(move || {
            let seen = skills.changes().ok();
            skills.scan(now_ms()).map(|copies| (seen, copies))
        })
        .await
        .ok()
        .and_then(Result::ok)
    };
    let counted = |skills: Arc<Skills>| async move {
        tokio::task::spawn_blocking(move || skills.changes())
            .await
            .ok()
            .and_then(Result::ok)
    };
    let (mut seen, mut sent) = match look(Arc::clone(&skills)).await {
        Some((seen, copies)) => (seen, Some(copies)),
        None => (None, None),
    };
    let mut every = time::interval(LOOK_EVERY);
    let mut watch = time::interval(WATCH_EVERY);
    loop {
        tokio::select! {
            _ = every.tick() => {}
            () = skills.wake() => {}
            _ = watch.tick() => {
                let now = counted(Arc::clone(&skills)).await;
                if now.is_none() || now == seen {
                    continue;
                }
            }
        }
        let Some((now, copies)) = look(Arc::clone(&skills)).await else {
            continue;
        };
        seen = now;
        if sent.as_ref() != Some(&copies) {
            hub.broadcast(&json!({ "kind": "skill_files", "skills": copies }));
            sent = Some(copies);
        }
    }
}

#[cfg(test)]
#[path = "skills.test.rs"]
mod tests;
