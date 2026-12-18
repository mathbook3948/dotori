//! The pages a run drives, found by run, by DevTools target, or by session.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Instant;

use serde_json::Value;
use tokio::sync::Mutex;
use tokio::sync::watch;

use crate::Tab;

use super::TAB_IDLE;

/// One page of the browser that a run drives, with the windows it opened.
pub(crate) struct OpenTab {
    pub(super) tab: Tab,
    pub(super) target: String,
    pub(super) session: String,
    pub(super) frame: String,
    pub(super) world: Mutex<Option<i64>>,
    pub(super) marks: std::sync::Mutex<Marks>,
    pub(super) loader: watch::Sender<Option<String>>,
    pub(super) acting: Arc<Mutex<()>>,
    pub(super) popup: std::sync::Mutex<Option<(String, String)>>,
    pub(super) chooser: std::sync::Mutex<Option<Value>>,
    pub(super) shown: AtomicBool,
    pub(super) used: std::sync::Mutex<Instant>,
}

impl OpenTab {
    pub(super) fn new(tab: Tab, target: String, session: String, frame: String) -> Self {
        Self {
            tab,
            target,
            session,
            frame,
            world: Mutex::new(None),
            marks: std::sync::Mutex::default(),
            loader: watch::Sender::new(None),
            acting: Arc::new(Mutex::new(())),
            popup: std::sync::Mutex::new(None),
            chooser: std::sync::Mutex::new(None),
            shown: AtomicBool::new(false),
            used: std::sync::Mutex::new(Instant::now()),
        }
    }

    pub(super) fn touch(&self) {
        *self.used.lock().expect("unpoisoned") = Instant::now();
    }

    pub(super) fn session_shown(&self) -> String {
        self.popup
            .lock()
            .expect("unpoisoned")
            .as_ref()
            .map_or_else(|| self.session.clone(), |(_, session)| session.clone())
    }

    fn current(&self) -> Option<String> {
        self.loader.borrow().clone()
    }

    pub(super) fn mark_current(&self, mark: impl FnOnce(&mut Marks, String)) {
        if let Some(current) = self.current() {
            mark(&mut self.marks.lock().expect("unpoisoned"), current);
        }
    }

    pub(super) fn idle(&self) -> bool {
        self.tab != Tab::Main
            && !self.shown.load(Ordering::SeqCst)
            && self.used.lock().expect("unpoisoned").elapsed() > TAB_IDLE
            && self.acting.try_lock().is_ok()
    }
}

#[derive(Default)]
pub(super) struct Tabs {
    pub(super) found: std::sync::Mutex<Found>,
    pub(super) arrived: watch::Sender<HashMap<String, String>>,
}

#[derive(Default)]
pub(super) struct Found {
    pub(super) by_tab: HashMap<Tab, Arc<OpenTab>>,
    pub(super) by_target: HashMap<String, Arc<OpenTab>>,
    pub(super) by_session: HashMap<String, Arc<OpenTab>>,
}

impl Tabs {
    pub(super) fn of_session(&self, session: Option<&str>) -> Option<Arc<OpenTab>> {
        let found = self.found.lock().expect("unpoisoned");
        found.by_session.get(session?).cloned()
    }

    pub(super) fn left(&self, session: &str) {
        self.found
            .lock()
            .expect("unpoisoned")
            .by_session
            .remove(session);
    }

    pub(super) fn of_target(&self, target: &str) -> Option<Arc<OpenTab>> {
        self.found
            .lock()
            .expect("unpoisoned")
            .by_target
            .get(target)
            .cloned()
    }

    pub(super) fn of_tab(&self, tab: &Tab) -> Option<Arc<OpenTab>> {
        self.found
            .lock()
            .expect("unpoisoned")
            .by_tab
            .get(tab)
            .cloned()
    }

    pub(super) fn add(&self, open: &Arc<OpenTab>) {
        let mut found = self.found.lock().expect("unpoisoned");
        found.by_tab.insert(open.tab.clone(), Arc::clone(open));
        found
            .by_target
            .insert(open.target.clone(), Arc::clone(open));
        found
            .by_session
            .insert(open.session.clone(), Arc::clone(open));
    }

    pub(super) fn join(&self, open: &Arc<OpenTab>, target: &str, session: &str) {
        let mut found = self.found.lock().expect("unpoisoned");
        found.by_target.insert(target.to_owned(), Arc::clone(open));
        found
            .by_session
            .insert(session.to_owned(), Arc::clone(open));
    }

    pub(super) fn gone(&self, target: &str) -> Option<Arc<OpenTab>> {
        let mut found = self.found.lock().expect("unpoisoned");
        let open = found.by_target.remove(target)?;
        if open.target == target {
            found.by_tab.remove(&open.tab);
            found.by_target.retain(|_, each| !Arc::ptr_eq(each, &open));
            found.by_session.retain(|_, each| !Arc::ptr_eq(each, &open));
        }
        Some(open)
    }

    pub(super) fn all(&self) -> Vec<Arc<OpenTab>> {
        self.found
            .lock()
            .expect("unpoisoned")
            .by_tab
            .values()
            .cloned()
            .collect()
    }
}

#[derive(Default)]
pub(super) struct Marks {
    pub(super) touched: HashSet<String>,
    pub(super) sealed: HashSet<String>,
    pub(super) typed: HashMap<String, Vec<i64>>,
    pub(super) stopped: HashSet<String>,
}
