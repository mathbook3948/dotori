//! What this PC keeps, as a window on another device, such as a phone, sees it: the drawer's
//! lists, the routines page, the skills page, the memory page, the usage page and the settings. Such a window cannot read this PC's files, so this PC reads and
//! changes them for it and words what it shows the way its own windows draw it.

use std::sync::Arc;

use dotori_link::window::FactPage;
use dotori_link::window::Glance;
use dotori_link::window::MemoryList;
use dotori_link::window::RoutineList;
use dotori_link::window::SettingsPage;
use dotori_link::window::SettingsPart;
use dotori_link::window::SkillList;
use dotori_link::window::SkillPage;
use dotori_link::window::ToWindow;
use dotori_link::window::UsageReport;
use dotori_link::window::UsageSpan;
use tokio::sync::mpsc;

/// Reads and changes what this PC keeps for a window on another device.
pub trait Keeping: Send + Sync + 'static {
    /// What the drawer lists now.
    fn glance(&self) -> Glance;
    /// The routines page now.
    fn routines(&self) -> RoutineList;
    /// Turns the routine `id` on or off, then the page, saying why when that did not take.
    fn turn_routine(&self, id: &str, on: bool) -> RoutineList;
    /// Removes the routine `id`, then the page, saying why when that did not take.
    fn remove_routine(&self, id: &str) -> RoutineList;
    /// The skills page now.
    fn skills(&self) -> SkillList;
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
    /// whether a newer dotori is out, and says whether the part reads differently since. Blocks
    /// while it asks.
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
    Settings {
        part: SettingsPart,
    },
    Set {
        part: SettingsPart,
        row: String,
        value: String,
        was: Option<String>,
    },
}

/// Answers the settings part `part` on `out` with what this PC knows now, and once more when
/// what it has to ask elsewhere came back different, so a slow server never holds up the page or
/// the line.
pub(super) async fn answer_settings(
    keeping: &Arc<dyn Keeping>,
    part: SettingsPart,
    out: &mpsc::UnboundedSender<String>,
) {
    answer(keeping, Asked::Settings { part }, out).await;
    let (keeping, out) = (Arc::clone(keeping), out.clone());
    tokio::spawn(async move {
        let asking = Arc::clone(&keeping);
        let settled = tokio::task::spawn_blocking(move || asking.settle(part)).await;
        if settled.unwrap_or(false) {
            answer(&keeping, Asked::Settings { part }, &out).await;
        }
    });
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
        Asked::Settings { part } => ToWindow::SettingsShown {
            page: keeping.settings(part),
        },
        Asked::Set {
            part,
            row,
            value,
            was,
        } => ToWindow::SettingsShown {
            page: keeping.set_setting(part, &row, &value, was.as_deref()),
        },
    })
    .await;
    if let Ok(said) = said
        && let Ok(line) = serde_json::to_string(&said)
    {
        let _ = out.send(line);
    }
}
