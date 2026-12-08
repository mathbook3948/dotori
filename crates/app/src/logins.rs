//! Carries the browser's logins from the PC that holds the browser to the others, over the
//! encrypted link, so the PC that takes the browser over next starts already logged in.

use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_mcp::browser::LoginCopy;
use dotori_mcp::browser::Logins;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::browser_route::BROWSER_JOB;
use crate::main_session::Linked;
use crate::pc_store::PcStore;

const LOOK_EVERY: Duration = Duration::from_secs(30);

/// Sends this PC's copy to the others whenever it changes, while this PC holds the browser.
pub(crate) async fn share(linked: Linked, store: PcStore) {
    let mut sent = 0;
    let mut every = time::interval(LOOK_EVERY);
    loop {
        every.tick().await;
        if !linked.keeper.holds(BROWSER_JOB) {
            continue;
        }
        let Some(copy) = store.ours() else {
            continue;
        };
        if copy.at > sent {
            sent = copy.at;
            linked
                .hub
                .broadcast(&json!({ "kind": "logins", "copy": copy }));
        }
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
