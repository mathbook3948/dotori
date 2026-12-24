//! What this PC keeps, as a window on another device, such as a phone, sees it: the drawer's
//! lists, the routines page, the skills page, the memory page, the usage page and the settings. Such a window cannot read this PC's files, so this PC reads and
//! changes them for it and words what it shows the way its own windows draw it.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use dotori_link::window::FactPage;
use dotori_link::window::Finds;
use dotori_link::window::Glance;
use dotori_link::window::MemoryList;
use dotori_link::window::PastRun;
use dotori_link::window::RoutineList;
use dotori_link::window::SettingsPage;
use dotori_link::window::SettingsPart;
use dotori_link::window::SiteIcon;
use dotori_link::window::SkillList;
use dotori_link::window::SkillPage;
use dotori_link::window::ToWindow;
use dotori_link::window::Toward;
use dotori_link::window::UsageReport;
use dotori_link::window::UsageSpan;
use tokio::sync::Mutex;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

/// Reads and changes what this PC keeps for a window on another device.
pub trait Keeping: Send + Sync + 'static {
    /// What the drawer lists now.
    fn glance(&self) -> Glance;
    /// What the search for `query` finds before the record `before`, newest first. It gives up
    /// with nothing once `wanted` turns false. Blocks while it reads the record.
    fn find(&self, query: &str, before: Option<&str>, wanted: &AtomicBool) -> Finds;
    /// The conversation `toward` a side of the record `id`.
    fn past(&self, id: &str, toward: Toward) -> PastRun;
    /// The routines page now.
    fn routines(&self) -> RoutineList;
    /// Turns the routine `id` on or off, then the page, saying why when that did not take.
    fn turn_routine(&self, id: &str, on: bool) -> RoutineList;
    /// Removes the routine `id`, then the page, saying why when that did not take.
    fn remove_routine(&self, id: &str) -> RoutineList;
    /// The skills page now.
    fn skills(&self) -> SkillList;
    /// The icon of each site the skills page names, as this PC keeps it now, without asking
    /// anything.
    fn skill_icons(&self) -> Vec<SiteIcon>;
    /// Asks the sites the skills page names, and this PC keeps no icon of, for their icons.
    /// Blocks while it asks.
    fn read_skill_icons(&self);
    /// The skill `name`, or `None` when there is none by that name.
    fn skill(&self, name: &str) -> Option<SkillPage>;
    /// Removes the skill `name` if it is still the one `base` is the fingerprint of, then the
    /// page, saying why when that did not take.
    fn remove_skill(&self, name: &str, base: &str) -> SkillList;
    /// The memory page now: the newest facts, or those `query` finds when it is not empty.
    fn memory(&self, query: &str) -> MemoryList;
    /// The fact `id`, or `None` when there is none by that id.
    fn fact(&self, id: &str) -> Option<FactPage>;
    /// How many tokens the models used over `span`.
    fn usage(&self, span: UsageSpan) -> UsageReport;
    /// The settings part `part` now.
    fn settings(&self, part: SettingsPart) -> SettingsPage;
    /// Looks up what the settings part `part` shows that this PC has to ask elsewhere, such as
    /// whether a newer dotori is out, and says whether there may be more to look up after that.
    /// Blocks while it asks.
    fn settle(&self, part: SettingsPart) -> bool;
    /// Sets the row `row` of the settings part `part` to `value`, then the part, saying why
    /// when that did not take.
    fn set_setting(
        &self,
        part: SettingsPart,
        row: &str,
        value: &str,
        was: Option<&str>,
    ) -> SettingsPage;
}

impl std::fmt::Debug for dyn Keeping {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Keeping")
    }
}

/// What a window on another device asks of what this PC keeps.
pub(super) enum Asked {
    Glance,
    Routines,
    Turn { id: String, on: bool },
    Remove { id: String },
    Skills,
    Skill { name: String },
    RemoveSkill { name: String, base: String },
    Memory { query: String },
    Fact { id: String },
    Usage { span: UsageSpan },
    Past { id: String, toward: Toward },
}

/// The search one window on another device runs. A search can take long, so it runs beside the
/// line, and a new one ends the one before it.
pub(super) struct Finding {
    out: mpsc::UnboundedSender<String>,
    wanted: Arc<AtomicBool>,
    looking: JoinSet<()>,
}

impl Finding {
    pub(super) fn new(out: mpsc::UnboundedSender<String>) -> Self {
        Self {
            out,
            wanted: Arc::default(),
            looking: JoinSet::new(),
        }
    }

    pub(super) fn find(
        &mut self,
        keeping: &Arc<dyn Keeping>,
        query: String,
        before: Option<String>,
    ) {
        self.wanted.store(false, Ordering::Relaxed);
        while self.looking.try_join_next().is_some() {}
        let wanted = Arc::new(AtomicBool::new(true));
        self.wanted = Arc::clone(&wanted);
        let keeping = Arc::clone(keeping);
        let out = self.out.clone();
        self.looking.spawn(async move {
            let found = tokio::task::spawn_blocking({
                let wanted = Arc::clone(&wanted);
                move || {
                    let found = keeping.find(&query, before.as_deref(), &wanted);
                    ToWindow::Found {
                        query,
                        before,
                        found,
                    }
                }
            })
            .await;
            if wanted.load(Ordering::Relaxed)
                && let Ok(found) = found
                && let Ok(line) = serde_json::to_string(&found)
            {
                let _ = out.send(line);
            }
        });
    }
}

impl Drop for Finding {
    fn drop(&mut self) {
        self.wanted.store(false, Ordering::Relaxed);
    }
}

/// The settings parts one window on another device has open. Each part is answered at once with
/// what this PC knows, and again whenever what it has to ask elsewhere changes the page, so a slow
/// server never holds up the page or the line. Looking stops when the window goes.
pub(super) struct OpenParts {
    out: mpsc::UnboundedSender<String>,
    turn: Arc<Mutex<()>>,
    following: HashMap<SettingsPart, JoinSet<()>>,
}

impl OpenParts {
    pub(super) fn new(out: mpsc::UnboundedSender<String>) -> Self {
        Self {
            out,
            turn: Arc::default(),
            following: HashMap::new(),
        }
    }

    pub(super) async fn open(&mut self, keeping: &Arc<dyn Keeping>, part: SettingsPart) {
        self.answer(keeping, part, move |keeping| keeping.settings(part))
            .await;
    }

    pub(super) async fn set(
        &mut self,
        keeping: &Arc<dyn Keeping>,
        part: SettingsPart,
        row: String,
        value: String,
        was: Option<String>,
    ) {
        self.answer(keeping, part, move |keeping| {
            keeping.set_setting(part, &row, &value, was.as_deref())
        })
        .await;
    }

    async fn answer(
        &mut self,
        keeping: &Arc<dyn Keeping>,
        part: SettingsPart,
        page: impl FnOnce(&dyn Keeping) -> SettingsPage + Send + 'static,
    ) {
        self.following.remove(&part);
        let sent = {
            let _turn = self.turn.lock().await;
            let sent = worked(keeping, page).await;
            if let Some(page) = &sent {
                send(&self.out, page);
            }
            sent
        };
        if let Some(sent) = sent {
            let mut followed = JoinSet::new();
            followed.spawn(follow(
                Arc::clone(keeping),
                Arc::clone(&self.turn),
                self.out.clone(),
                sent,
            ));
            self.following.insert(part, followed);
        }
    }
}

/// The skills page one window on another device has open. The page is answered at once, with
/// the icons this PC keeps of its sites just before it, so the page never draws a site twice. The
/// icons follow once more when this PC had to ask a site, which never holds up the page or the
/// line, and none of them is still being read then, whether or not the asking took. Asking stops
/// when the window goes or asks for the page again.
pub(super) struct OpenSkills {
    out: mpsc::UnboundedSender<String>,
    asking: JoinSet<()>,
}

impl OpenSkills {
    pub(super) fn new(out: mpsc::UnboundedSender<String>) -> Self {
        Self {
            out,
            asking: JoinSet::new(),
        }
    }

    pub(super) async fn open(&mut self, keeping: &Arc<dyn Keeping>) {
        self.asking = JoinSet::new();
        let icons = worked(keeping, |keeping| keeping.skill_icons())
            .await
            .unwrap_or_default();
        let waiting = icons.iter().any(|icon| icon.reading);
        say_icons(&self.out, icons);
        answer(keeping, Asked::Skills, &self.out).await;
        if waiting {
            let (keeping, out) = (Arc::clone(keeping), self.out.clone());
            self.asking.spawn(async move {
                let read = worked(&keeping, |keeping| {
                    keeping.read_skill_icons();
                    keeping.skill_icons()
                });
                if let Some(mut icons) = read.await {
                    for icon in &mut icons {
                        icon.reading = false;
                    }
                    say_icons(&out, icons);
                }
            });
        }
    }
}

fn say_icons(out: &mpsc::UnboundedSender<String>, icons: Vec<SiteIcon>) {
    if !icons.is_empty()
        && let Ok(line) = serde_json::to_string(&ToWindow::SiteIcons { icons })
    {
        let _ = out.send(line);
    }
}

async fn follow(
    keeping: Arc<dyn Keeping>,
    turn: Arc<Mutex<()>>,
    out: mpsc::UnboundedSender<String>,
    mut sent: SettingsPage,
) {
    let part = sent.part;
    loop {
        let more = worked(&keeping, move |keeping| keeping.settle(part))
            .await
            .unwrap_or(false);
        let _turn = turn.lock().await;
        let Some(mut page) = worked(&keeping, move |keeping| keeping.settings(part)).await else {
            return;
        };
        if page.note.is_some() || page.rows != sent.rows || page.title != sent.title {
            page.late = true;
            send(&out, &page);
            sent = page;
        }
        if !more {
            return;
        }
    }
}

fn send(out: &mpsc::UnboundedSender<String>, page: &SettingsPage) {
    if let Ok(line) = serde_json::to_string(&ToWindow::SettingsShown { page: page.clone() }) {
        let _ = out.send(line);
    }
}

async fn worked<T: Send + 'static>(
    keeping: &Arc<dyn Keeping>,
    work: impl FnOnce(&dyn Keeping) -> T + Send + 'static,
) -> Option<T> {
    let keeping = Arc::clone(keeping);
    tokio::task::spawn_blocking(move || work(keeping.as_ref()))
        .await
        .ok()
}

/// Answers `asked` on `out`, reading or changing this PC's files off the line's task.
pub(super) async fn answer(
    keeping: &Arc<dyn Keeping>,
    asked: Asked,
    out: &mpsc::UnboundedSender<String>,
) {
    let keeping = Arc::clone(keeping);
    let said = tokio::task::spawn_blocking(move || match asked {
        Asked::Glance => ToWindow::Glanced {
            glance: keeping.glance(),
        },
        Asked::Routines => ToWindow::RoutinesListed {
            list: keeping.routines(),
        },
        Asked::Turn { id, on } => ToWindow::RoutinesListed {
            list: keeping.turn_routine(&id, on),
        },
        Asked::Remove { id } => ToWindow::RoutinesListed {
            list: keeping.remove_routine(&id),
        },
        Asked::Skills => ToWindow::SkillsListed {
            list: keeping.skills(),
        },
        Asked::Skill { name } => ToWindow::SkillShown {
            skill: keeping.skill(&name),
            name,
        },
        Asked::RemoveSkill { name, base } => ToWindow::SkillsListed {
            list: keeping.remove_skill(&name, &base),
        },
        Asked::Memory { query } => ToWindow::MemoryListed {
            list: keeping.memory(&query),
        },
        Asked::Fact { id } => ToWindow::FactShown {
            fact: keeping.fact(&id),
            id,
        },
        Asked::Usage { span } => ToWindow::UsageShown {
            usage: Box::new(keeping.usage(span)),
        },
        Asked::Past { id, toward } => ToWindow::PastShown {
            run: keeping.past(&id, toward),
            id,
            toward,
        },
    })
    .await;
    if let Ok(said) = said
        && let Ok(line) = serde_json::to_string(&said)
    {
        let _ = out.send(line);
    }
}
