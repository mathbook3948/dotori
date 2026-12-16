//! Which PC runs the main session, and how the other PCs pass the owner's words to it. Windows
//! on every PC show the same conversation: the PC running the main session sends what its
//! windows show to the others.

use std::collections::VecDeque;
use std::future;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_connectors::attachment::AttachmentForm;
use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::Backlog;
use dotori_connectors::channel::app::Followed;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::lease::Keeper;
use dotori_core::BoxFuture;
use dotori_core::channel::AppWindow;
use dotori_core::channel::Channel;
use dotori_core::channel::ChannelError;
use dotori_core::channel::Inbox;
use dotori_core::channel::InboxClosedError;
use dotori_core::channel::Traffic;
use dotori_core::id::ChannelId;
use dotori_core::llm::Failure;
use dotori_core::message::Attachment;
use dotori_core::message::Content;
use dotori_core::message::Incoming;
use dotori_core::message::Place;
use dotori_core::runtime::Retries;
use dotori_core::tool::Origin;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use serde_json::Value;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;

use crate::room_cards::RoomCards;

pub(crate) const MAIN_JOB: &str = "main";
const WAITING: usize = 100;
const BACKLOG_ASK: &str = "window_backlog_ask";
const BACKLOG: &str = "window_backlog";

type Said = (Content, Option<String>, Option<SystemTime>);

/// The other PCs and who among them runs which job. Without them this PC runs everything.
#[derive(Clone, Debug)]
pub(crate) struct Linked {
    pub(crate) hub: Arc<Hub>,
    pub(crate) keeper: Arc<Keeper>,
    pub(crate) own: String,
}

impl Linked {
    pub(crate) fn runs_main(&self) -> bool {
        self.keeper.holds(MAIN_JOB)
    }

    pub(crate) fn main_pc(&self) -> Option<String> {
        self.keeper
            .watch(MAIN_JOB)
            .and_then(|holder| holder.borrow().clone())
    }
}

enum Target {
    Agent(Arc<dyn Inbox>),
    Elsewhere,
}

/// Where the owner's words from this PC's windows go: to the agent here while this PC runs the
/// main session, or else to the PC that does. Words with nowhere to go yet wait.
pub(crate) struct Route {
    target: Mutex<Target>,
    linked: Option<Linked>,
    here: String,
    waiting: Mutex<VecDeque<Said>>,
    retries: Mutex<Option<Retries>>,
}

impl Route {
    /// `here` is what the owner calls this PC.
    pub(crate) fn new(linked: Option<Linked>, here: String) -> Arc<Self> {
        Arc::new(Self {
            target: Mutex::new(Target::Elsewhere),
            linked,
            here,
            waiting: Mutex::new(VecDeque::new()),
            retries: Mutex::new(None),
        })
    }

    fn to_agent(&self, inbox: Arc<dyn Inbox>) {
        *self.target.lock().expect("unpoisoned") = Target::Agent(inbox);
    }

    /// Hands the words that waited to the agent, once it runs here.
    pub(crate) async fn hand_waiting(&self, app: &AppChannel) {
        let inbox = match &*self.target.lock().expect("unpoisoned") {
            Target::Agent(inbox) => Arc::clone(inbox),
            Target::Elsewhere => return,
        };
        let own = self.linked.as_ref().map(|linked| linked.own.clone());
        let waiting: Vec<Said> = self.waiting.lock().expect("unpoisoned").drain(..).collect();
        for (content, origin, at) in waiting {
            let incoming = match origin {
                Some(origin) if Some(&origin) != own.as_ref() => {
                    let pc = self.name_of(&origin);
                    app.heard_elsewhere(content, origin, at)
                        .map(|incoming| typed_on(incoming, pc))
                }
                _ => Some(typed_on(app.incoming(content, at), self.here.clone())),
            };
            if let Some(incoming) = incoming {
                let _ = inbox.push(incoming).await;
            }
        }
    }

    fn name_of(&self, key: &str) -> String {
        self.linked
            .as_ref()
            .map_or_else(|| self.here.clone(), |linked| linked.hub.name_of(key))
    }

    pub(crate) fn runs_agent(&self) -> bool {
        matches!(&*self.target.lock().expect("unpoisoned"), Target::Agent(_))
    }

    pub(crate) fn elsewhere(&self) {
        *self.target.lock().expect("unpoisoned") = Target::Elsewhere;
        *self.retries.lock().expect("unpoisoned") = None;
    }

    /// Takes the owner's ask to try again to the agent here once it runs here.
    pub(crate) fn retries_to(&self, retries: Retries) {
        *self.retries.lock().expect("unpoisoned") = Some(retries);
    }

    /// Asks the agent here to call the model again after it failed, or the PC that runs the
    /// main session if this one does not.
    pub(crate) async fn retry(&self) {
        let here = self.retries.lock().expect("unpoisoned").clone();
        if let Some(retries) = here {
            retries.retry().await;
            return;
        }
        let Some(linked) = &self.linked else {
            return;
        };
        if let Some(main) = linked.main_pc().filter(|main| *main != linked.own) {
            linked.hub.send(&main, json!({ "kind": "retry" }));
        }
    }

    /// Sends the words that waited to the PC running the main session, if one does now.
    pub(crate) fn flush(&self) {
        let Some(linked) = &self.linked else {
            return;
        };
        let Some(main) = linked.main_pc().filter(|main| *main != linked.own) else {
            return;
        };
        let mut waiting = self.waiting.lock().expect("unpoisoned");
        while let Some((content, origin, at)) = waiting.front() {
            let origin = origin.as_deref().unwrap_or(&linked.own);
            let at = at.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
            let at = at.map(|at| u64::try_from(at.as_millis()).unwrap_or(u64::MAX));
            let files: Vec<AttachmentForm> = content
                .attachments()
                .iter()
                .map(AttachmentForm::of)
                .collect();
            if !linked.hub.send(
                &main,
                json!({
                    "kind": "owner_said",
                    "text": content.as_str(),
                    "files": files,
                    "origin": origin,
                    "at": at,
                }),
            ) {
                return;
            }
            waiting.pop_front();
        }
    }

    /// Passes on words the owner said on the PC `origin` that reached this PC when it no longer
    /// ran the main session, or did not run the agent yet.
    pub(crate) fn forward(&self, content: Content, origin: String, at: Option<SystemTime>) {
        self.wait(content, Some(origin), at);
        self.flush();
    }

    fn wait(&self, content: Content, origin: Option<String>, at: Option<SystemTime>) {
        let mut waiting = self.waiting.lock().expect("unpoisoned");
        if waiting.len() == WAITING {
            waiting.pop_front();
        }
        waiting.push_back((content, origin, at));
    }
}

impl Inbox for Route {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        let agent = match &*self.target.lock().expect("unpoisoned") {
            Target::Agent(inbox) => Some(Arc::clone(inbox)),
            Target::Elsewhere => None,
        };
        Box::pin(async move {
            if let Some(inbox) = agent {
                let incoming = Incoming {
                    pc: incoming.pc.or_else(|| Some(self.here.clone())),
                    ..incoming
                };
                return inbox.push(incoming).await;
            }
            self.wait(incoming.content, None, incoming.at);
            self.flush();
            Ok(())
        })
    }
}

/// The app channel as the agent sees it. The windows themselves stay with the daemon, so they
/// keep working while the main session moves between PCs.
pub(crate) struct AgentApp {
    pub(crate) app: Arc<AppChannel>,
    pub(crate) route: Arc<Route>,
    pub(crate) rooms: Arc<RoomCards>,
    pub(crate) linked: Option<Linked>,
}

impl Channel for AgentApp {
    fn id(&self) -> &ChannelId {
        self.app.id()
    }

    fn run(&self, inbox: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        self.route.to_agent(inbox);
        Box::pin(future::pending())
    }

    fn deliver(&self, place: Place, content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        if let Err(error) = still_main(self.linked.as_ref()) {
            return Box::pin(async move { Err(error) });
        }
        self.app.deliver(place, content)
    }

    fn private_place(&self) -> Place {
        self.app.private_place()
    }
}

impl AppWindow for AgentApp {
    fn show(&self, traffic: Traffic) -> BoxFuture<'_, Result<(), ChannelError>> {
        self.app.show(traffic)
    }

    fn working(&self, busy: bool) {
        self.app.working(busy);
    }

    fn failed(&self, failure: Failure, detail: String, origin: Option<Origin>) {
        if still_main(self.linked.as_ref()).is_err() {
            return;
        }
        self.app.failed(failure, detail, origin.clone());
        self.rooms.failed(origin, failure);
    }

    fn retried(&self) {
        if still_main(self.linked.as_ref()).is_ok() {
            self.app.retried();
        }
    }

    fn host(&self) -> Option<String> {
        Some(self.route.here.clone())
    }
}

fn typed_on(incoming: Incoming, pc: String) -> Incoming {
    Incoming {
        pc: Some(pc),
        ..incoming
    }
}

/// A channel that sends only while this PC still runs the main session.
pub(crate) struct Fenced {
    pub(crate) channel: Arc<dyn Channel>,
    pub(crate) linked: Option<Linked>,
}

impl Channel for Fenced {
    fn id(&self) -> &ChannelId {
        self.channel.id()
    }

    fn run(&self, inbox: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        self.channel.run(inbox)
    }

    fn deliver(&self, place: Place, content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        if let Err(error) = still_main(self.linked.as_ref()) {
            return Box::pin(async move { Err(error) });
        }
        self.channel.deliver(place, content)
    }

    fn private_place(&self) -> Place {
        self.channel.private_place()
    }
}

/// The main session's tools, which run only while this PC still runs the main session, so a PC
/// that lost it never acts for the owner.
pub(crate) struct FencedTools {
    pub(crate) tools: Arc<dyn Toolbox>,
    pub(crate) linked: Option<Linked>,
}

impl Toolbox for FencedTools {
    fn specs(&self) -> Vec<ToolSpec> {
        self.tools.specs()
    }

    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        self.tools.waits_for_owner(call)
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        if let Err(error) = still_main(self.linked.as_ref()) {
            return Box::pin(async move {
                Err(ToolError {
                    detail: error.detail,
                })
            });
        }
        self.tools.run(call)
    }
}

fn still_main(linked: Option<&Linked>) -> Result<(), ChannelError> {
    match linked {
        Some(linked) if !linked.runs_main() => Err(ChannelError {
            detail: String::from("another PC runs the assistant now"),
        }),
        _ => Ok(()),
    }
}

/// Takes what another PC says about the conversation: the owner's words for the main session
/// here, or what that PC's windows show for the windows here. Says whether it was one.
pub(crate) async fn hear(linked: &Linked, app: &AppChannel, route: &Route, heard: &Heard) -> bool {
    match heard.message.get("kind").and_then(Value::as_str) {
        Some("owner_said") => {
            let text = heard.message.get("text").and_then(Value::as_str);
            let origin = heard
                .message
                .get("origin")
                .and_then(Value::as_str)
                .unwrap_or(&heard.public_key)
                .to_owned();
            let files = heard
                .message
                .get("files")
                .cloned()
                .and_then(|files| serde_json::from_value::<Vec<AttachmentForm>>(files).ok())
                .unwrap_or_default();
            let on = linked.hub.name_of(&origin);
            let attachments = files
                .into_iter()
                .map(|file| Attachment {
                    pc: Some(on.clone()),
                    ..file.into_attachment()
                })
                .collect();
            let Ok(content) = Content::with_attachments(text.unwrap_or_default(), attachments)
            else {
                return true;
            };
            let at = heard
                .message
                .get("at")
                .and_then(Value::as_u64)
                .map(|ms| UNIX_EPOCH + Duration::from_millis(ms));
            if linked.runs_main() && route.runs_agent() {
                if let Some(incoming) = app.heard_elsewhere(content, origin, at) {
                    let _ = route.push(typed_on(incoming, on)).await;
                }
            } else {
                route.forward(content, origin, at);
            }
            true
        }
        Some("retry") => {
            let here = route.retries.lock().expect("unpoisoned").clone();
            if let Some(retries) = here.filter(|_| linked.runs_main()) {
                retries.retry().await;
            }
            true
        }
        Some("working") => {
            if !linked.runs_main()
                && let Some(busy) = heard.message.get("busy").and_then(Value::as_bool)
            {
                app.working(busy);
            }
            true
        }
        Some("window") => {
            let from_here =
                heard.message.get("origin").and_then(Value::as_str) == Some(linked.own.as_str());
            let run = heard.message.get("run").and_then(Value::as_str);
            let seq = heard.message.get("seq").and_then(Value::as_u64);
            if !from_here
                && !linked.runs_main()
                && let Some(line) = heard.message.get("line").and_then(Value::as_str)
                && let (Some(run), Some(seq)) = (run, seq)
                && app.show_line(line, &heard.public_key, run, seq) == Followed::Behind
                && !linked.hub.send(&heard.public_key, backlog_ask(app))
            {
                app.ask_failed();
            }
            true
        }
        Some(BACKLOG_ASK) => {
            let lines = heard
                .message
                .get("lines")
                .cloned()
                .and_then(|lines| serde_json::from_value::<Vec<String>>(lines).ok())
                .unwrap_or_default();
            let added = app.add_lines(lines);
            let backlog = json!({ "kind": BACKLOG, "backlog": app.backlog() });
            if added {
                linked.hub.broadcast(&backlog);
            } else {
                linked.hub.send(&heard.public_key, backlog);
            }
            true
        }
        Some(BACKLOG) => {
            let backlog = heard
                .message
                .get("backlog")
                .cloned()
                .and_then(|backlog| serde_json::from_value::<Backlog>(backlog).ok());
            match backlog {
                Some(backlog)
                    if linked.main_pc().as_deref() == Some(heard.public_key.as_str())
                        && !linked.runs_main() =>
                {
                    app.take_backlog(&heard.public_key, backlog);
                }
                _ => app.ask_failed(),
            }
            true
        }
        _ => false,
    }
}

/// Asks the PC that runs the main session for what its windows show, so the windows here show
/// the conversation from its start and not only from when the PCs linked. Ask it whenever that
/// PC changes or links again. The ask carries what this PC showed while it answered, as while
/// the PCs were apart and each ran the main session, so that PC shows it too and no window
/// loses it.
pub(crate) fn ask_backlog(linked: &Linked, app: &AppChannel) {
    if let Some(main) = linked.main_pc()
        && main != linked.own
    {
        linked.hub.send(&main, backlog_ask(app));
    }
}

fn backlog_ask(app: &AppChannel) -> Value {
    json!({ "kind": BACKLOG_ASK, "lines": app.own_lines() })
}

/// Asks for the backlog again when the PC that runs the main session links again, since lines
/// it showed while the PCs were apart never came here.
pub(crate) fn hear_link(linked: &Linked, app: &AppChannel, heard: &Heard) {
    if heard.message.get("kind").and_then(Value::as_str) == Some("linked")
        && linked.main_pc().as_deref() == Some(heard.public_key.as_str())
    {
        ask_backlog(linked, app);
    }
}

/// Sends what the windows here show to the other PCs while this PC runs the main session.
pub(crate) async fn mirror(linked: Linked, app: Arc<AppChannel>) {
    let mut published = app.published();
    let mut working = app.working_changes();
    loop {
        tokio::select! {
            got = published.recv() => match got {
                Ok(published) => {
                    if linked.runs_main() {
                        linked.hub.broadcast(&json!({
                            "kind": "window",
                            "line": published.line,
                            "origin": published.origin,
                            "run": app.run_id(),
                            "seq": published.seq,
                        }));
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
            changed = working.changed() => {
                if changed.is_err() {
                    return;
                }
                let busy = *working.borrow_and_update();
                if linked.runs_main() {
                    linked.hub.broadcast(&json!({ "kind": "working", "busy": busy }));
                }
            }
        }
    }
}

/// Waits until this PC runs the main session. Alone, it always does.
pub(crate) async fn gained(linked: Option<&Linked>) {
    let Some(linked) = linked else {
        return;
    };
    let Some(mut holder) = linked.keeper.watch(MAIN_JOB) else {
        return future::pending().await;
    };
    let _ = holder
        .wait_for(|holder| holder.as_deref() == Some(linked.own.as_str()))
        .await;
}

/// Waits until another PC runs the main session instead. Alone, that never happens.
pub(crate) async fn lost(linked: Option<&Linked>) {
    let Some(linked) = linked else {
        return future::pending().await;
    };
    let Some(mut holder) = linked.keeper.watch(MAIN_JOB) else {
        return future::pending().await;
    };
    let _ = holder
        .wait_for(|holder| holder.as_deref() != Some(linked.own.as_str()))
        .await;
}

#[cfg(test)]
#[path = "main_session.test.rs"]
mod tests;
