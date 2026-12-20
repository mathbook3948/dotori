//! Following the browser over the DevTools protocol: the pages it opens, the dialogs and choosers
//! they show, and the tabs that attach to it.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use reqwest::Url;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use super::START_WAIT;

use super::SharedChallenges;
use super::answer_auth;
use super::page::OUTSIDE_SIGN_IN;
use super::page::close_account_choosers;
use super::page::follow_popup;
use super::page::guard_documents;
use super::page::in_world;
use super::page::start_without_account_requests;
use super::screencast;
use super::tabs::OpenTab;
use super::tabs::Tabs;
use crate::Tab;
use crate::card::Hidden;
use crate::cdp::Cdp;
use crate::fetch;
use crate::screen::Screen;

pub(super) async fn watch(
    cdp: Arc<Cdp>,
    mut events: tokio::sync::mpsc::UnboundedReceiver<Value>,
    screen: Arc<Screen>,
    logins: SharedChallenges,
    (tabs, hidden): (Arc<Tabs>, Arc<std::sync::Mutex<Hidden>>),
    agent: Option<Value>,
    held: tokio::sync::watch::Receiver<Option<Tab>>,
) {
    let mut outside_checked = false;
    while let Some(event) = events.recv().await {
        let session = event.get("sessionId").and_then(Value::as_str);
        let params = event.get("params").cloned().unwrap_or(Value::Null);
        let reply = match event.get("method").and_then(Value::as_str) {
            Some("Page.javascriptDialogOpening") => {
                let kind = params.get("type").and_then(Value::as_str);
                let owners = tabs
                    .of_session(session)
                    .filter(|open| held.borrow().as_ref() == Some(&open.tab));
                match (kind, owners) {
                    (Some("alert" | "confirm" | "prompt"), Some(open)) => {
                        let dialog = json!({
                            "kind": "dialog",
                            "type": kind,
                            "message": params.get("message").cloned().unwrap_or(Value::Null),
                            "value": params.get("defaultPrompt").cloned().unwrap_or(Value::Null),
                            "session": session,
                        });
                        *open.chooser.lock().expect("unpoisoned") = Some(dialog.clone());
                        if open.shown.load(Ordering::SeqCst) {
                            screen.update(json!({ "picker": dialog }));
                        }
                        None
                    }
                    _ => {
                        let accept = matches!(kind, Some("alert" | "beforeunload"));
                        Some(("Page.handleJavaScriptDialog", json!({ "accept": accept })))
                    }
                }
            }
            Some("Page.javascriptDialogClosed") => {
                if let Some(open) = tabs.of_session(session) {
                    let mut chooser = open.chooser.lock().expect("unpoisoned");
                    let closed = chooser.as_ref().is_some_and(|chooser| {
                        chooser.get("kind").and_then(Value::as_str) == Some("dialog")
                            && chooser.get("session").and_then(Value::as_str) == session
                    });
                    if closed {
                        chooser.take();
                        if open.shown.load(Ordering::SeqCst) {
                            screen.update(json!({ "picker": null }));
                        }
                    }
                }
                None
            }
            Some("FedCm.dialogShown") => Some((
                "FedCm.dismissDialog",
                json!({ "dialogId": params.get("dialogId").cloned().unwrap_or(Value::Null) }),
            )),
            Some("Target.attachedToTarget") => {
                attached(&cdp, &screen, &tabs, session, &params, agent.clone());
                None
            }
            Some("Target.detachedFromTarget") => {
                if let Some(gone) = params.get("sessionId").and_then(Value::as_str) {
                    tabs.left(gone);
                }
                None
            }
            Some("Target.targetDestroyed") => {
                let gone = params
                    .get("targetId")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                tabs.arrived
                    .send_if_modified(|arrived| arrived.remove(gone).is_some());
                if let Some(open) = tabs.gone(gone) {
                    window_closed(&cdp, &screen, &open, gone).await;
                }
                None
            }
            Some("Page.fileChooserOpened") => {
                if let Some(open) = tabs.of_session(session) {
                    let chooser = json!({
                        "kind": "files",
                        "multiple": params.get("mode").and_then(Value::as_str) == Some("selectMultiple"),
                        "node": params.get("backendNodeId").cloned().unwrap_or(Value::Null),
                        "frame": params.get("frameId").cloned().unwrap_or(Value::Null),
                        "session": session,
                    });
                    *open.chooser.lock().expect("unpoisoned") = Some(chooser.clone());
                    if open.shown.load(Ordering::SeqCst) {
                        screen.update(json!({ "picker": chooser }));
                    }
                }
                None
            }
            Some("Page.screencastFrame") => {
                let meta = |name: &str| {
                    params
                        .pointer(&format!("/metadata/{name}"))
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0)
                };
                let shown = tabs.of_session(session).is_some_and(|open| {
                    open.shown.load(Ordering::SeqCst)
                        && Some(open.session_shown().as_str()) == session
                });
                if shown && let Some(jpeg) = params.get("data").and_then(Value::as_str) {
                    screen.frame(jpeg, meta("deviceWidth"), meta("deviceHeight"));
                }
                let id = params.get("sessionId").cloned().unwrap_or(Value::Null);
                Some(("Page.screencastFrameAck", json!({ "sessionId": id })))
            }
            Some("Page.frameNavigated") if params.pointer("/frame/parentId").is_none() => {
                let open = tabs.of_session(session);
                if let Some(open) = &open {
                    let mut chooser = open.chooser.lock().expect("unpoisoned");
                    let gone = chooser.as_ref().is_some_and(|chooser| {
                        chooser.get("session").and_then(Value::as_str) == session
                    });
                    if gone {
                        *chooser = None;
                        if open.shown.load(Ordering::SeqCst) {
                            screen.update(json!({ "picker": null }));
                        }
                    }
                }
                let window = open
                    .as_ref()
                    .zip(session)
                    .and_then(|(open, session)| open.window_of(session));
                if let Some(window) = &window
                    && let Some(loader) = params.pointer("/frame/loaderId").and_then(Value::as_str)
                {
                    window.loader.send_replace(Some(loader.to_owned()));
                }
                let page = open.filter(|open| Some(open.own.session.as_str()) == session);
                if !outside_checked
                    && let Some(open) = &page
                    && params.pointer("/frame/secureContextType") == Some(&json!("Secure"))
                {
                    outside_checked = true;
                    let cdp = Arc::clone(&cdp);
                    let page = open.own.session.clone();
                    tokio::spawn(async move {
                        if let Ok(outside) = in_world(&cdp, &page, OUTSIDE_SIGN_IN).await
                            && outside.as_array().is_some_and(|names| !names.is_empty())
                        {
                            eprintln!(
                                "dotori: this browser still offers {outside}, which can ask outside the page"
                            );
                        }
                    });
                }
                let shown = tabs.of_session(session).is_some_and(|open| {
                    open.shown.load(Ordering::SeqCst)
                        && Some(open.session_shown().as_str()) == session
                });
                if shown && let Some(url) = params.pointer("/frame/url").and_then(Value::as_str) {
                    screen.update(json!({ "url": url }));
                }
                None
            }
            Some("Fetch.authRequired") => {
                let challenge = params.get("authChallenge").cloned().unwrap_or(Value::Null);
                let id = {
                    let mut waiting = logins.lock().expect("unpoisoned");
                    let id = waiting.ask(
                        Arc::clone(&cdp),
                        params.get("requestId").cloned().unwrap_or(Value::Null),
                        session.map(str::to_owned),
                        challenge
                            .get("origin")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        challenge.get("realm").cloned().unwrap_or(Value::Null),
                    );
                    screen.update(json!({ "login": waiting.shown() }));
                    id
                };
                let screen = Arc::clone(&screen);
                let logins = Arc::clone(&logins);
                tokio::spawn(async move {
                    time::sleep(AUTH_WAIT).await;
                    let lapsed = {
                        let mut waiting = logins.lock().expect("unpoisoned");
                        let lapsed = waiting.take(id);
                        if lapsed.is_some() {
                            screen.update(json!({ "login": waiting.shown() }));
                        }
                        lapsed
                    };
                    if let Some(lapsed) = lapsed {
                        let _ = answer_auth(&lapsed, None).await;
                    }
                });
                None
            }
            Some("Fetch.requestPaused") => {
                let id = params.get("requestId").cloned().unwrap_or(Value::Null);
                let url = params
                    .pointer("/request/url")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let secret = !hidden
                    .lock()
                    .expect("unpoisoned")
                    .found_in_address(url)
                    .is_empty();
                if secret && let Some(open) = tabs.of_session(session) {
                    let window = session.and_then(|session| open.window_of(session));
                    match window.and_then(|window| window.loader.borrow().clone()) {
                        Some(loader) => {
                            open.marks
                                .lock()
                                .expect("unpoisoned")
                                .stopped
                                .insert(loader);
                        }
                        None => open.mark_current(|marks, current| {
                            marks.stopped.insert(current);
                        }),
                    }
                }
                Some(match document_allowed(url) {
                    Ok(()) if secret => (
                        "Fetch.fulfillRequest",
                        json!({ "requestId": id, "responseCode": 204 }),
                    ),
                    Ok(()) => ("Fetch.continueRequest", json!({ "requestId": id })),
                    Err(_) => (
                        "Fetch.failRequest",
                        json!({ "requestId": id, "errorReason": "BlockedByClient" }),
                    ),
                })
            }
            _ => None,
        };
        if let Some((method, params)) = reply {
            let _ = cdp.send(method, params, session).await;
        }
    }
}

fn attached(
    cdp: &Arc<Cdp>,
    screen: &Arc<Screen>,
    tabs: &Arc<Tabs>,
    parent: Option<&str>,
    params: &Value,
    agent: Option<Value>,
) {
    let info = params.get("targetInfo").cloned().unwrap_or(Value::Null);
    let text = |key: &str| info.get(key).and_then(Value::as_str).map(str::to_owned);
    let (Some(attached), Some(target)) = (
        params
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        text("targetId"),
    ) else {
        return;
    };
    if tabs.of_target(&target).is_some() {
        return;
    }
    let kind = text("type");
    let opener = text("openerId").and_then(|opener| tabs.of_target(&opener));
    if kind.as_deref() == Some("page") && opener.is_none() && text("openerId").is_none() {
        tabs.arrived.send_modify(|arrived| {
            arrived.insert(target.clone(), attached);
        });
        let cdp = Arc::clone(cdp);
        let tabs = Arc::clone(tabs);
        tokio::spawn(async move {
            time::sleep(START_WAIT * 2).await;
            if tabs
                .arrived
                .send_if_modified(|arrived| arrived.remove(&target).is_some())
            {
                let _ = cdp
                    .send("Target.closeTarget", json!({ "targetId": target }), None)
                    .await;
            }
        });
        return;
    }
    let owner = match kind.as_deref() {
        Some("page") => opener,
        _ => tabs.of_session(parent),
    };
    if let Some(open) = &owner {
        tabs.join(open, &target, &attached);
        if kind.as_deref() == Some("page") {
            open.mark_current(|marks, current| {
                marks.touched.insert(current);
            });
        }
    }
    let cdp = Arc::clone(cdp);
    let screen = Arc::clone(screen);
    let tabs = Arc::clone(tabs);
    tokio::spawn(async move {
        match (kind.as_deref(), owner) {
            (Some("page"), Some(open)) => {
                if let Err(error) = follow_popup(
                    &cdp,
                    &screen,
                    (&open, &tabs),
                    target,
                    attached,
                    agent.as_ref(),
                )
                .await
                {
                    screen.update(json!({ "error": error }));
                }
            }
            (Some("iframe"), owner) => {
                let guarded = match guard_documents(&cdp, &attached).await {
                    Ok(()) => close_account_choosers(&cdp, &attached).await,
                    failed => failed,
                };
                if let Err(error) = guarded {
                    if let Some(open) = owner {
                        open.mark_current(|marks, current| {
                            marks.touched.insert(current);
                        });
                    }
                    screen.update(json!({ "error": error }));
                    return;
                }
                let agent = async {
                    if let Some(agent) = agent {
                        let _ = cdp
                            .send("Emulation.setUserAgentOverride", agent, Some(&attached))
                            .await;
                    }
                };
                let _ = tokio::join!(agent, start_without_account_requests(&cdp, &attached));
            }
            (Some("page"), None) => {
                let _ = cdp
                    .send("Target.closeTarget", json!({ "targetId": target }), None)
                    .await;
            }
            (Some("worker" | "shared_worker" | "service_worker"), _) if agent.is_some() => {
                let _ = tokio::join!(
                    cdp.send(
                        "Network.setUserAgentOverride",
                        agent.unwrap_or_default(),
                        Some(&attached)
                    ),
                    cdp.send(
                        "Runtime.runIfWaitingForDebugger",
                        json!({}),
                        Some(&attached)
                    ),
                );
            }
            _ => {
                let _ = cdp
                    .send(
                        "Runtime.runIfWaitingForDebugger",
                        json!({}),
                        Some(&attached),
                    )
                    .await;
                let _ = cdp
                    .send(
                        "Target.detachFromTarget",
                        json!({ "sessionId": attached }),
                        None,
                    )
                    .await;
            }
        }
    });
}

/// Drops the window `target` from the windows `open`'s page opened, and takes the owner's
/// screen back to the window that opened it when the screen showed it.
pub(super) async fn window_closed(cdp: &Cdp, screen: &Screen, open: &OpenTab, target: &str) {
    if !open.popup_closed(target) {
        return;
    }
    open.chooser.lock().expect("unpoisoned").take();
    if !open.shown.load(Ordering::SeqCst) {
        return;
    }
    screen.update(json!({ "popup": open.has_popup(), "picker": null }));
    if screen.watched() {
        let _ = cdp
            .send(
                "Page.startScreencast",
                screencast(screen.fit()),
                Some(&open.session_shown()),
            )
            .await;
    }
}

const AUTH_WAIT: Duration = Duration::from_secs(90);

const CHAT_SITES: [&str; 5] = [
    "slack.com",
    "slack-gov.com",
    "discord.com",
    "discordapp.com",
    "telegram.org",
];

/// Whether a page may be loaded from `url`, as [`openable`] says.
pub(crate) fn document_allowed(url: &str) -> Result<(), String> {
    let url = Url::parse(url).map_err(|error| error.to_string())?;
    openable(&url)
}

/// Whether the browser may open a page at `url`: by the same rule as fetch_url, and never in a
/// chat app whose rooms show dotori's cards, since code run there could press a card's button
/// as the owner.
pub(crate) fn openable(url: &Url) -> Result<(), String> {
    fetch::allowed(url)?;
    let host = url
        .host_str()
        .unwrap_or_default()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if CHAT_SITES
        .iter()
        .any(|site| host == *site || host.ends_with(&format!(".{site}")))
    {
        return Err(format!(
            "{host} is a chat app where dotori asks the owner on cards, so the browser never \
             opens it; use the chat tools instead"
        ));
    }
    Ok(())
}
