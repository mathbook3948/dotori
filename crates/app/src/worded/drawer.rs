//! What the drawer lists, the pages it opens, and the settings a phone may change, read for this
//! PC's windows and worded for those on other devices.

use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use dotori_connectors::channel::app::AddConnector;
use dotori_connectors::channel::app::ChangeConnector;
use dotori_connectors::channel::app::Keeping;
use dotori_core::clock::now_ms;
use dotori_link::window::ConnectorList;
use dotori_link::window::FactPage;
use dotori_link::window::Finds;
use dotori_link::window::Glance;
use dotori_link::window::Glimpse;
use dotori_link::window::LoginStep;
use dotori_link::window::MemoryList;
use dotori_link::window::PastRun;
use dotori_link::window::RoutineList;
use dotori_link::window::SettingsPage;
use dotori_link::window::SettingsPart;
use dotori_link::window::SiteIcon;
use dotori_link::window::SkillList;
use dotori_link::window::SkillPage;
use dotori_link::window::Toward;
use dotori_link::window::UsageReport;
use dotori_link::window::UsageSpan;
use dotori_link::window::VaultList;
use dotori_memory::Memory;
use dotori_secret::Secret;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::civil::DateTime;

use crate::routines::Routines;
use crate::settings::pages::Pages;
use crate::site_icons;
use crate::site_icons::Source;
use crate::skills::Skills;
use crate::usage::Usage;
use crate::when::near_day;

use super::connector_logins::Logins;
use super::connectors;
use super::found;
use super::memory;
use super::routines;
use super::routines::coming_at;
use super::routines::next_at;
use super::skills;
use super::usage;
use super::vault;

const LISTED: usize = 3;
const FACTS: usize = 2;
const SKILLS: usize = 3;

/// Cache folders for site icons (skills/vault) and connector icons, kept separate so unused-icon
/// pruning on one never deletes icons from the other.
pub(crate) struct IconFolders {
    pub(crate) sites: PathBuf,
    pub(crate) connectors: PathBuf,
}

/// A routine as the drawer lists it: the file stem it is kept under, its name and when it runs
/// next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Coming {
    pub(crate) stem: String,
    pub(crate) name: String,
    pub(crate) at: DateTime,
}

/// A fact as the drawer lists it: its id, its text on one line and the day it was learned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Learned {
    pub(crate) id: String,
    pub(crate) text: String,
    pub(crate) on: Date,
}

/// What the routines and the memory hold, as the drawer lists it, read on `today`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Held {
    pub(crate) today: Date,
    pub(crate) routines: Vec<Coming>,
    pub(crate) remembered: Vec<Learned>,
    /// The skills that changed last, newest first.
    pub(crate) skills: Vec<Changed>,
}

/// A skill as the drawer lists it: its name and the day it last changed, when that is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Changed {
    pub(crate) name: String,
    pub(crate) on: Option<Date>,
}

/// Reads what the drawer lists. It holds the memory it reads, so a read only asks it.
#[derive(Clone)]
pub(crate) struct Keeper {
    routines: Arc<Routines>,
    memory: Arc<Memory>,
    skills: Arc<Skills>,
    usage: Arc<Usage>,
    pages: Pages,
    icons: PathBuf,
    connector_icons: PathBuf,
    logins: Logins,
    read_icons: fn(&Path, &[Source]) -> bool,
    record: PathBuf,
    topics: Option<Arc<crate::topics::Topics>>,
}

impl Keeper {
    fn with_login(&self, mut list: ConnectorList) -> ConnectorList {
        self.logins.show_in(&mut list);
        list
    }

    pub(crate) fn new(
        routines: Arc<Routines>,
        memory: Arc<Memory>,
        skills: Arc<Skills>,
        usage: Arc<Usage>,
        pages: Pages,
        icons: IconFolders,
        record: PathBuf,
    ) -> Self {
        Self {
            logins: Logins::new(&pages),
            routines,
            memory,
            skills,
            usage,
            pages,
            icons: icons.sites,
            connector_icons: icons.connectors,
            read_icons: site_icons::refresh,
            record,
            topics: None,
        }
    }

    /// The sign-ins to connectors that windows on other devices take the owner through.
    pub(crate) fn logins(&self) -> Logins {
        self.logins.clone()
    }

    pub(crate) fn with_topics(mut self, topics: Arc<crate::topics::Topics>) -> Self {
        self.topics = Some(topics);
        self
    }

    fn topic_names(&self) -> std::collections::HashMap<String, String> {
        self.topics
            .as_ref()
            .and_then(|topics| topics.all().ok())
            .unwrap_or_default()
            .into_iter()
            .map(|topic| (topic.id, topic.name))
            .collect()
    }

    /// What the drawer lists, worded for a window on another device.
    pub(crate) fn glance(&self) -> Glance {
        worded(&self.read())
    }

    /// The next routines, soonest first, and the newest facts. What cannot be read is left out.
    pub(crate) fn read(&self) -> Held {
        let zone = self.routines.zone();
        let now = Timestamp::now();
        let mut routines: Vec<Coming> = self
            .routines
            .list()
            .unwrap_or_default()
            .routines
            .iter()
            .filter_map(|routine| {
                Some(Coming {
                    stem: routine.stem.clone(),
                    name: routine.meta.name.clone(),
                    at: next_at(routine, &zone, now)?,
                })
            })
            .collect();
        routines.sort_by_key(|coming| coming.at);
        routines.truncate(LISTED);
        let remembered = self
            .memory
            .latest_holding_facts(FACTS as u64)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|fact| {
                Some(Learned {
                    id: fact.id.clone(),
                    text: fact.text.split_whitespace().collect::<Vec<_>>().join(" "),
                    on: Timestamp::from_millisecond(fact.created_ms)
                        .ok()?
                        .to_zoned_datetime(zone.clone())
                        .date(),
                })
            })
            .collect();
        let changed = self.skills.changed_ms().unwrap_or_default();
        let mut found = dotori_mcp::skills::list(self.skills.folder()).skills;
        found.sort_by_key(|skill| {
            (
                std::cmp::Reverse(changed.get(&skill.name).copied().unwrap_or(0)),
                skill.name.clone(),
            )
        });
        let day = |ms: i64| {
            Some(
                Timestamp::from_millisecond(ms)
                    .ok()?
                    .to_zoned_datetime(zone.clone())
                    .date(),
            )
        };
        let skills = found
            .iter()
            .take(SKILLS)
            .map(|skill| Changed {
                name: skill.name.clone(),
                on: changed
                    .get(&skill.name)
                    .copied()
                    .filter(|ms| *ms > 0)
                    .and_then(day),
            })
            .collect();
        Held {
            today: now.to_zoned_datetime(zone.clone()).date(),
            routines,
            remembered,
            skills,
        }
    }
}

impl Keeping for Keeper {
    fn glance(&self) -> Glance {
        Keeper::glance(self)
    }

    fn find(&self, query: &str, before: Option<&str>, wanted: &AtomicBool) -> Finds {
        let topics = self.topic_names();
        found::found(
            &self.record,
            &self.routines.zone(),
            query,
            before,
            wanted,
            &topics,
        )
    }

    fn past(&self, id: &str, toward: Toward) -> PastRun {
        found::shown(&self.record, id, toward)
    }

    fn routines(&self) -> RoutineList {
        routines::listed(&self.routines, None)
    }

    fn turn_routine(&self, id: &str, on: bool) -> RoutineList {
        let failed = self.routines.set_enabled(id, on, now_ms()).err();
        routines::listed(&self.routines, failed)
    }

    fn remove_routine(&self, id: &str) -> RoutineList {
        let failed = self.routines.remove_key(id, now_ms()).err();
        routines::listed(&self.routines, failed)
    }

    fn skills(&self) -> SkillList {
        skills::listed(self.skills.folder(), None)
    }

    fn skill_icons(&self) -> Vec<SiteIcon> {
        skills::icons(self.skills.folder(), &self.icons)
    }

    fn read_skill_icons(&self) {
        let wanted: Vec<Source> = skills::origins(&dotori_mcp::skills::list(self.skills.folder()))
            .into_iter()
            .map(Source::Site)
            .collect();
        (self.read_icons)(&self.icons, &wanted);
    }

    fn skill(&self, name: &str) -> Option<SkillPage> {
        skills::shown(self.skills.folder(), name)
    }

    fn remove_skill(&self, name: &str, base: &str) -> SkillList {
        let failed = self
            .skills
            .drop_skill(name, base, now_ms())
            .err()
            .map(|refusal| skills::not_removed(&refusal));
        skills::listed(self.skills.folder(), failed)
    }

    fn change_skill(&self, name: &str, base: &str, body: &str) -> Result<(), String> {
        skills::change(&self.skills, self.pages.vault(), name, base, body)
    }

    fn memory(&self, query: &str) -> MemoryList {
        memory::listed(&self.memory, query)
    }

    fn fact(&self, id: &str) -> Option<FactPage> {
        memory::shown(&self.memory, id)
    }

    fn usage(&self, span: UsageSpan) -> UsageReport {
        usage::shown(&self.usage, &self.routines.zone(), span)
    }

    fn settings(&self, part: SettingsPart) -> SettingsPage {
        self.pages.page(part)
    }

    fn settle(&self, part: SettingsPart) -> bool {
        self.pages.settle(part)
    }

    fn set_setting(
        &self,
        part: SettingsPart,
        row: &str,
        value: &str,
        was: Option<&str>,
    ) -> SettingsPage {
        self.pages.set(part, row, value, was)
    }

    fn vault(&self) -> VaultList {
        vault::listed(self.pages.vault(), None)
    }

    fn vault_icons(&self) -> Vec<SiteIcon> {
        vault::icons(self.pages.vault(), &self.icons)
    }

    fn read_vault_icons(&self) {
        let wanted: Vec<Source> = vault::origins(self.pages.vault())
            .into_iter()
            .map(Source::Site)
            .collect();
        (self.read_icons)(&self.icons, &wanted);
    }

    fn change_secret(
        &self,
        name: &str,
        hosts: &[String],
        id: Option<&str>,
        value: &Secret<String>,
    ) -> VaultList {
        vault::change_secret(self.pages.vault(), name, hosts, id, value)
    }

    fn forget_secret(&self, name: &str) -> VaultList {
        vault::forget_secret(self.pages.vault(), name)
    }

    fn change_site(
        &self,
        name: &str,
        site: &str,
        id: &str,
        password: &Secret<String>,
        trusted: bool,
    ) -> VaultList {
        vault::change_site(self.pages.vault(), name, site, id, password, trusted)
    }

    fn unlink_site(&self, name: &str) -> VaultList {
        vault::unlink_site(self.pages.vault(), name)
    }

    fn connectors(&self) -> ConnectorList {
        self.with_login(connectors::listed(
            self.pages.path(),
            self.pages.vault(),
            self.pages.store(),
            self.pages.script_connectors(),
            None,
        ))
    }

    fn connector_icons(&self) -> Vec<SiteIcon> {
        connectors::icons(self.pages.path(), self.pages.store(), &self.connector_icons)
    }

    fn read_connector_icons(&self) {
        let wanted = connectors::sources(self.pages.path(), self.pages.store());
        (self.read_icons)(&self.connector_icons, &wanted);
    }

    fn add_connector(&self, input: &AddConnector) -> ConnectorList {
        self.logins.leave();
        self.with_login(connectors::add_mcp(
            self.pages.path(),
            self.pages.vault(),
            self.pages.store(),
            self.pages.script_connectors(),
            &self.logins,
            input,
        ))
    }

    fn change_connector(&self, input: &ChangeConnector) -> ConnectorList {
        self.logins.leave();
        self.with_login(connectors::change_mcp(
            self.pages.path(),
            self.pages.vault(),
            self.pages.store(),
            self.pages.script_connectors(),
            &self.logins,
            input,
        ))
    }

    fn connector_login(&self, step: LoginStep) -> ConnectorList {
        self.logins.step(step);
        self.connectors()
    }

    fn connector_login_turn(&self, seen: Option<u64>) -> (u64, bool) {
        self.logins.turn(seen)
    }

    fn remove_connector(&self, name: &str) -> ConnectorList {
        self.logins.removed(name);
        self.with_login(connectors::remove_mcp(
            self.pages.path(),
            self.pages.vault(),
            self.pages.store(),
            self.pages.script_connectors(),
            name,
        ))
    }

    fn set_script_connector_ask(&self, name: &str, ask: &str) -> ConnectorList {
        self.with_login(connectors::set_script_ask(
            self.pages.path(),
            self.pages.vault(),
            self.pages.store(),
            self.pages.script_connectors(),
            name,
            ask,
        ))
    }

    fn remove_script_connector(&self, name: &str) -> ConnectorList {
        self.with_login(connectors::remove_script(
            self.pages.path(),
            self.pages.vault(),
            self.pages.store(),
            self.pages.script_connectors(),
            name,
        ))
    }
}

/// The drawer's rows as every window draws them, on this PC and on another device.
pub(crate) fn worded(held: &Held) -> Glance {
    let today = held.today;
    Glance {
        coming: held
            .routines
            .iter()
            .map(|coming| Glimpse {
                id: coming.stem.clone(),
                title: coming.name.clone(),
                under: Some(coming_at(coming.at, today)),
            })
            .collect(),
        learned: held
            .remembered
            .iter()
            .map(|learned| Glimpse {
                id: learned.id.clone(),
                title: learned.text.clone(),
                under: Some(near_day(learned.on, today)),
            })
            .collect(),
        changed: held
            .skills
            .iter()
            .map(|skill| Glimpse {
                id: skill.name.clone(),
                title: skill.name.clone(),
                under: skill.on.map(|on| near_day(on, today)),
            })
            .collect(),
    }
}

#[cfg(test)]
#[path = "drawer.test.rs"]
mod tests;
