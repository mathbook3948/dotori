//! What the browser on each linked PC is doing. Every PC tells the others about its own, and each
//! picks from that the browser its windows show: the one that waits for the owner, else the one
//! at work. The pick stays while no browser does anything, so a window keeps the page it showed.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_link::door::Door;
use dotori_link::door::Lines;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio::sync::watch;
use tokio::time;
use tokio::time::Instant;

use crate::browser_route::BROWSER_JOB;
use crate::main_session::Linked;
use crate::screen_relay::BrowserScreen;

const DOING: &str = "browser_doing";
const WAITS: &str = "waits_ms";
const WORKS: &str = "works";
const RETRY: Duration = Duration::from_secs(2);
const LINKED_EVERY: Duration = Duration::from_secs(5);
const LINE: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Doing {
    waits_since: Option<Instant>,
    works: bool,
}

impl Doing {
    fn with(self, waits: Option<Duration>, works: bool) -> Self {
        let since = |ago| {
            let now = Instant::now();
            now.checked_sub(ago).unwrap_or(now)
        };
        Self {
            waits_since: waits.map(|ago| self.waits_since.unwrap_or_else(|| since(ago))),
            works,
        }
    }

    fn message(self) -> Value {
        json!({
            "kind": DOING,
            WAITS: self
                .waits_since
                .map(|since| u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)),
            WORKS: self.works,
        })
    }
}

/// The browsers of this PC and of the PCs linked with it.
pub(crate) struct Browsers {
    own: Mutex<Doing>,
    others: Mutex<HashMap<String, Doing>>,
    linked: OnceLock<Linked>,
    shown: watch::Sender<Option<String>>,
}

impl Browsers {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            own: Mutex::new(Doing::default()),
            others: Mutex::new(HashMap::new()),
            linked: OnceLock::new(),
            shown: watch::Sender::new(None),
        })
    }

    /// The key of the PC whose browser the windows show, or `None` while no PC is known to have
    /// one, which is always so on a PC linked with none.
    pub(crate) fn shown(&self) -> watch::Receiver<Option<String>> {
        self.shown.subscribe()
    }

    /// Links the browsers to the other PCs, tells those what `browser` on this PC does, and keeps
    /// the pick right as PCs come and go.
    pub(crate) fn link(self: &Arc<Self>, linked: Linked, browser: Option<Arc<dyn BrowserScreen>>) {
        if self.linked.set(linked.clone()).is_err() {
            return;
        }
        self.pick(true);
        tokio::spawn(Arc::clone(self).keep_picking(linked));
        if let Some(browser) = browser {
            tokio::spawn(Arc::clone(self).listen(browser));
        }
    }

    /// Takes in what the browser of another PC does. Says whether `heard` was about that.
    pub(crate) fn hear(&self, heard: &Heard) -> bool {
        let message = &heard.message;
        match message.get("kind").and_then(Value::as_str) {
            Some("linked") => {
                if let Some(linked) = self.linked.get() {
                    let own = *self.own.lock().expect("unpoisoned");
                    linked.hub.send(&heard.public_key, own.message());
                }
                false
            }
            Some(DOING) => {
                let waits = message.get(WAITS).and_then(Value::as_u64);
                let works = message.get(WORKS).and_then(Value::as_bool) == Some(true);
                {
                    let mut others = self.others.lock().expect("unpoisoned");
                    let doing = others.entry(heard.public_key.clone()).or_default();
                    *doing = doing.with(waits.map(Duration::from_millis), works);
                }
                self.pick(false);
                true
            }
            _ => false,
        }
    }

    async fn keep_picking(self: Arc<Self>, linked: Linked) {
        let Some(mut home) = linked.keeper.watch(BROWSER_JOB) else {
            return;
        };
        let mut every = time::interval(LINKED_EVERY);
        loop {
            let moved = tokio::select! {
                changed = home.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    true
                }
                _ = every.tick() => false,
            };
            self.pick(moved);
        }
    }

    fn pick(&self, home_moved: bool) {
        let Some(linked) = self.linked.get() else {
            return;
        };
        let home = linked
            .keeper
            .watch(BROWSER_JOB)
            .and_then(|holder| holder.borrow().clone());
        let mut browsers = vec![(linked.own.clone(), *self.own.lock().expect("unpoisoned"))];
        {
            let others = self.others.lock().expect("unpoisoned");
            browsers.extend(linked.hub.linked().into_iter().map(|(key, _)| {
                let doing = others.get(&key).copied().unwrap_or_default();
                (key, doing)
            }));
        }
        self.shown.send_if_modified(|shown| {
            let current = shown.as_deref().filter(|_| !home_moved);
            let now = picked(current, &browsers, home);
            let changed = *shown != now;
            *shown = now;
            changed
        });
    }

    fn does(&self, state: &Value) {
        let set = |name: &str| state.get(name).is_some_and(|value| !value.is_null());
        let mode = state.get("mode").and_then(Value::as_str);
        let waits = matches!(mode, Some("owner" | "waiting"))
            || ["card", "asked", "login"].map(set) != [false; 3];
        self.tell(waits.then_some(Duration::ZERO), mode == Some("agent"));
    }

    fn tell(&self, waits: Option<Duration>, works: bool) {
        let own = {
            let mut own = self.own.lock().expect("unpoisoned");
            let now = own.with(waits, works);
            if *own == now {
                return;
            }
            *own = now;
            now
        };
        self.pick(false);
        if let Some(linked) = self.linked.get() {
            linked.hub.broadcast(&own.message());
        }
    }

    async fn listen(self: Arc<Self>, browser: Arc<dyn BrowserScreen>) {
        loop {
            if let Some(door) = browser.door().await {
                let _ = self.follow(&door).await;
                self.tell(None, false);
            }
            time::sleep(RETRY).await;
        }
    }

    async fn follow(&self, door: &Door) -> std::io::Result<()> {
        let (read, mut write) = door.dial().await?.into_split();
        write
            .write_all(format!("{}\n", json!({ "quiet": true })).as_bytes())
            .await?;
        let mut lines = Lines::new(read, LINE);
        while let Some(line) = lines.next().await? {
            if let Ok(state) = serde_json::from_str::<Value>(&line)
                && state.get("kind").and_then(Value::as_str) == Some("state")
            {
                self.does(&state);
            }
        }
        Ok(())
    }
}

fn picked(
    current: Option<&str>,
    browsers: &[(String, Doing)],
    home: Option<String>,
) -> Option<String> {
    let current = current.and_then(|key| browsers.iter().find(|(pc, _)| pc == key));
    browsers
        .iter()
        .filter_map(|(pc, doing)| doing.waits_since.map(|since| (since, pc)))
        .min()
        .map(|(_, pc)| pc)
        .or_else(|| {
            current
                .into_iter()
                .chain(browsers)
                .find(|(_, doing)| doing.works)
                .or(current)
                .map(|(pc, _)| pc)
        })
        .cloned()
        .or(home)
}

#[cfg(test)]
#[path = "browsers.test.rs"]
mod tests;
