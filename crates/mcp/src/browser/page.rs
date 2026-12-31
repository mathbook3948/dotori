//! One page of the browser as the tools see it, and what keeps a page on the site it signs in to.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_core::tool::quoted;
use reqwest::Url;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use super::CLOSE_WAIT;
use super::POLL;
use super::SETTLE;
use super::fit_in;
use super::launch::Running;
use super::screencast;
use super::sealed;
use super::tabs::OpenTab;
use super::tabs::Tabs;
use super::tabs::Window;
use crate::cdp::Cdp;
use crate::intranet;
use crate::intranet::OwnerNamed;
use crate::screen::Screen;

/// Fails unless a session may open `url` itself: a server on this PC, or where [`intranet::place`]
/// lets it.
pub(super) async fn may_open(url: &Url, named: Option<&Arc<dyn OwnerNamed>>) -> Result<(), String> {
    if matches!(url.scheme(), "http" | "https") && dotori_http::on_this_machine(url) {
        return Ok(());
    }
    intranet::place(url, named).await.map(drop)
}

const ASKS_LOGIN: &str = "(() => {
  const shown = (el) => {
    const style = getComputedStyle(el);
    const rect = el.getBoundingClientRect();
    return style.display !== 'none' && style.visibility !== 'hidden' && rect.width > 0 && rect.height > 0;
  };
  const hints = (el) => (el.getAttribute('autocomplete') || '').toLowerCase().split(/\\s+/);
  const inputs = Array.from(document.querySelectorAll('input')).filter(shown);
  const passwords = inputs.filter((el) => el.type === 'password');
  if (passwords.length > 0) return passwords.length === 1 && !hints(passwords[0]).includes('new-password');
  if (inputs.some((el) => hints(el).includes('username'))) return true;
  const [opened] = performance.getEntriesByType('navigation');
  return !!opened && [401, 403].includes(opened.responseStatus);
})()";

/// One page of the browser, for the tools and for scripts.
pub(crate) struct Page<'a> {
    pub(super) running: &'a Running,
    pub(super) tab: &'a OpenTab,
    /// The window of the tab this page acts on, fixed when the page is made.
    pub(super) window: Arc<Window>,
}

impl<'a> Page<'a> {
    /// The window the tab shows now: the newest window its page opened, or the page itself.
    pub(super) fn new(running: &'a Running, tab: &'a OpenTab) -> Self {
        Self {
            running,
            tab,
            window: tab.window(),
        }
    }

    /// The tab's own page, even while a window it opened is open.
    pub(super) fn own(running: &'a Running, tab: &'a OpenTab) -> Self {
        Self {
            running,
            tab,
            window: Arc::clone(&tab.own),
        }
    }

    /// Whether this page is a window that the tab's page opened.
    pub(super) fn in_popup(&self) -> bool {
        !Arc::ptr_eq(&self.window, &self.tab.own)
    }

    /// Whether this page is a window the tab's page opened that has closed since.
    pub(crate) fn closed(&self) -> bool {
        *self.window.gone.borrow()
    }

    /// The windows of the tab that stay open while this page is acted on: the tab's own page,
    /// and when this page is a window it opened, the windows opened up to this one.
    pub(super) fn kept(&self) -> Vec<Arc<Window>> {
        let mut kept = vec![Arc::clone(&self.tab.own)];
        if self.in_popup() {
            for window in self.tab.popups.lock().expect("unpoisoned").iter() {
                kept.push(Arc::clone(window));
                if Arc::ptr_eq(window, &self.window) {
                    break;
                }
            }
        }
        kept
    }

    /// This page as seen from `window`, another window of the same tab.
    pub(super) fn at(&self, window: Arc<Window>) -> Self {
        Self {
            running: self.running,
            tab: self.tab,
            window,
        }
    }
}

impl Page<'_> {
    /// Shows the chat window where the agent points, when it shows this tab.
    pub(crate) fn pointer(&self, x: f64, y: f64) {
        if self.tab.shown.load(Ordering::SeqCst) {
            self.running.screen.pointer(x, y);
        }
    }

    pub(crate) async fn send(&self, method: &str, params: Value) -> Result<Value, String> {
        let mut gone = self.window.gone.subscribe();
        if *gone.borrow_and_update() {
            return Err(String::from(WINDOW_CLOSED));
        }
        let sent = self
            .running
            .cdp
            .send(method, params, Some(&self.window.session));
        tokio::select! {
            sent = sent => sent,
            _ = gone.wait_for(|gone| *gone) => Err(String::from(WINDOW_CLOSED)),
        }
    }

    pub(super) async fn world(&self, fresh: bool) -> Result<i64, String> {
        let mut world = self.window.world.lock().await;
        if let Some(context) = *world
            && !fresh
        {
            return Ok(context);
        }
        let made = self
            .send(
                "Page.createIsolatedWorld",
                json!({ "frameId": self.window.frame, "worldName": WORLD }),
            )
            .await?;
        let context = made
            .get("executionContextId")
            .and_then(Value::as_i64)
            .ok_or("the browser made no world for dotori's scripts")?;
        *world = Some(context);
        Ok(context)
    }

    pub(crate) async fn evaluate(&self, expression: &str) -> Result<Value, String> {
        self.evaluate_in(expression, true).await
    }

    /// Runs the model's code once in dotori's world, never again in a world made after the
    /// page moved on.
    pub(crate) async fn evaluate_once(&self, expression: &str) -> Result<Value, String> {
        self.evaluate_in(expression, false).await
    }

    async fn evaluate_in(&self, expression: &str, retry: bool) -> Result<Value, String> {
        let mut fresh = false;
        let reply = loop {
            let context = self.world(fresh).await?;
            let sent = self
                .send(
                    "Runtime.evaluate",
                    json!({
                        "expression": expression,
                        "returnByValue": true,
                        "awaitPromise": true,
                        "contextId": context
                    }),
                )
                .await;
            match sent {
                Err(error) if retry && !fresh && error.contains("context") => fresh = true,
                sent => break sent?,
            }
        };
        if let Some(details) = reply.get("exceptionDetails") {
            let shown = details
                .pointer("/exception/description")
                .or_else(|| details.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("the page script failed");
            return Err(quoted(shown));
        }
        Ok(reply
            .pointer("/result/value")
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// Closes this window and waits until the browser has dropped it. Only a window the tab's
    /// page opened closes: the tab's own page stays, for the tools to act on.
    pub(crate) async fn close(&self) -> Result<(), String> {
        if !self.in_popup() {
            return Err(String::from(OWN_PAGE_STAYS));
        }
        let mut gone = self.window.gone.subscribe();
        if *gone.borrow_and_update() {
            return Ok(());
        }
        self.running
            .cdp
            .send(
                "Target.closeTarget",
                json!({ "targetId": self.window.target }),
                None,
            )
            .await?;
        time::timeout(CLOSE_WAIT, gone.wait_for(|gone| *gone))
            .await
            .map_err(|_| String::from("the window did not close"))?
            .map_err(|_| String::from("the window did not close"))?;
        Ok(())
    }

    pub(crate) async fn go(&self, url: &str) -> Result<(), String> {
        if let Ok(url) = Url::parse(url) {
            self.tab.opens(&url);
        }
        let reply = self.send("Page.navigate", json!({ "url": url })).await?;
        if let Some(error) = reply.get("errorText").and_then(Value::as_str) {
            return Err(format!("could not open {url}: {error}"));
        }
        self.settle().await?;
        if self.asks_login().await {
            self.tab.shut_at(url);
        }
        Ok(())
    }

    /// Whether the page asks for a login or was refused without one, so the browser here is not
    /// logged in where the page belongs.
    pub(super) async fn asks_login(&self) -> bool {
        self.evaluate(ASKS_LOGIN).await.ok() == Some(Value::Bool(true))
    }

    pub(crate) async fn settle(&self) -> Result<(), String> {
        time::sleep(SETTLE).await;
        self.loaded().await;
        Ok(())
    }

    pub(super) async fn loaded(&self) {
        let ready = async {
            loop {
                if self.closed() {
                    return;
                }
                if self
                    .evaluate("document.readyState")
                    .await
                    .ok()
                    .as_ref()
                    .and_then(Value::as_str)
                    == Some("complete")
                {
                    return;
                }
                time::sleep(POLL).await;
            }
        };
        let _ = time::timeout(LOAD_WAIT, ready).await;
    }

    /// Whether the window moved on from the document `loader` within `wait`, by showing
    /// another one or by closing.
    pub(super) async fn left(&self, loader: &str, wait: Duration) -> bool {
        let mut shown = self.window.loader.subscribe();
        let mut closed = self.window.gone.subscribe();
        let moved = shown.wait_for(|now| now.as_deref().is_some_and(|now| now != loader));
        let gone = closed.wait_for(|gone| *gone);
        time::timeout(wait, async {
            tokio::select! {
                seen = moved => seen.is_ok(),
                seen = gone => seen.is_ok(),
            }
        })
        .await
        .unwrap_or(false)
    }

    /// Fails unless a page may open at `url`.
    pub(crate) async fn may_open(&self, url: &Url) -> Result<(), String> {
        may_open(url, self.running.named.as_ref()).await
    }

    pub(crate) async fn guard(&self) -> Result<(), String> {
        let at = self.evaluate("location.href").await?;
        let at = at.as_str().unwrap_or_default();
        if at == "about:blank" || at.starts_with("data:") {
            return Ok(());
        }
        let refused = match Url::parse(at) {
            Ok(url) => super::events::openable(self.tab, &url).err(),
            Err(error) => Some(error.to_string()),
        };
        let Some(refused) = refused else {
            return Ok(());
        };
        let _ = self
            .send("Page.navigate", json!({ "url": "about:blank" }))
            .await;
        Err(format!(
            "the page went to {at}, which is refused: {refused}"
        ))
    }

    /// The main frame and the loader id of the document it shows now.
    pub(crate) async fn document(&self) -> Result<(String, String), String> {
        let tree = self.send("Page.getFrameTree", json!({})).await?;
        let text = |key: &str| {
            tree.pointer(&format!("/frameTree/frame/{key}"))
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| String::from("the page has no frame"))
        };
        Ok((text("id")?, text("loaderId")?))
    }

    /// Marks the document shown now as one the model's code ran in, before and after the model's
    /// code runs in it. A document dotori typed the owner's words into takes no model code at all.
    pub(crate) async fn touch(&self) -> Result<(), String> {
        let loader = self.unsealed().await?;
        self.mark(loader);
        Ok(())
    }

    pub(super) fn mark(&self, loader: String) {
        self.tab
            .marks
            .lock()
            .expect("unpoisoned")
            .touched
            .insert(loader);
    }

    /// Refuses the model's actions on a document dotori typed the owner's words into. Clicks,
    /// keys and reads leave no code behind, so they do not mark the document.
    pub(crate) async fn unsealed(&self) -> Result<String, String> {
        let (_, loader) = self.document().await?;
        if self.marked(&loader).sealed {
            return Err(sealed());
        }
        Ok(loader)
    }

    pub(super) fn marked(&self, loader: &str) -> Marked {
        let marks = self.tab.marks.lock().expect("unpoisoned");
        Marked {
            touched: marks.touched.contains(loader),
            sealed: marks.sealed.contains(loader),
            stopped: marks.stopped.contains(loader),
        }
    }

    pub(super) async fn press_at(&self, point: &Value) -> Result<(), String> {
        let x = point.get("x").and_then(Value::as_f64).unwrap_or(0.0);
        let y = point.get("y").and_then(Value::as_f64).unwrap_or(0.0);
        self.pointer(x, y);
        self.send(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": x, "y": y }),
        )
        .await?;
        for kind in ["mousePressed", "mouseReleased"] {
            self.send(
                "Input.dispatchMouseEvent",
                json!({ "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1 }),
            )
            .await?;
        }
        Ok(())
    }

    pub(super) async fn resolve(&self, node: i64, context: i64) -> Result<String, String> {
        let resolved = self
            .send(
                "DOM.resolveNode",
                json!({ "backendNodeId": node, "executionContextId": context }),
            )
            .await?;
        resolved
            .pointer("/object/objectId")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| String::from("the element is gone"))
    }

    pub(super) async fn call_in(
        &self,
        context: i64,
        function: &str,
        arguments: Vec<Value>,
    ) -> Result<Value, String> {
        let reply = self
            .send(
                "Runtime.callFunctionOn",
                json!({
                    "functionDeclaration": function,
                    "executionContextId": context,
                    "arguments": arguments,
                    "returnByValue": true,
                    "awaitPromise": true
                }),
            )
            .await?;
        if let Some(details) = reply.get("exceptionDetails") {
            let shown = details
                .pointer("/exception/description")
                .or_else(|| details.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("the page script failed");
            return Err(quoted(shown));
        }
        Ok(reply
            .pointer("/result/value")
            .cloned()
            .unwrap_or(Value::Null))
    }

    async fn read(&self, fresh: bool) -> Result<Value, String> {
        let (_, loader) = self.document().await?;
        let typed = self
            .tab
            .marks
            .lock()
            .expect("unpoisoned")
            .typed
            .get(&loader)
            .cloned()
            .unwrap_or_default();
        let context = self.world(fresh).await?;
        let mut arguments = Vec::new();
        for node in typed {
            if let Ok(object) = self.resolve(node, context).await {
                arguments.push(json!({ "objectId": object }));
            }
        }
        self.call_in(context, SNAPSHOT, arguments).await
    }

    pub(crate) async fn snapshot(&self) -> Result<String, String> {
        let mut tries = 0;
        loop {
            match self.read(tries > 0).await {
                Ok(Value::String(text)) => return Ok(quoted(&text)),
                Ok(_) => return Err(String::from("the page could not be read")),
                Err(error) if tries < 2 && error.contains("context") => {
                    tries += 1;
                    self.settle().await?;
                }
                Err(error) => return Err(error),
            }
        }
    }
}

pub(super) async fn in_world(cdp: &Cdp, session: &str, expression: &str) -> Result<Value, String> {
    let tree = cdp
        .send("Page.getFrameTree", json!({}), Some(session))
        .await?;
    let frame = tree
        .pointer("/frameTree/frame/id")
        .and_then(Value::as_str)
        .ok_or("the page has no frame")?;
    let world = cdp
        .send(
            "Page.createIsolatedWorld",
            json!({ "frameId": frame, "worldName": WORLD }),
            Some(session),
        )
        .await?;
    let context = world
        .get("executionContextId")
        .and_then(Value::as_i64)
        .ok_or("the browser made no world for dotori's scripts")?;
    let reply = cdp
        .send(
            "Runtime.evaluate",
            json!({ "expression": expression, "returnByValue": true, "contextId": context }),
            Some(session),
        )
        .await?;
    Ok(reply
        .pointer("/result/value")
        .cloned()
        .unwrap_or(Value::Null))
}

pub(super) async fn guard_documents(cdp: &Cdp, session: &str) -> Result<(), String> {
    cdp.send(
        "Fetch.enable",
        json!({
            "patterns": [
                { "resourceType": "Document", "requestStage": "Request" },
                { "resourceType": "Document", "requestStage": "Response" },
            ],
            "handleAuthRequests": true,
        }),
        Some(session),
    )
    .await?;
    cdp.post(
        "Network.enable",
        json!({ "maxTotalBufferSize": 0, "maxResourceBufferSize": 0 }),
        Some(session),
    )?;
    cdp.send(
        "Target.setAutoAttach",
        json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true }),
        Some(session),
    )
    .await?;
    Ok(())
}

pub(super) const OUTSIDE_SIGN_IN: &str =
    "['IdentityCredential', 'DigitalCredential'].filter((name) => name in globalThis)";

const NO_ACCOUNT_REQUESTS: &str = "(() => {\
if (!globalThis.CredentialsContainer) { return; }\
const asked = CredentialsContainer.prototype.get;\
CredentialsContainer.prototype.get = new Proxy(asked, { apply(get, credentials, given) {\
const options = given[0];\
if (options !== null && typeof options === 'object' && 'identity' in options) {\
return Promise.reject(new DOMException('FedCM is not supported.', 'NotSupportedError'));\
}\
return Reflect.apply(get, credentials, given);\
} });\
})();";

pub(super) async fn refuse_account_requests(cdp: &Cdp, session: &str) -> Result<Value, String> {
    cdp.send(
        "Page.addScriptToEvaluateOnNewDocument",
        json!({ "source": NO_ACCOUNT_REQUESTS }),
        Some(session),
    )
    .await
}

pub(super) async fn start_without_account_requests(cdp: &Cdp, session: &str) -> Result<(), String> {
    let (enabled, added, started) = tokio::join!(
        cdp.send("Page.enable", json!({}), Some(session)),
        refuse_account_requests(cdp, session),
        cdp.send("Runtime.runIfWaitingForDebugger", json!({}), Some(session)),
    );
    enabled?;
    added?;
    started?;
    Ok(())
}

pub(super) async fn close_account_choosers(cdp: &Cdp, session: &str) -> Result<(), String> {
    cdp.send(
        "FedCm.enable",
        json!({ "disableRejectionDelay": true }),
        Some(session),
    )
    .await?;
    Ok(())
}

pub(super) async fn keep_sign_in_in_page(cdp: &Cdp, session: &str) -> Result<(), String> {
    close_account_choosers(cdp, session).await?;
    cdp.send(
        "WebAuthn.enable",
        json!({ "enableUI": false }),
        Some(session),
    )
    .await?;
    cdp.send(
        "WebAuthn.addVirtualAuthenticator",
        json!({ "options": {
            "protocol": "ctap2",
            "ctap2Version": "ctap2_1",
            "transport": "usb",
            "hasResidentKey": true,
            "hasUserVerification": true,
            "isUserConsenting": false,
        } }),
        Some(session),
    )
    .await?;
    Ok(())
}

pub(super) async fn follow_popup(
    cdp: &Arc<Cdp>,
    screen: &Screen,
    (open, tabs): (&OpenTab, &Tabs),
    target: String,
    session: String,
    agent: Option<&Value>,
) -> Result<(), String> {
    let page = |method: &'static str, params: Value| cdp.send(method, params, Some(&session));
    guard_documents(cdp, &session).await?;
    keep_sign_in_in_page(cdp, &session).await?;
    let _ = page(
        "Network.enableDeviceBoundSessions",
        json!({ "enable": true }),
    )
    .await;
    start_without_account_requests(cdp, &session).await?;
    if let Some(agent) = agent {
        page("Emulation.setUserAgentOverride", agent.clone()).await?;
    }
    page("Page.enable", json!({})).await?;
    page(
        "Page.setInterceptFileChooserDialog",
        json!({ "enabled": true }),
    )
    .await?;
    let window = Arc::new(Window::popup(target, session.clone()));
    if !open.popup_opened(tabs, Arc::clone(&window)) {
        return Ok(());
    }
    let tree = page("Page.getFrameTree", json!({})).await?;
    if let Some(loader) = tree
        .pointer("/frameTree/frame/loaderId")
        .and_then(Value::as_str)
    {
        window.starts_with(loader);
    }
    open.chooser.lock().expect("unpoisoned").take();
    if !open.shown.load(Ordering::SeqCst) {
        return Ok(());
    }
    open.shown_on(screen, json!({ "popup": true, "picker": null }));
    if let Some(fit) = screen.fit() {
        fit_in(cdp, &session, fit).await?;
    }
    if screen.watched() {
        let _ = cdp
            .send("Page.stopScreencast", json!({}), Some(&open.own.session))
            .await;
        page("Page.startScreencast", screencast(screen.fit())).await?;
    }
    Ok(())
}

const WINDOW_CLOSED: &str = "this window closed, so the rest of the code did nothing; your next \
                             browser tool acts on the window that opened it";

const OWN_PAGE_STAYS: &str = "page.close() closes only a window the page opened; this is the \
                              tab's own page, so it stays open. page.goto opens another address \
                              in it.";

const LOAD_WAIT: Duration = Duration::from_secs(20);

const SNAPSHOT: &str = include_str!("snapshot.js");

const WORLD: &str = "dotori";

pub(super) struct Marked {
    pub(super) touched: bool,
    pub(super) sealed: bool,
    pub(super) stopped: bool,
}
