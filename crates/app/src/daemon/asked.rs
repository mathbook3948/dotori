//! What the windows ask of the daemon: filled forms, retries and decisions on cards.

use std::sync::Arc;

use dotori_connectors::channel::app::Decision;
use dotori_connectors::channel::app::Filled;
use tokio::sync::mpsc;

use crate::confirm;
use crate::confirm::Asking;
use crate::confirm::Outcome;
use crate::forms;
use crate::forms::Forms;
use crate::main_session::Linked;
use crate::main_session::Route;

/// Hands each form the owner filled in a window to the form waiting for it.
pub(super) async fn fill_forms(
    mut typed: mpsc::UnboundedReceiver<Filled>,
    forms: Arc<Forms>,
    linked: Option<Linked>,
) {
    while let Some(filled) = typed.recv().await {
        forms::filled(&forms, linked.as_ref(), filled);
    }
}

/// Retries the last turn of the requested topic each time a window asks.
pub(super) async fn retry_when_asked(
    mut asked: mpsc::UnboundedReceiver<Option<String>>,
    route: Arc<Route>,
) {
    while let Some(topic) = asked.recv().await {
        route.retry(topic).await;
    }
}

/// Passes each decision clicked in a window on to be decided.
pub(super) async fn pass_clicks(
    mut clicked: mpsc::UnboundedReceiver<Decision>,
    decide_tx: mpsc::UnboundedSender<(Decision, bool)>,
) {
    while let Some(decision) = clicked.recv().await {
        if decide_tx.send((decision, false)).is_err() {
            return;
        }
    }
}

/// Decides each decision, from a window or passed on from another PC, in a task of its own.
pub(super) async fn decide(
    mut decisions: mpsc::UnboundedReceiver<(Decision, bool)>,
    asking: Arc<Asking>,
    outcomes: mpsc::UnboundedSender<Outcome>,
    linked: Option<Linked>,
) {
    while let Some((decision, passed_on)) = decisions.recv().await {
        let asking = Arc::clone(&asking);
        let outcomes = outcomes.clone();
        let linked = linked.clone();
        tokio::spawn(async move {
            confirm::decided(&asking, &outcomes, linked.as_ref(), decision, passed_on).await;
        });
    }
}
