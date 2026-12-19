//! What this PC keeps, as a window on another device, such as a phone, sees it: the drawer's
//! lists and the routines page. Such a window cannot read this PC's files, so this PC reads and
//! changes them for it and words what it shows the way its own windows draw it.

use std::sync::Arc;

use dotori_link::window::Glance;
use dotori_link::window::RoutineList;
use dotori_link::window::ToWindow;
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
    })
    .await;
    if let Ok(said) = said
        && let Ok(line) = serde_json::to_string(&said)
    {
        let _ = out.send(line);
    }
}
