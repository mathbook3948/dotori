use std::sync::Arc;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_core::clock::now_ms;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::main_session::Linked;

use super::SecretCopy;
use super::Vault;

const LOOK_EVERY: Duration = Duration::from_secs(5);

/// Sends this PC's vault to a PC that just linked. The work that may wait on the keychain runs
/// off the message loop.
pub(crate) fn hear(vault: &Arc<Vault>, linked: &Linked, heard: &Heard) {
    if heard.message.get("kind").and_then(Value::as_str) != Some("linked") {
        return;
    }
    let vault = Arc::clone(vault);
    let hub = linked.hub.clone();
    let to = heard.public_key.clone();
    tokio::task::spawn_blocking(move || match vault.copy() {
        Ok(copies) if !copies.is_empty() => {
            hub.send(&to, message(&copies));
        }
        Ok(_) => {}
        Err(error) => eprintln!("dotori: the vault was not shared: {error}"),
    });
}

/// Takes the vault another PC sent, if `heard` is one, and says whether it was. The work that
/// may wait on the keychain runs off the message loop.
pub(crate) fn take_heard(vault: &Arc<Vault>, heard: &Heard) -> bool {
    if heard.message.get("kind").and_then(Value::as_str) != Some("vault") {
        return false;
    }
    let Some(copies) = heard
        .message
        .get("secrets")
        .and_then(|secrets| serde_json::from_value::<Vec<SecretCopy>>(secrets.clone()).ok())
    else {
        eprintln!(
            "dotori: the vault from {} does not read here; is it a newer dotori?",
            heard.device
        );
        return true;
    };
    let vault = Arc::clone(vault);
    let device = heard.device.clone();
    tokio::task::spawn_blocking(move || match vault.take(&copies, now_ms()) {
        Ok(true) => eprintln!(
            "dotori: took newer keys from {device}; they take effect when dotori starts again"
        ),
        Ok(false) => {}
        Err(error) => eprintln!("dotori: the keys from {device} were not taken: {error}"),
    });
    true
}

fn message(copies: &[SecretCopy]) -> Value {
    json!({ "kind": "vault", "secrets": copies })
}

/// Looks at the vault every few seconds and sends it to the other PCs when it changed here.
pub(crate) async fn share(vault: Arc<Vault>, linked: Linked) {
    let mut sent = vault.changes().ok();
    let mut every = time::interval(LOOK_EVERY);
    loop {
        every.tick().await;
        let Ok(changes) = vault.changes() else {
            continue;
        };
        if sent == Some(changes) {
            continue;
        }
        let copied = {
            let vault = Arc::clone(&vault);
            tokio::task::spawn_blocking(move || vault.copy()).await
        };
        match copied {
            Ok(Ok(copies)) => {
                linked.hub.broadcast(&message(&copies));
                sent = Some(changes);
            }
            Ok(Err(error)) => eprintln!("dotori: the vault was not shared: {error}"),
            Err(error) => eprintln!("dotori: the vault was not shared: {error}"),
        }
    }
}
