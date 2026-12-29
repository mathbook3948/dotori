//! Following who holds a job among the linked PCs: the main session and the shared browser.

use std::sync::Arc;

use dotori_connectors::channel::app::Answerer;
use dotori_connectors::channel::app::AppChannel;
use dotori_core::clock::now_ms;
use tokio::sync::watch;

use crate::main_session;
use crate::main_session::Linked;
use crate::main_session::Route;
use crate::pc_store::Moved;
use crate::pc_store::Mover;
use crate::pc_store::PcStore;

use super::BROWSER_JOB;
use super::write_job;

/// Writes down whether this PC holds the shared browser, each time that changes.
pub(super) async fn write_browser_holder(linked: Linked, jobs: PcStore) {
    let Some(mut holder) = linked.keeper.watch(BROWSER_JOB) else {
        return;
    };
    loop {
        let holds = holder.borrow_and_update().as_deref() == Some(linked.own.as_str());
        write_job(&jobs, BROWSER_JOB, holds);
        if holder.changed().await.is_err() {
            return;
        }
    }
}

/// Writes down each change of who holds a job among the linked PCs, with why the job left its
/// holder as this PC saw it.
pub(super) async fn write_moves(linked: Linked, jobs: PcStore) {
    let Some(mut moves) = linked.keeper.moves() else {
        return;
    };
    while let Some(moved) = moves.recv().await {
        let mover = |key: Option<String>| {
            key.map(|public_key| Mover {
                name: linked.hub.name_of(&public_key),
                public_key,
            })
        };
        let moved = Moved {
            job: moved.job,
            at_ms: now_ms(),
            was: mover(moved.from),
            now: mover(moved.to),
            why: moved.why.map(|why| why.word().to_owned()),
        };
        if let Err(error) = jobs.keep_move(&moved) {
            eprintln!(
                "dotori: a move of the {} job was not written down: {error}",
                moved.job
            );
        }
    }
}

/// Tells the windows whether this PC answers, each time the main session moves.
pub(super) async fn follow_main(
    linked: Linked,
    mut holder: watch::Receiver<Option<String>>,
    route: Arc<Route>,
    app: Arc<AppChannel>,
) {
    loop {
        let answerer = holder.borrow_and_update().clone();
        let answering = answerer.as_deref() == Some(linked.own.as_str());
        app.answering(answering);
        if answering {
            app.show_own_lines();
        }
        app.answerer_changed(match answerer {
            None => Answerer::Nobody,
            Some(_) if answering => Answerer::Here,
            Some(answerer) => Answerer::Pc(answerer),
        });
        main_session::ask_backlog(&linked, &app);
        if holder.changed().await.is_err() {
            return;
        }
        let flushing = Arc::clone(&route);
        tokio::spawn(async move { flushing.flush().await });
    }
}

/// Tells the windows which PC holds the shared browser, each time that changes.
pub(super) async fn show_browser_holder(
    linked: Linked,
    mut holder: Option<watch::Receiver<Option<String>>>,
    app: Arc<AppChannel>,
) {
    while let Some(holder) = holder.as_mut() {
        if holder.changed().await.is_err() {
            return;
        }
        let now = holder.borrow_and_update().clone();
        let key = now.unwrap_or_else(|| linked.own.clone());
        app.browser_at(linked.hub.name_of(&key), key == linked.own);
    }
}
