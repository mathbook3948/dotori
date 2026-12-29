//! What the windows ask of the daemon: filled forms, retries and decisions on cards.

use std::sync::Arc;

use dotori_connectors::channel::app::Decision;
use dotori_connectors::channel::app::Filled;
use tokio::sync::mpsc;
use tokio::sync::watch;

use crate::confirm;
use crate::confirm::Asking;
use crate::confirm::Outcome;
use crate::forms;
use crate::forms::Forms;
use crate::main_session::Linked;
use crate::main_session::MAIN_JOB;
use crate::main_session::Route;

/// Hands each form the owner filled in, in a window here or passed on from another PC, to the
/// form waiting for it. One filled in while no main session takes it waits for the next.
pub(super) async fn fill_forms(
    mut typed: mpsc::UnboundedReceiver<(Filled, bool)>,
    asking: Arc<Asking>,
    forms: Arc<Forms>,
    linked: Option<Linked>,
) {
    let mut takes = Early::new(Takes::new(&asking, linked.as_ref()));
    while let Some(ready) = takes.next(&mut typed, linked.as_ref()).await {
        for (filled, passed_on) in ready {
            let (asking, forms) = (Arc::clone(&asking), Arc::clone(&forms));
            let linked = linked.clone();
            tokio::spawn(async move {
                forms::filled(&asking, &forms, linked.as_ref(), filled, passed_on).await;
            });
        }
    }
}

struct Early<T> {
    takes: Takes,
    waiting: Vec<T>,
}

impl<T> Early<T> {
    fn new(takes: Takes) -> Self {
        Self {
            takes,
            waiting: Vec::new(),
        }
    }

    async fn next(
        &mut self,
        answers: &mut mpsc::UnboundedReceiver<T>,
        linked: Option<&Linked>,
    ) -> Option<Vec<T>> {
        tokio::select! {
            answer = answers.recv() => self.waiting.push(answer?),
            () = self.takes.changed() => {}
        }
        Some(if self.takes.now(linked) {
            std::mem::take(&mut self.waiting)
        } else {
            Vec::new()
        })
    }
}

struct Takes {
    here: watch::Receiver<bool>,
    main: Option<watch::Receiver<Option<String>>>,
}

impl Takes {
    fn new(asking: &Asking, linked: Option<&Linked>) -> Self {
        Self {
            here: asking.ready(),
            main: linked.and_then(|linked| linked.keeper.watch(MAIN_JOB)),
        }
    }

    fn now(&self, linked: Option<&Linked>) -> bool {
        match linked {
            Some(linked) if !linked.runs_main() => {
                linked.main_pc().is_some_and(|main| main != linked.own)
            }
            _ => *self.here.borrow(),
        }
    }

    async fn changed(&mut self) {
        let moved = async {
            let changed = match &mut self.main {
                Some(main) => main.changed().await.is_ok(),
                None => false,
            };
            if !changed {
                std::future::pending::<()>().await;
            }
        };
        let here = async {
            if self.here.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        tokio::select! {
            () = moved => {}
            () = here => {}
        }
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

/// Passes each form filled in in a window on to be taken.
pub(super) async fn pass_fills(
    mut typed: mpsc::UnboundedReceiver<Filled>,
    fill_tx: mpsc::UnboundedSender<(Filled, bool)>,
) {
    while let Some(filled) = typed.recv().await {
        if fill_tx.send((filled, false)).is_err() {
            return;
        }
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

/// Decides each decision, from a window or passed on from another PC, in a task of its own. One
/// made while no main session takes it waits for the next.
pub(super) async fn decide(
    mut decisions: mpsc::UnboundedReceiver<(Decision, bool)>,
    asking: Arc<Asking>,
    outcomes: mpsc::UnboundedSender<Outcome>,
    linked: Option<Linked>,
) {
    let mut takes = Early::new(Takes::new(&asking, linked.as_ref()));
    while let Some(ready) = takes.next(&mut decisions, linked.as_ref()).await {
        for (decision, passed_on) in ready {
            let asking = Arc::clone(&asking);
            let outcomes = outcomes.clone();
            let linked = linked.clone();
            tokio::spawn(async move {
                confirm::decided(&asking, &outcomes, linked.as_ref(), decision, passed_on).await;
            });
        }
    }
}
