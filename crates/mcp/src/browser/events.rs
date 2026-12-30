//! Following the browser over the DevTools protocol: the pages it opens, the dialogs and choosers
//! they show, and the tabs that attach to it.

use std::collections::HashMap;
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
use super::bound::Bound;
use super::documents::Documents;
use super::documents::Pause;
use super::documents::Verdict;
use super::page::OUTSIDE_SIGN_IN;
use super::page::close_account_choosers;
use super::page::follow_popup;
use super::page::guard_documents;
use super::page::in_world;
use super::page::start_without_account_requests;
use super::screencast;
use super::tabs::Answered;
use super::tabs::HeldDialog;
use super::tabs::OpenTab;
use super::tabs::Tabs;
use crate::Tab;
use crate::auth::asker;
use crate::card::Hidden;
use crate::cdp::Cdp;
use crate::fetch;
use crate::intranet;
use crate::intranet::OwnerNamed;
use crate::intranet::Place;
use crate::screen::Screen;

fn held_for_code(tabs: &Tabs, session: Option<&str>, kind: Option<&str>, params: &Value) -> bool {
    let (Some(kind @ ("alert" | "confirm" | "prompt")), Some(session)) = (kind, session) else {
        return false;
    };
    let Some(open) = tabs.of_session(Some(session)) else {
        return false;
    };
    let text = |name: &str| params.get(name).and_then(Value::as_str).unwrap_or_default();
    open.hold_if_listening(session, |id| HeldDialog {
        id,
        session: session.to_owned(),
        default: text("defaultPrompt").to_owned(),
        shown: Answered::new(kind, text("url"), text("message"), false),
    })
}

pub(super) async fn watch(
    cdp: Arc<Cdp>,
    mut events: tokio::sync::mpsc::UnboundedReceiver<Value>,
    screen: Arc<Screen>,
    logins: SharedChallenges,
    (tabs, hidden, bound): (Arc<Tabs>, Arc<std::sync::Mutex<Hidden>>, Arc<Bound>),
    (agent, named): (Option<Value>, Option<Arc<dyn OwnerNamed>>),
    held: tokio::sync::watch::Receiver<Option<Tab>>,
) {
    let mut outside_checked = false;
    let documents = Arc::new(std::sync::Mutex::new(Documents::new(fetch::proxied())));
    let mut downloads = Downloads::default();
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
                        open.dialog_moved.notify_waiters();
                        if open.shown.load(Ordering::SeqCst) {
                            screen.update(json!({ "picker": dialog }));
                        }
                        None
                    }
                    _ if held_for_code(&tabs, session, kind, &params) => None,
                    _ => {
                        let accept = matches!(kind, Some("alert" | "beforeunload"));
                        if let (Some(kind), Some(open)) = (kind, tabs.of_session(session)) {
                            let text = |name: &str| {
                                params.get(name).and_then(Value::as_str).unwrap_or_default()
                            };
                            open.answered(Answered::new(
                                kind,
                                text("url"),
                                text("message"),
                                accept,
                            ));
                        }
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
                    drop(chooser);
                    open.dialog_moved.notify_waiters();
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
                let shown = tabs.of_session(session).and_then(|open| {
                    let window = open.window();
                    (open.shown.load(Ordering::SeqCst) && Some(window.session.as_str()) == session)
                        .then_some(window)
                });
                if let Some(window) = shown
                    && let Some(jpeg) = params.get("data").and_then(Value::as_str)
                {
                    screen.frame(
                        jpeg,
                        meta("deviceWidth"),
                        meta("deviceHeight"),
                        &window.target,
                    );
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
                let request = params.get("requestId").cloned().unwrap_or(Value::Null);
                let main_frame = tabs
                    .of_session(session)
                    .zip(session)
                    .and_then(|(open, session)| open.window_of(session))
                    .map(|window| window.frame.clone());
                let Some(origin) = asker(&params, main_frame.as_deref()) else {
                    let _ = cdp
                        .send(
                            "Fetch.continueWithAuth",
                            json!({
                                "requestId": request,
                                "authChallengeResponse": { "response": "CancelAuth" },
                            }),
                            session,
                        )
                        .await;
                    continue;
                };
                let id = {
                    let mut waiting = logins.lock().expect("unpoisoned");
                    let id = waiting.ask(
                        Arc::clone(&cdp),
                        request,
                        session.map(str::to_owned),
                        origin,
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
            Some("Browser.downloadWillBegin") => {
                downloads.began(&params, time::Instant::now()).then(|| {
                    (
                        "Browser.cancelDownload",
                        json!({ "guid": params.get("guid") }),
                    )
                })
            }
            Some("Browser.downloadProgress") => {
                downloads.grew(&params, time::Instant::now()).then(|| {
                    (
                        "Browser.cancelDownload",
                        json!({ "guid": params.get("guid") }),
                    )
                })
            }
            Some("Fetch.requestPaused") if answered(&params) => {
                let pause = Pause {
                    request: params
                        .get("requestId")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    session: session.map(str::to_owned),
                };
                let network = params.get("networkId").and_then(Value::as_str);
                let error = params.get("responseErrorReason").is_some();
                let verdict =
                    documents
                        .lock()
                        .expect("unpoisoned")
                        .answered(network, pause.clone(), error);
                match (verdict, network) {
                    (Some(verdict), _) => tell(&cdp, verdict).await,
                    (None, Some(network)) => {
                        let cdp = Arc::clone(&cdp);
                        let documents = Arc::clone(&documents);
                        let network = network.to_owned();
                        tokio::spawn(async move {
                            time::sleep(ADDRESS_WAIT).await;
                            let lapsed = documents
                                .lock()
                                .expect("unpoisoned")
                                .lapsed(&network, &pause.request);
                            if let Some(verdict) = lapsed {
                                tell(&cdp, verdict).await;
                            }
                        });
                    }
                    (None, None) => {}
                }
                None
            }
            Some("Network.responseReceivedExtraInfo") => {
                let verdict = params
                    .get("requestId")
                    .and_then(Value::as_str)
                    .and_then(|network| {
                        let space = params.get("resourceIPAddressSpace").and_then(Value::as_str);
                        documents
                            .lock()
                            .expect("unpoisoned")
                            .reached(network, space)
                    });
                if let Some(verdict) = verdict {
                    tell(&cdp, verdict).await;
                }
                None
            }
            Some("Network.deviceBoundSessionsAdded") => {
                bound.added(&params);
                None
            }
            Some("Network.deviceBoundSessionEventOccurred") => {
                bound.happened(&params);
                None
            }
            Some("Network.loadingFinished" | "Network.loadingFailed") => {
                if let Some(network) = params.get("requestId").and_then(Value::as_str) {
                    documents.lock().expect("unpoisoned").ended(network);
                }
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
                let network = params.get("networkId").and_then(Value::as_str);
                let left = network.map(|network| {
                    documents
                        .lock()
                        .expect("unpoisoned")
                        .sent(network, plain_name(url).as_deref())
                });
                let led = left.as_ref().is_some_and(|left| left.led);
                if let Some(verdict) = left.and_then(|left| left.pushed_out) {
                    tell(&cdp, verdict).await;
                }
                let headers = uncached(&params);
                match Url::parse(url).map_err(|error| error.to_string()) {
                    Ok(url) if !secret => {
                        let cdp = Arc::clone(&cdp);
                        let session = session.map(str::to_owned);
                        let named = named.clone();
                        let network = network.map(str::to_owned);
                        let documents = Arc::clone(&documents);
                        tokio::spawn(async move {
                            let place = if led && intranet::led_inside(&url).await {
                                Ok(Place::Intranet)
                            } else {
                                intranet::place(&url, named.as_ref()).await
                            };
                            if let (Ok(Place::Intranet), Some(network)) = (&place, &network) {
                                documents.lock().expect("unpoisoned").let_inside(network);
                            }
                            let (method, params) = match place {
                                Ok(_) => (
                                    "Fetch.continueRequest",
                                    json!({ "requestId": id, "headers": headers }),
                                ),
                                Err(_) => (
                                    "Fetch.failRequest",
                                    json!({ "requestId": id, "errorReason": "BlockedByClient" }),
                                ),
                            };
                            let _ = cdp.send(method, params, session.as_deref()).await;
                        });
                        None
                    }
                    Ok(url) if openable(&url).is_ok() => Some((
                        "Fetch.fulfillRequest",
                        json!({ "requestId": id, "responseCode": 204 }),
                    )),
                    _ => Some((
                        "Fetch.failRequest",
                        json!({ "requestId": id, "errorReason": "BlockedByClient" }),
                    )),
                }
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
    open.shown_on(screen, json!({ "popup": open.has_popup(), "picker": null }));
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
const ADDRESS_WAIT: Duration = Duration::from_secs(2);
pub(crate) const MOST_DOWNLOADS: usize = 20;
pub(crate) const DOWNLOAD_SPAN: Duration = Duration::from_secs(60 * 60);
pub(crate) const MOST_DOWNLOADED: f64 = 2.0 * 1024.0 * 1024.0 * 1024.0;

/// What pages downloaded in the last [`DOWNLOAD_SPAN`] or still download: each file by its id,
/// with when it began, how many bytes it has or says it will have, and whether it still runs.
#[derive(Default)]
pub(crate) struct Downloads {
    files: HashMap<String, (time::Instant, f64, bool)>,
}

impl Downloads {
    /// Counts the download that begins in `params` at `now`, and says whether it is one past
    /// [`MOST_DOWNLOADS`], which is then not counted.
    pub(crate) fn began(&mut self, params: &Value, now: time::Instant) -> bool {
        let recent = |began: &time::Instant| now.duration_since(*began) < DOWNLOAD_SPAN;
        self.files
            .retain(|_, (began, _, running)| *running || recent(began));
        let counted = self
            .files
            .values()
            .filter(|(began, _, _)| recent(began))
            .count();
        if counted >= MOST_DOWNLOADS {
            return true;
        }
        self.files.insert(guid(params), (now, 0.0, true));
        false
    }

    /// Notes how far the download in the progress event `params` got, and says whether the
    /// downloads of the span together, counting what this one says it will be, go past
    /// [`MOST_DOWNLOADED`] bytes. A download that was never counted is past it.
    pub(crate) fn grew(&mut self, params: &Value, now: time::Instant) -> bool {
        let bytes = ["receivedBytes", "totalBytes"]
            .iter()
            .filter_map(|key| params.get(key).and_then(Value::as_f64))
            .fold(0.0, f64::max);
        let Some((_, kept, running)) = self.files.get_mut(&guid(params)) else {
            return true;
        };
        *kept = kept.max(bytes);
        *running = params
            .get("state")
            .and_then(Value::as_str)
            .is_none_or(|state| state == "inProgress");
        self.files
            .values()
            .filter(|(began, _, _)| now.duration_since(*began) < DOWNLOAD_SPAN)
            .map(|(_, bytes, _)| bytes)
            .sum::<f64>()
            > MOST_DOWNLOADED
    }
}

fn guid(params: &Value) -> String {
    params
        .get("guid")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

async fn tell(cdp: &Cdp, verdict: Verdict) {
    let (method, params, session) = match verdict {
        Verdict::Let(pause) => (
            "Fetch.continueRequest",
            json!({ "requestId": pause.request }),
            pause.session,
        ),
        Verdict::Refuse(pause) => (
            "Fetch.failRequest",
            json!({ "requestId": pause.request, "errorReason": "BlockedByClient" }),
            pause.session,
        ),
    };
    let _ = cdp.send(method, params, session.as_deref()).await;
}

fn uncached(params: &Value) -> Vec<Value> {
    let asked = params
        .pointer("/request/headers")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(name, _)| !name.eq_ignore_ascii_case("pragma"))
        .map(|(name, value)| json!({ "name": name, "value": value }));
    asked
        .chain([json!({ "name": "Pragma", "value": "no-cache" })])
        .collect()
}

fn answered(params: &Value) -> bool {
    params.get("responseStatusCode").is_some() || params.get("responseErrorReason").is_some()
}

/// Whether the browser may hold a page at `url`: http or https, and not this PC. Where its host
/// leads is settled by [`intranet::place`] before a page opens there.
pub(crate) fn openable(url: &Url) -> Result<(), String> {
    fetch::askable(url)
}

fn plain_name(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    (url.scheme() == "http" && intranet::literal(&url).is_none())
        .then(|| url.host_str().map(str::to_ascii_lowercase))
        .flatten()
}
