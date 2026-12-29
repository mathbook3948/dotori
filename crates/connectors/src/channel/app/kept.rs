//! What this PC keeps, as a window on another device, such as a phone, sees it: the drawer's
//! lists, the routines page, the skills page, the memory page, the usage page and the settings. Such a window cannot read this PC's files, so this PC reads and
//! changes them for it and words what it shows the way its own windows draw it.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use dotori_link::window::AskedPage;
use dotori_link::window::ConnectorList;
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
use dotori_link::window::VaultList;
use dotori_secret::Secret;
use tokio::sync::Mutex;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

/// Input for adding an MCP connector from a window on another device.
#[derive(Clone, Debug)]
pub struct AddConnector {
    pub preset: Option<String>,
    pub name: String,
    pub by_program: bool,
    pub address: String,
    pub program: String,
    pub args: String,
    pub token: Secret<String>,
    pub ask: String,
}

/// Input for editing an MCP connector from a window on another device.
#[derive(Clone, Debug)]
pub struct ChangeConnector {
    pub was: String,
    pub name: String,
    pub by_program: bool,
    pub address: String,
    pub program: String,
    pub args: String,
    pub token: Secret<String>,
    pub client_id: String,
    pub client_secret: Secret<String>,
    pub ask: String,
}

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
    /// The vault page now.
    fn vault(&self) -> VaultList;
    /// The icon of each linked site in the vault, as this PC keeps it now, without asking
    /// anything.
    fn vault_icons(&self) -> Vec<SiteIcon>;
    /// Asks the linked sites in the vault that this PC keeps no icon of for their icons.
    /// Blocks while it asks.
    fn read_vault_icons(&self);
    /// Changes a named secret in the vault, then the page, saying why when that did not take.
    fn change_secret(&self, name: &str, hosts: &[String], value: &Secret<String>) -> VaultList;
    /// Removes a named secret from the vault, then the page, saying why when that did not take.
    fn forget_secret(&self, name: &str) -> VaultList;
    /// Changes a linked site account in the vault, then the page, saying why when that did not
    /// take.
    fn change_site(
        &self,
        name: &str,
        site: &str,
        id: &str,
        password: &Secret<String>,
        trusted: bool,
    ) -> VaultList;
    /// Unlinks a site account from the vault, then the page, saying why when that did not take.
    fn unlink_site(&self, name: &str) -> VaultList;
    /// The connectors page now.
    fn connectors(&self) -> ConnectorList;
    /// The icon of each connector on the connectors page, as this PC keeps it now, without asking
    /// anything.
    fn connector_icons(&self) -> Vec<SiteIcon>;
    /// Asks the connectors that this PC keeps no icon of for their icons. Blocks while it asks.
    fn read_connector_icons(&self);
    /// Adds an MCP connector, then the page, saying why when that did not take.
    fn add_connector(&self, input: &AddConnector) -> ConnectorList;
    /// Changes an MCP connector, then the page, saying why when that did not take.
    fn change_connector(&self, input: &ChangeConnector) -> ConnectorList;
    /// Removes an MCP connector, then the page, saying why when that did not take.
    fn remove_connector(&self, name: &str) -> ConnectorList;
    /// Changes a script connector's ask policy, then the page, saying why when that did not take.
    fn set_script_connector_ask(&self, name: &str, ask: &str) -> ConnectorList;
    /// Removes a script connector, then the page, saying why when that did not take.
    fn remove_script_connector(&self, name: &str) -> ConnectorList;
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
    Turn {
        id: String,
        on: bool,
    },
    Remove {
        id: String,
    },
    Skills,
    Skill {
        name: String,
    },
    RemoveSkill {
        name: String,
        base: String,
    },
    Memory {
        query: String,
    },
    Fact {
        id: String,
    },
    Usage {
        span: UsageSpan,
    },
    Past {
        id: String,
        toward: Toward,
    },
    Vault,
    ChangeSecret {
        name: String,
        hosts: Vec<String>,
        value: Secret<String>,
    },
    ForgetSecret {
        name: String,
    },
    ChangeSite {
        name: String,
        site: String,
        id: String,
        password: Secret<String>,
        trusted: bool,
    },
    UnlinkSite {
        name: String,
    },
    Connectors,
    AddConnector(AddConnector),
    ChangeConnector(ChangeConnector),
    RemoveConnector {
        name: String,
    },
    SetScriptConnectorAsk {
        name: String,
        ask: String,
    },
    RemoveScriptConnector {
        name: String,
    },
}

impl Asked {
    fn page(&self) -> Option<AskedPage> {
        match self {
            Self::Vault
            | Self::ChangeSecret { .. }
            | Self::ForgetSecret { .. }
            | Self::ChangeSite { .. }
            | Self::UnlinkSite { .. } => Some(AskedPage::Vault),
            Self::Connectors
            | Self::AddConnector(_)
            | Self::ChangeConnector(_)
            | Self::RemoveConnector { .. }
            | Self::SetScriptConnectorAsk { .. }
            | Self::RemoveScriptConnector { .. } => Some(AskedPage::Connectors),
            Self::Glance
            | Self::Routines
            | Self::Turn { .. }
            | Self::Remove { .. }
            | Self::Skills
            | Self::Skill { .. }
            | Self::RemoveSkill { .. }
            | Self::Memory { .. }
            | Self::Fact { .. }
            | Self::Usage { .. }
            | Self::Past { .. } => None,
        }
    }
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
            match &sent {
                Some(page) => send(&self.out, page),
                None => unanswered(&self.out, AskedPage::Settings { part }),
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
        open_with_icons(
            &mut self.asking,
            &self.out,
            keeping,
            Asked::Skills,
            Keeping::skill_icons,
            Keeping::read_skill_icons,
        )
        .await;
    }
}

/// The vault page one window on another device has open, with the same cached-then-fetched site
/// icon delivery as [`OpenSkills`].
pub(super) struct OpenVault {
    out: mpsc::UnboundedSender<String>,
    asking: JoinSet<()>,
}

impl OpenVault {
    pub(super) fn new(out: mpsc::UnboundedSender<String>) -> Self {
        Self {
            out,
            asking: JoinSet::new(),
        }
    }

    pub(super) async fn open(&mut self, keeping: &Arc<dyn Keeping>) {
        open_with_icons(
            &mut self.asking,
            &self.out,
            keeping,
            Asked::Vault,
            Keeping::vault_icons,
            Keeping::read_vault_icons,
        )
        .await;
    }
}

/// The connectors page one window on another device has open, with the same cached-then-fetched
/// icon delivery as [`OpenSkills`].
pub(super) struct OpenConnectors {
    out: mpsc::UnboundedSender<String>,
    asking: JoinSet<()>,
}

impl OpenConnectors {
    pub(super) fn new(out: mpsc::UnboundedSender<String>) -> Self {
        Self {
            out,
            asking: JoinSet::new(),
        }
    }

    pub(super) async fn open(&mut self, keeping: &Arc<dyn Keeping>) {
        open_with_icons(
            &mut self.asking,
            &self.out,
            keeping,
            Asked::Connectors,
            Keeping::connector_icons,
            Keeping::read_connector_icons,
        )
        .await;
    }
}

async fn open_with_icons(
    asking: &mut JoinSet<()>,
    out: &mpsc::UnboundedSender<String>,
    keeping: &Arc<dyn Keeping>,
    asked: Asked,
    current: fn(&dyn Keeping) -> Vec<SiteIcon>,
    read: fn(&dyn Keeping),
) {
    *asking = JoinSet::new();
    let icons = worked(keeping, current).await.unwrap_or_default();
    let waiting = icons.iter().any(|icon| icon.reading);
    say_icons(out, icons);
    answer(keeping, asked, out).await;
    if waiting {
        let (keeping, out) = (Arc::clone(keeping), out.clone());
        asking.spawn(async move {
            let fetched = worked(&keeping, move |keeping| {
                read(keeping);
                current(keeping)
            });
            if let Some(mut icons) = fetched.await {
                for icon in &mut icons {
                    icon.reading = false;
                }
                say_icons(&out, icons);
            }
        });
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

fn unanswered(out: &mpsc::UnboundedSender<String>, page: AskedPage) {
    if let Ok(line) = serde_json::to_string(&ToWindow::Unanswered { page }) {
        let _ = out.send(line);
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
    let page = asked.page();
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
        Asked::Vault => ToWindow::VaultListed {
            list: keeping.vault(),
        },
        Asked::ChangeSecret { name, hosts, value } => ToWindow::VaultListed {
            list: keeping.change_secret(&name, &hosts, &value),
        },
        Asked::ForgetSecret { name } => ToWindow::VaultListed {
            list: keeping.forget_secret(&name),
        },
        Asked::ChangeSite {
            name,
            site,
            id,
            password,
            trusted,
        } => ToWindow::VaultListed {
            list: keeping.change_site(&name, &site, &id, &password, trusted),
        },
        Asked::UnlinkSite { name } => ToWindow::VaultListed {
            list: keeping.unlink_site(&name),
        },
        Asked::Connectors => ToWindow::ConnectorsListed {
            list: keeping.connectors(),
        },
        Asked::AddConnector(input) => ToWindow::ConnectorsListed {
            list: keeping.add_connector(&input),
        },
        Asked::ChangeConnector(input) => ToWindow::ConnectorsListed {
            list: keeping.change_connector(&input),
        },
        Asked::RemoveConnector { name } => ToWindow::ConnectorsListed {
            list: keeping.remove_connector(&name),
        },
        Asked::SetScriptConnectorAsk { name, ask } => ToWindow::ConnectorsListed {
            list: keeping.set_script_connector_ask(&name, &ask),
        },
        Asked::RemoveScriptConnector { name } => ToWindow::ConnectorsListed {
            list: keeping.remove_script_connector(&name),
        },
    })
    .await;
    match said {
        Ok(said) => {
            if let Ok(line) = serde_json::to_string(&said) {
                let _ = out.send(line);
            }
        }
        Err(_) => {
            if let Some(page) = page {
                unanswered(out, page);
            }
        }
    }
}
