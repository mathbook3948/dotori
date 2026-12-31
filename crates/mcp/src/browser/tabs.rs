//! The pages a run drives, found by run, by DevTools target, or by session.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Instant;

use reqwest::Url;
use serde_json::Value;
use tokio::sync::Mutex;
use tokio::sync::watch;

use crate::Tab;
use crate::screen::Screen;

use super::TAB_IDLE;

/// One window of the browser: a tab's own page, or a window that page opened.
pub(crate) struct Window {
    pub(super) target: String,
    pub(super) session: String,
    pub(super) frame: String,
    pub(super) world: Mutex<Option<i64>>,
    pub(super) loader: watch::Sender<Option<String>>,
    /// Turns true once a window the page opened has closed.
    pub(super) gone: watch::Sender<bool>,
}

impl Window {
    pub(super) fn new(target: String, session: String, frame: String) -> Self {
        Self {
            target,
            session,
            frame,
            world: Mutex::new(None),
            loader: watch::Sender::new(None),
            gone: watch::Sender::new(false),
        }
    }

    /// Notes that the window shows the document `loader`, unless Chrome already told which one it
    /// shows, which may be newer.
    pub(super) fn starts_with(&self, loader: &str) {
        self.loader.send_if_modified(|now| {
            let unknown = now.is_none();
            if unknown {
                *now = Some(loader.to_owned());
            }
            unknown
        });
    }

    /// A window a page opened, whose main frame Chrome names after its target.
    pub(super) fn popup(target: String, session: String) -> Self {
        let frame = target.clone();
        Self::new(target, session, frame)
    }
}

const MOST_DIALOGS: usize = 8;

/// A dialog the page showed (alert, confirm, prompt, or a question before leaving) while nobody
/// held the browser, with how dotori answered it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Answered {
    pub(super) kind: String,
    /// Whether the model's code answered it, rather than dotori on its own.
    pub(super) by_code: bool,
    /// Where the dialog came from, such as "The page at https://shop.test".
    pub(super) site: String,
    pub(super) message: String,
    pub(super) accepted: bool,
}

const LONGEST_DIALOG_CHARS: usize = 1000;

impl Answered {
    /// The dialog `kind` that the frame at `url` showed with `message`, which is cut to
    /// [`LONGEST_DIALOG_CHARS`] so that the kept dialogs stay small.
    pub(super) fn new(kind: &str, url: &str, message: &str, accepted: bool) -> Self {
        let site = reqwest::Url::parse(url)
            .ok()
            .map(|url| url.origin().ascii_serialization())
            .filter(|origin| origin != "null")
            .map_or_else(
                || String::from("The page"),
                |origin| format!("The page at {origin}"),
            );
        Self {
            kind: kind.to_owned(),
            by_code: false,
            site,
            message: message.trim().chars().take(LONGEST_DIALOG_CHARS).collect(),
            accepted,
        }
    }
}

/// A dialog held open for the model's code, which listens for dialogs while it runs.
#[derive(Debug)]
pub(crate) struct HeldDialog {
    pub(super) id: u64,
    pub(super) session: String,
    pub(super) default: String,
    pub(super) shown: Answered,
}

/// One page of the browser that a run drives, with the windows it opened.
pub(crate) struct OpenTab {
    pub(super) tab: Tab,
    pub(super) own: Arc<Window>,
    pub(super) marks: std::sync::Mutex<Marks>,
    pub(super) acting: Arc<Mutex<()>>,
    /// The windows the page opened that are still open, oldest first. The newest is the one
    /// the tools and the owner's screen act on.
    pub(super) popups: std::sync::Mutex<Vec<Arc<Window>>>,
    pub(super) chooser: std::sync::Mutex<Option<Value>>,
    pub(super) dialog_moved: tokio::sync::Notify,
    /// The dialogs the page showed while nobody held it, answered at once, that no tool result
    /// has told of yet.
    pub(super) dialogs: std::sync::Mutex<Vec<Answered>>,
    /// The sessions whose dialogs are held for the model's code, which listens for them.
    pub(super) listening: std::sync::Mutex<HashSet<String>>,
    pub(super) held_dialogs: watch::Sender<Vec<Arc<HeldDialog>>>,
    pub(super) dialogs_seen: AtomicU64,
    pub(super) shown: AtomicBool,
    pub(super) used: std::sync::Mutex<Instant>,
    servers: std::sync::Mutex<HashSet<u16>>,
    shut: std::sync::Mutex<Vec<String>>,
}

impl OpenTab {
    pub(super) fn new(tab: Tab, target: String, session: String, frame: String) -> Self {
        Self {
            tab,
            own: Arc::new(Window::new(target, session, frame)),
            marks: std::sync::Mutex::default(),
            acting: Arc::new(Mutex::new(())),
            popups: std::sync::Mutex::default(),
            chooser: std::sync::Mutex::new(None),
            dialog_moved: tokio::sync::Notify::new(),
            dialogs: std::sync::Mutex::default(),
            listening: std::sync::Mutex::default(),
            held_dialogs: watch::Sender::new(Vec::new()),
            dialogs_seen: AtomicU64::new(0),
            shown: AtomicBool::new(false),
            used: std::sync::Mutex::new(Instant::now()),
            servers: std::sync::Mutex::default(),
            shut: std::sync::Mutex::default(),
        }
    }

    /// The session itself opens `url`. A server on this PC stays open to the page and to what it
    /// leads to until the session opens another address; no page opens one on its own.
    pub(super) fn opens(&self, url: &Url) {
        self.servers.lock().expect("unpoisoned").clear();
        self.led_to(url);
    }

    /// Opening `address` led to a page that asks for a login.
    pub(super) fn shut_at(&self, address: &str) {
        self.shut
            .lock()
            .expect("unpoisoned")
            .push(address.to_owned());
    }

    /// The addresses that led to a login since the last call.
    pub(super) fn take_shut(&self) -> Vec<String> {
        std::mem::take(&mut *self.shut.lock().expect("unpoisoned"))
    }

    /// A page of an opened server on this PC redirected to `url`.
    pub(super) fn led_to(&self, url: &Url) {
        if let Some(port) = server_port(url) {
            self.servers.lock().expect("unpoisoned").insert(port);
        }
    }

    /// Whether `url` is on a server on this PC that is open to this tab.
    pub(super) fn serves(&self, url: &Url) -> bool {
        server_port(url)
            .is_some_and(|port| self.servers.lock().expect("unpoisoned").contains(&port))
    }

    /// Keeps `dialog` for the next tool result, dropping the oldest past [`MOST_DIALOGS`].
    pub(super) fn answered(&self, dialog: Answered) {
        let mut dialogs = self.dialogs.lock().expect("unpoisoned");
        if dialogs.len() == MOST_DIALOGS {
            dialogs.remove(0);
        }
        dialogs.push(dialog);
    }

    /// The dialogs answered since the last call, oldest first.
    pub(super) fn take_answered(&self) -> Vec<Answered> {
        std::mem::take(&mut *self.dialogs.lock().expect("unpoisoned"))
    }

    /// Holds the dialog `make` builds when the code listens on `session`, deciding under the
    /// listening lock so that the code cannot stop listening in between.
    pub(super) fn hold_if_listening(
        &self,
        session: &str,
        make: impl FnOnce(u64) -> HeldDialog,
    ) -> bool {
        let listening = self.listening.lock().expect("unpoisoned");
        if !listening.contains(session) {
            return false;
        }
        let id = self.dialogs_seen.fetch_add(1, Ordering::SeqCst) + 1;
        let dialog = Arc::new(make(id));
        self.held_dialogs.send_modify(|held| held.push(dialog));
        true
    }

    /// Stops listening on `session`, or on every session without one, and gives back the dialogs
    /// held there, under the same lock as [`Self::hold_if_listening`].
    pub(super) fn stop_listening(&self, session: Option<&str>) -> Vec<Arc<HeldDialog>> {
        let mut listening = self.listening.lock().expect("unpoisoned");
        match session {
            Some(session) => listening.remove(session),
            None => {
                listening.clear();
                true
            }
        };
        let mut taken = Vec::new();
        self.held_dialogs.send_if_modified(|held| {
            let (chosen, kept) = held
                .drain(..)
                .partition(|dialog| session.is_none_or(|session| dialog.session == session));
            *held = kept;
            taken = chosen;
            !taken.is_empty()
        });
        taken
    }

    pub(super) fn touch(&self) {
        *self.used.lock().expect("unpoisoned") = Instant::now();
    }

    /// The window the tools and the owner's screen act on: the newest window the page opened,
    /// or the page itself once every such window has closed.
    pub(super) fn window(&self) -> Arc<Window> {
        self.popups
            .lock()
            .expect("unpoisoned")
            .last()
            .map_or_else(|| Arc::clone(&self.own), Arc::clone)
    }

    /// Makes this tab the one the owner's screen shows, and tells every window so with `fields`
    /// and the window of it shown now, so no picture of another window is taken for it.
    pub(super) fn shown_on(&self, screen: &Screen, mut fields: Value) {
        self.shown.store(true, Ordering::SeqCst);
        fields["view"] = Value::from(self.window().target.clone());
        screen.update(fields);
    }

    pub(super) fn has_popup(&self) -> bool {
        !self.popups.lock().expect("unpoisoned").is_empty()
    }

    pub(super) fn session_shown(&self) -> String {
        self.window().session.clone()
    }

    /// The window of this tab that `session` drives, its own page or one it opened.
    pub(super) fn window_of(&self, session: &str) -> Option<Arc<Window>> {
        if self.own.session == session {
            return Some(Arc::clone(&self.own));
        }
        self.popups
            .lock()
            .expect("unpoisoned")
            .iter()
            .find(|window| window.session == session)
            .cloned()
    }

    /// Puts `window` on top of the windows the page opened, unless it closed before it got
    /// here. Holding the windows while asking `tabs` orders this against [`Self::popup_closed`],
    /// which runs after the target leaves `tabs`.
    pub(super) fn popup_opened(&self, tabs: &Tabs, window: Arc<Window>) -> bool {
        let mut popups = self.popups.lock().expect("unpoisoned");
        let open = tabs.of_target(&window.target).is_some();
        if open {
            popups.push(window);
        } else {
            window.gone.send_replace(true);
        }
        open
    }

    /// Forgets the window `target` once it closed, and tells whether it was the one shown.
    pub(super) fn popup_closed(&self, target: &str) -> bool {
        let mut popups = self.popups.lock().expect("unpoisoned");
        let newest = popups.last().is_some_and(|window| window.target == target);
        popups.retain(|window| {
            let closed = window.target == target;
            if closed {
                window.gone.send_replace(true);
            }
            !closed
        });
        newest
    }

    fn documents(&self) -> Vec<String> {
        let popups = self.popups.lock().expect("unpoisoned");
        popups
            .iter()
            .chain([&self.own])
            .filter_map(|window| window.loader.borrow().clone())
            .collect()
    }

    fn current(&self) -> Option<String> {
        self.window().loader.borrow().clone()
    }

    pub(super) fn mark_current(&self, mark: impl FnOnce(&mut Marks, String)) {
        if let Some(current) = self.current() {
            mark(&mut self.marks.lock().expect("unpoisoned"), current);
        }
    }

    /// Whether the document shown in `session` is one dotori typed a password or code into. An
    /// address holding it is then stopped, and the document marked so. Elsewhere the same letters
    /// in an address are the page's own.
    pub(super) fn stops_typed(&self, session: Option<&str>) -> bool {
        let shown = session
            .and_then(|session| self.window_of(session))
            .and_then(|window| window.loader.borrow().clone());
        let Some(loader) = shown.or_else(|| self.current()) else {
            return true;
        };
        let mut marks = self.marks.lock().expect("unpoisoned");
        let typed = marks.sealed.contains(&loader);
        if typed {
            marks.stopped.insert(loader);
        }
        typed
    }

    pub(super) fn idle(&self) -> bool {
        self.tab != Tab::Main
            && !self.shown.load(Ordering::SeqCst)
            && self.used.lock().expect("unpoisoned").elapsed() > TAB_IDLE
            && self.acting.try_lock().is_ok()
    }
}

fn server_port(url: &Url) -> Option<u16> {
    let served = matches!(url.scheme(), "http" | "https") && dotori_http::on_this_machine(url);
    served.then(|| url.port_or_known_default()).flatten()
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
            .insert(open.own.target.clone(), Arc::clone(open));
        found
            .by_session
            .insert(open.own.session.clone(), Arc::clone(open));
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
        if open.own.target == target {
            found.by_tab.remove(&open.tab);
            found.by_target.retain(|_, each| !Arc::ptr_eq(each, &open));
            found.by_session.retain(|_, each| !Arc::ptr_eq(each, &open));
        }
        Some(open)
    }

    /// The documents open now, in every tab and the windows they opened.
    pub(super) fn documents(&self) -> HashSet<String> {
        self.all()
            .iter()
            .flat_map(|open| open.documents())
            .collect()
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
