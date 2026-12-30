//! Following who runs the main session among the linked PCs, and whose browser the windows show.

use std::sync::Arc;

use dotori_connectors::channel::app::Answerer;
use dotori_connectors::channel::app::AppChannel;
use dotori_core::clock::now_ms;
use tokio::sync::watch;

use crate::main_session;
use crate::main_session::Linked;
use crate::main_session::MAIN_JOB;
use crate::main_session::OLD_BROWSER_JOB;
use crate::main_session::Route;
use crate::pc_store::Moved;
use crate::pc_store::Mover;
use crate::pc_store::PcStore;
use crate::vault::REFRESH_JOB;

/// Tells the MCP server here whether this PC keeps the connector logins fresh, as the one that
/// runs the main session does, each time that changes.
pub(super) async fn write_refresher(linked: Option<Linked>, jobs: PcStore) {
    let write = |holds| {
        if let Err(error) = jobs.set_job(REFRESH_JOB, holds) {
            eprintln!("dotori: whether this PC refreshes the logins was not kept: {error}");
        }
    };
    let Some(linked) = linked else {
        write(true);
        return;
    };
    let (Some(mut main), Some(mut old)) = (
        linked.keeper.watch(MAIN_JOB),
        linked.keeper.watch(OLD_BROWSER_JOB),
    ) else {
        return;
    };
    loop {
        let runs_main = main.borrow_and_update().as_deref() == Some(linked.own.as_str());
        let old_refreshes = old.borrow_and_update().is_some();
        write(runs_main && !old_refreshes);
        let changed = tokio::select! {
            changed = main.changed() => changed,
            changed = old.changed() => changed,
        };
        if changed.is_err() {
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

/// Tells the windows which PC's browser they show, each time that changes.
pub(super) async fn tell_browser_shown(
    linked: Linked,
    mut shown: watch::Receiver<Option<String>>,
    app: Arc<AppChannel>,
) {
    while shown.changed().await.is_ok() {
        let now = shown.borrow_and_update().clone();
        let key = now.unwrap_or_else(|| linked.own.clone());
        app.browser_at(linked.hub.name_of(&key), key == linked.own);
    }
}

#[cfg(test)]
#[path = "jobs.test.rs"]
mod tests;
