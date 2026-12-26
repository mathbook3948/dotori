//! Carries the browser's logins from the PC that holds the browser to the others, over the
//! encrypted link, so the PC that takes the browser over next starts already logged in. Also
//! steers the browser lease toward the linked PC holding the most hardware-bound logins, so a
//! brief sleep or disconnect does not strand the browser on a PC that cannot hold those logins.

use std::sync::Arc;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_mcp::browser::LoginCopy;
use dotori_mcp::browser::Logins;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::browser_route::BROWSER_JOB;
use crate::browser_route::BrowserRoute;
use crate::fleet::Fleet;
use crate::home::Home;
use crate::main_session::Linked;
use crate::pc_store::PcStore;
use crate::settings::Settings;

const LOOK_EVERY: Duration = Duration::from_secs(2);

/// How many sites have logins bound to this PC's browser profile.
pub(crate) fn bound_logins_of(home: &Home) -> usize {
    let executable = Settings::load(&home.settings())
        .ok()
        .and_then(|settings| settings.browser)
        .and_then(|browser| browser.path);
    dotori_mcp::browser::bound_count(executable.as_deref(), &home.chrome(), &home.browser())
}

/// Sends this PC's copy to the others whenever it changes, while this PC holds the browser, and
/// yields the browser lease when idle if another linked PC holds more hardware-bound logins.
pub(crate) async fn share(
    linked: Linked,
    store: PcStore,
    fleet: Arc<Fleet>,
    browser: Arc<BrowserRoute>,
    home: Home,
) {
    let mut sent = 0;
    let mut every = time::interval(LOOK_EVERY);
    loop {
        every.tick().await;
        let checking = home.clone();
        if let Ok(count) = tokio::task::spawn_blocking(move || bound_logins_of(&checking)).await {
            fleet.set_bound_logins(count);
        }
        step_browser_holder(&linked, &fleet, &store, &mut sent, browser.busy());
    }
}

fn step_browser_holder(
    linked: &Linked,
    fleet: &Fleet,
    store: &PcStore,
    sent: &mut i64,
    busy: bool,
) {
    if fleet.another_holds_more_bound_logins() {
        if !busy {
            if linked.keeper.holds(BROWSER_JOB) {
                flush_ours(linked, store, sent);
            }
            linked.keeper.give_up(BROWSER_JOB, "bound_logins");
        }
        return;
    }
    linked.keeper.want(BROWSER_JOB, true);
    if linked.keeper.holds(BROWSER_JOB) {
        flush_ours(linked, store, sent);
    }
}

fn flush_ours(linked: &Linked, store: &PcStore, sent: &mut i64) {
    let Some(copy) = store.ours() else {
        return;
    };
    if copy.at > *sent {
        *sent = copy.at;
        linked
            .hub
            .broadcast(&json!({ "kind": "logins", "copy": copy }));
    }
}

/// Takes a message about logins from another PC. Says whether it was one.
pub(crate) fn hear(linked: &Linked, store: &PcStore, heard: &Heard) -> bool {
    match heard.message.get("kind").and_then(Value::as_str) {
        Some("linked") => {
            if linked.keeper.holds(BROWSER_JOB)
                && let Some(copy) = store.ours()
            {
                linked
                    .hub
                    .send(&heard.public_key, json!({ "kind": "logins", "copy": copy }));
            }
            false
        }
        Some("logins") => {
            if linked.keeper.holds(BROWSER_JOB) {
                return true;
            }
            let copy = heard
                .message
                .get("copy")
                .and_then(|copy| serde_json::from_value::<LoginCopy>(copy.clone()).ok());
            if let Some(Err(error)) = copy.map(|copy| store.keep_theirs(&copy)) {
                eprintln!(
                    "dotori: logins from {} were not kept: {error}",
                    heard.device
                );
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "logins.test.rs"]
mod tests;
