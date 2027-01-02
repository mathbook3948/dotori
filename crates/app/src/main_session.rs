//! Which PC runs the main session, and how the other PCs pass the owner's words to it. Windows
//! on every PC show the same conversation: the PC running the main session sends what its
//! windows show to the others.

use std::collections::VecDeque;
use std::future;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use dotori_connectors::attachment::AttachmentForm;
use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::Backlog;
use dotori_connectors::channel::app::Followed;
use dotori_connectors::channel::app::OwnLine;
use dotori_connectors::channel::files;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::lease::Keeper;
use dotori_connectors::record::left;
use dotori_core::BoxFuture;
use dotori_core::channel::AppWindow;
use dotori_core::channel::Channel;
use dotori_core::channel::ChannelError;
use dotori_core::channel::Inbox;
use dotori_core::channel::InboxClosedError;
use dotori_core::channel::Traffic;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::llm::Failure;
use dotori_core::message::Attachment;
use dotori_core::message::Content;
use dotori_core::message::Incoming;
use dotori_core::message::Place;
use dotori_core::runtime::Delivered;
use dotori_core::runtime::Left;
use dotori_core::runtime::MOVED;
use dotori_core::runtime::Retries;
use dotori_core::runtime::Stopped;
use dotori_core::runtime::Takeovers;
use dotori_core::tool::Origin;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_link::quote::QuoteForm;
use dotori_link::window::Carried;
use serde_json::Value;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;
use tokio::time;

use crate::desktop::Heed;
use crate::judge;
use crate::outbound::Outbound;
use crate::places;
use crate::room_cards::RoomCards;

pub(crate) const MAIN_JOB: &str = "main";
/// The job PCs on 0.1.17 and older hold for the one browser they share, whose holder also
/// refreshes the connector logins. No newer PC takes it.
pub(crate) const OLD_BROWSER_JOB: &str = "browser";
const WAITING: usize = 100;
const BACKLOG_ASK: &str = "window_backlog_ask";
const BACKLOG: &str = "window_backlog";
const TURN_LEFT: &str = "turn_left";
const TURN_TAKEN: &str = "turn_taken";

const HANDED_KEPT: usize = 256;
const PASSED_ON_LOOK_EVERY: Duration = Duration::from_millis(100);

#[derive(Clone, Debug)]
struct Said {
    incoming: Incoming,
    origin: Option<String>,
    sent: Option<Way>,
    recorded: bool,
}

type Way = (String, u64);

impl Said {
    fn message(&self, own: &str) -> Value {
        let content = &self.incoming.content;
        let at = self
            .incoming
            .at
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .map(|at| u64::try_from(at.as_millis()).unwrap_or(u64::MAX));
        let files: Vec<AttachmentForm> = content
            .attachments()
            .iter()
            .map(AttachmentForm::of)
            .collect();
        json!({
            "kind": "owner_said",
            "text": content.as_str(),
            "files": files,
            "carried": files::carry(content.attachments()),
            "quote": content.quote().map(QuoteForm::of),
            "origin": self.origin.as_deref().unwrap_or(own),
            "at": at,
            "id": self.incoming.id.as_str(),
            "phone": self.incoming.pc.is_none(),
            "topic": self.incoming.topic,
        })
    }
}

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

    /// The names of the other PCs linked now.
    pub(crate) fn others(&self) -> Vec<String> {
        places::others(self)
    }

    /// The key of the PC the owner calls `pc`, this one included, when it is linked now.
    pub(crate) fn pc_named(&self, pc: &str) -> Result<String, String> {
        places::named(Some(self), pc).map(|place| place.at().unwrap_or_else(|| self.own.clone()))
    }

    /// The PC whose browser serves what belongs in no PC's: the one that runs the main session,
    /// or while older PCs are linked, the one with the browser they share.
    pub(crate) fn browser_home(&self) -> Option<String> {
        self.keeper
            .watch(OLD_BROWSER_JOB)
            .and_then(|holder| holder.borrow().clone())
            .or_else(|| self.main_pc())
    }

    fn other_main(&self) -> Option<String> {
        self.way_to_main().map(|(main, _)| main)
    }

    fn way_to_main(&self) -> Option<Way> {
        let main = self.main_pc().filter(|main| *main != self.own)?;
        let line = self.hub.line_of(&main)?;
        Some((main, line))
    }
}

enum Target {
    Agent(Arc<dyn Inbox>),
    Elsewhere,
}

/// Where the owner's words from this PC's windows go: to the agent here while this PC runs the
/// main session, or else to the PC that does. Words with nowhere to go yet wait, and so do words
/// sent to another PC until what it recorded of them is stored here, so a PC that dies with them
/// does not take them along. An agent that gets the same words twice takes them once.
pub(crate) struct Route {
    target: Mutex<Target>,
    linked: Option<Linked>,
    here: String,
    waiting: Mutex<VecDeque<Said>>,
    left: Mutex<VecDeque<(String, Left)>>,
    passing_left: tokio::sync::Mutex<()>,
    takeovers: Mutex<Option<Takeovers>>,
    sending: tokio::sync::Mutex<()>,
    handed: Mutex<VecDeque<ExternalMessageId>>,
    generation: AtomicU64,
    retries: Mutex<Option<Retries>>,
    heed: OnceLock<Arc<Heed>>,
}

impl Route {
    /// `here` is what the owner calls this PC.
    pub(crate) fn new(linked: Option<Linked>, here: String) -> Arc<Self> {
        Arc::new(Self {
            target: Mutex::new(Target::Elsewhere),
            linked,
            here,
            waiting: Mutex::new(VecDeque::new()),
            left: Mutex::default(),
            passing_left: tokio::sync::Mutex::default(),
            takeovers: Mutex::default(),
            sending: tokio::sync::Mutex::default(),
            handed: Mutex::new(VecDeque::new()),
            generation: AtomicU64::new(0),
            retries: Mutex::new(None),
            heed: OnceLock::new(),
        })
    }

    /// Tells `heed` each time the owner says something here.
    pub(crate) fn heeded_by(&self, heed: Arc<Heed>) {
        let _ = self.heed.set(heed);
    }

    fn spoke(&self, incoming: &Incoming) {
        if let Some(heed) = self.heed.get() {
            heed.spoke(incoming.topic.as_deref(), incoming.id.as_str());
        }
    }

    /// Hands the words that waited to the agent, oldest first, and then sends it every word as
    /// it comes. Words said while the waiting ones are handed over wait behind them, so none
    /// passes an older one. A word leaves the waiting ones only once the agent took it, and the
    /// agent takes over only while this PC has not let the main session go since the handing
    /// began, so a word the agent never took goes on to the PC that runs the main session next.
    pub(crate) async fn hand_to(&self, inbox: Arc<dyn Inbox>, app: &AppChannel) {
        let began = {
            let _target = self.target.lock().expect("unpoisoned");
            self.generation.load(Ordering::SeqCst)
        };
        loop {
            let next = {
                let mut target = self.target.lock().expect("unpoisoned");
                if self.generation.load(Ordering::SeqCst) != began {
                    return;
                }
                let next = self.waiting.lock().expect("unpoisoned").front().cloned();
                if next.is_none() {
                    *target = Target::Agent(Arc::clone(&inbox));
                    return;
                }
                next
            };
            let Some(taken) = next else {
                return;
            };
            if let Some(origin) = &taken.origin {
                app.show_said(&taken.incoming, origin.clone());
            }
            if self
                .hand(inbox.as_ref(), taken.incoming.clone())
                .await
                .is_err()
            {
                return;
            }
            let _target = self.target.lock().expect("unpoisoned");
            self.no_longer_waits(&taken.incoming.id);
        }
    }

    async fn hand(&self, inbox: &dyn Inbox, incoming: Incoming) -> Result<(), InboxClosedError> {
        let Some(handing) = Handing::begin(self, &incoming.id) else {
            return Ok(());
        };
        inbox.push(incoming).await?;
        handing.done();
        Ok(())
    }

    pub(crate) fn elsewhere(&self) {
        let mut target = self.target.lock().expect("unpoisoned");
        *target = Target::Elsewhere;
        self.generation.fetch_add(1, Ordering::SeqCst);
        drop(target);
        *self.retries.lock().expect("unpoisoned") = None;
        *self.takeovers.lock().expect("unpoisoned") = None;
    }

    /// Gives the turns left unfinished to the agent here, which runs from now on.
    pub(crate) async fn takeovers_to(&self, takeovers: Takeovers) {
        *self.takeovers.lock().expect("unpoisoned") = Some(takeovers);
        self.pass_left().await;
    }

    /// Keeps the turns the agent here left unfinished when it let the main session go, until
    /// the agent that runs next, here or on another PC, says it took them.
    pub(crate) async fn leave(&self, left: Vec<Left>) {
        let named = left
            .into_iter()
            .map(|left| (uuid::Uuid::now_v7().to_string(), left));
        self.left.lock().expect("unpoisoned").extend(named);
        self.pass_left().await;
    }

    /// Keeps, as `leave` does, each turn `stopped` tells of until all it had started ended. Says
    /// whether there was any.
    pub(crate) async fn leave_late(&self, mut stopped: Stopped) -> bool {
        let mut any = false;
        while let Some(left) = stopped.late().await {
            any = true;
            self.leave(vec![left]).await;
        }
        any
    }

    /// Whether words of the owner wait here that were not sent to the agent on another PC yet.
    pub(crate) fn has_words(&self) -> bool {
        let way = self.linked.as_ref().and_then(Linked::way_to_main);
        let waiting = self.waiting.lock().expect("unpoisoned");
        waiting
            .iter()
            .any(|said| said.sent.is_none() || said.sent != way)
    }

    /// Notes that the owner's message `id`, heard by the agent on another PC, is in the record
    /// here. When another agent was to hear it since, it still goes to that one once, as that one
    /// may have read its record before this came.
    pub(crate) fn recorded(&self, id: &ExternalMessageId) {
        let way = self.linked.as_ref().and_then(Linked::way_to_main);
        self.waiting.lock().expect("unpoisoned").retain_mut(|said| {
            said.recorded |= said.incoming.id == *id;
            !said.recorded || said.sent.is_none() || said.sent != way
        });
    }

    /// Waits until nothing said or left unfinished here is kept for the agent on another PC.
    pub(crate) async fn passed_on(&self) {
        while self.has_words() || !self.left.lock().expect("unpoisoned").is_empty() {
            time::sleep(PASSED_ON_LOOK_EVERY).await;
        }
    }

    async fn takes_left(&self, left: Left) -> bool {
        let here = self.takeovers.lock().expect("unpoisoned").clone();
        match here {
            Some(here) => here.take(left).await != Delivered::Gone,
            None => false,
        }
    }

    fn left_taken(&self, id: &str) {
        self.left
            .lock()
            .expect("unpoisoned")
            .retain(|(left, _)| left != id);
    }

    async fn pass_left(&self) {
        let _passing = self.passing_left.lock().await;
        let all: Vec<(String, Left)> = {
            let left = self.left.lock().expect("unpoisoned");
            left.iter().cloned().collect()
        };
        for (id, left) in all {
            let main = self.linked.as_ref().and_then(|linked| {
                let main = linked.other_main()?;
                Some((linked, main))
            });
            if let Some((linked, main)) = main {
                let turn = left::to_value(&left, &self.here);
                linked
                    .hub
                    .send(&main, json!({ "kind": TURN_LEFT, "id": id, "turn": turn }));
            } else if self.takes_left(left).await {
                self.left_taken(&id);
            }
        }
    }

    /// Takes the owner's ask to try again to the agent here once it runs here.
    pub(crate) fn retries_to(&self, retries: Retries) {
        *self.retries.lock().expect("unpoisoned") = Some(retries);
    }

    /// Asks the agent here to call the model again after it failed in `topic`, or the PC that
    /// runs the main session if this one does not.
    pub(crate) async fn retry(&self, topic: Option<String>) {
        let here = self.retries.lock().expect("unpoisoned").clone();
        if let Some(retries) = here {
            retries.retry(topic).await;
            return;
        }
        let Some(linked) = &self.linked else {
            return;
        };
        if let Some(main) = linked.main_pc().filter(|main| *main != linked.own) {
            linked
                .hub
                .send(&main, json!({ "kind": "retry", "topic": topic }));
        }
    }

    /// Sends the turns left unfinished and the words that waited to the PC running the main
    /// session, if one does now, oldest first. The files that go with them are read with no lock
    /// held, so words said meanwhile wait behind them without stopping anyone.
    pub(crate) async fn flush(&self) {
        self.pass_left().await;
        self.send_waiting().await;
    }

    async fn send_waiting(&self) {
        let Some(linked) = &self.linked else {
            return;
        };
        let _sending = self.sending.lock().await;
        while let Some(way) = linked.way_to_main() {
            let next = {
                let waiting = self.waiting.lock().expect("unpoisoned");
                waiting
                    .iter()
                    .find(|said| said.sent.as_ref() != Some(&way))
                    .cloned()
            };
            let Some(said) = next else {
                return;
            };
            let id = said.incoming.id.clone();
            let own = linked.own.clone();
            let Ok(message) = tokio::task::spawn_blocking(move || said.message(&own)).await else {
                return;
            };
            if linked.way_to_main().as_ref() != Some(&way) {
                continue;
            }
            if !linked.hub.send(&way.0, message) {
                return;
            }
            self.waiting.lock().expect("unpoisoned").retain_mut(|said| {
                if said.incoming.id != id {
                    return true;
                }
                said.sent = Some(way.clone());
                !said.recorded
            });
        }
    }

    fn no_longer_waits(&self, id: &ExternalMessageId) {
        self.waiting
            .lock()
            .expect("unpoisoned")
            .retain(|said| said.incoming.id != *id);
    }

    /// Takes words the owner said on the PC `origin`: to the agent here while it runs here and
    /// this PC holds the main session, or else on to the PC that does, waiting until one does.
    /// Words an agent that is stopping no longer takes wait for the next.
    pub(crate) async fn take_said(
        &self,
        app: &AppChannel,
        main_here: bool,
        incoming: Incoming,
        origin: String,
    ) {
        let agent = {
            let target = self.target.lock().expect("unpoisoned");
            match &*target {
                Target::Agent(inbox) if main_here => Some(Arc::clone(inbox)),
                _ => {
                    self.wait(incoming.clone(), Some(origin.clone()));
                    None
                }
            }
        };
        if let Some(inbox) = agent {
            app.show_said(&incoming, origin.clone());
            self.spoke(&incoming);
            if self.hand(inbox.as_ref(), incoming.clone()).await.is_ok() {
                return;
            }
            self.wait(incoming, Some(origin));
        }
        self.send_waiting().await;
    }

    fn wait(&self, incoming: Incoming, origin: Option<String>) {
        let mut waiting = self.waiting.lock().expect("unpoisoned");
        if waiting.len() == WAITING {
            waiting.pop_front();
        }
        waiting.push_back(Said {
            incoming,
            origin,
            sent: None,
            recorded: false,
        });
    }
}

struct Handing<'a> {
    route: &'a Route,
    id: Option<ExternalMessageId>,
}

impl<'a> Handing<'a> {
    fn begin(route: &'a Route, id: &ExternalMessageId) -> Option<Self> {
        let mut handed = route.handed.lock().expect("unpoisoned");
        if handed.contains(id) {
            return None;
        }
        if handed.len() == HANDED_KEPT {
            handed.pop_front();
        }
        handed.push_back(id.clone());
        Some(Self {
            route,
            id: Some(id.clone()),
        })
    }

    fn done(mut self) {
        self.id = None;
    }
}

impl Drop for Handing<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            self.route
                .handed
                .lock()
                .expect("unpoisoned")
                .retain(|handed| *handed != id);
        }
    }
}

impl Inbox for Route {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        let agent = {
            let target = self.target.lock().expect("unpoisoned");
            match &*target {
                Target::Agent(inbox) => Some(Arc::clone(inbox)),
                Target::Elsewhere => {
                    self.wait(incoming.clone(), None);
                    None
                }
            }
        };
        Box::pin(async move {
            if let Some(inbox) = agent {
                self.spoke(&incoming);
                let handed = self.hand(inbox.as_ref(), incoming.clone()).await;
                if handed.is_ok() || self.linked.is_none() {
                    return handed;
                }
                self.wait(incoming, None);
            }
            self.send_waiting().await;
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
        Box::pin(async move {
            self.route.hand_to(inbox, &self.app).await;
            future::pending().await
        })
    }

    fn deliver(&self, place: Place, content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        if let Err(error) = still_sends(self.linked.as_ref()) {
            return Box::pin(async move { Err(error) });
        }
        self.app.deliver(place, content)
    }

    fn deliver_before_card(
        &self,
        place: Place,
        content: Content,
    ) -> BoxFuture<'_, Result<(), ChannelError>> {
        if let Err(error) = still_sends(self.linked.as_ref()) {
            return Box::pin(async move { Err(error) });
        }
        self.app.deliver_before_card(place, content)
    }

    fn private_place(&self) -> Place {
        self.app.private_place()
    }
}

impl AppWindow for AgentApp {
    fn show(&self, traffic: Traffic) -> BoxFuture<'_, Result<(), ChannelError>> {
        self.app.show(traffic)
    }

    fn working(&self, topic: Option<&str>, busy: bool) {
        self.app.working(topic, busy);
    }

    fn failed(
        &self,
        topic: Option<&str>,
        failure: Failure,
        detail: String,
        origin: Option<Origin>,
    ) {
        if !still_main(self.linked.as_ref()) {
            return;
        }
        self.app.failed(topic, failure, detail, origin.clone());
        self.rooms.failed(origin, failure);
    }

    fn retried(&self, topic: Option<&str>) {
        if still_main(self.linked.as_ref()) {
            self.app.retried(topic);
        }
    }

    fn host(&self) -> Option<String> {
        Some(self.route.here.clone())
    }
}

/// A channel that sends only while this PC still runs the main session.
pub(crate) struct Fenced {
    pub(crate) channel: Arc<dyn Channel>,
    pub(crate) linked: Option<Linked>,
    /// Told each time the owner says something here, for a chat room the owner talks in.
    pub(crate) heed: Option<Arc<Heed>>,
    pub(crate) outbound: Arc<Outbound>,
}

impl Channel for Fenced {
    fn id(&self) -> &ChannelId {
        self.channel.id()
    }

    fn run(&self, inbox: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        match &self.heed {
            Some(heed) => self.channel.run(Arc::new(Heeded {
                inbox,
                heed: Arc::clone(heed),
            })),
            None => self.channel.run(inbox),
        }
    }

    fn deliver(&self, place: Place, content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        if let Err(error) = still_sends(self.linked.as_ref()) {
            return Box::pin(async move { Err(error) });
        }
        if let Some(why) = self
            .outbound
            .stops_files(self.channel.id(), &place, &content)
        {
            return Box::pin(async move {
                Err(ChannelError {
                    detail: judge::stopped(&why),
                })
            });
        }
        self.channel.deliver(place, content)
    }

    fn deliver_before_card(
        &self,
        place: Place,
        content: Content,
    ) -> BoxFuture<'_, Result<(), ChannelError>> {
        if let Err(error) = still_sends(self.linked.as_ref()) {
            return Box::pin(async move { Err(error) });
        }
        self.channel.deliver_before_card(place, content)
    }

    fn private_place(&self) -> Place {
        self.channel.private_place()
    }
}

struct Heeded {
    inbox: Arc<dyn Inbox>,
    heed: Arc<Heed>,
}

impl Inbox for Heeded {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        self.heed
            .spoke(incoming.topic.as_deref(), incoming.id.as_str());
        self.inbox.push(incoming)
    }

    fn check_in(&self, incoming: Incoming) -> BoxFuture<'_, Result<bool, InboxClosedError>> {
        self.inbox.check_in(incoming)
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

    fn only_reads(&self, call: &ToolCall) -> bool {
        self.tools.only_reads(call)
    }

    fn holds_words(&self, call: &ToolCall) -> bool {
        self.tools.holds_words(call)
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        if !still_main(self.linked.as_ref()) {
            return Box::pin(async {
                Err(Told::happened(
                    "this call did not run, because the assistant moved to another PC first",
                )
                .next("Make it again if it is still needed.")
                .into())
            });
        }
        self.tools.run(call)
    }
}

fn still_main(linked: Option<&Linked>) -> bool {
    linked.is_none_or(Linked::runs_main)
}

fn still_sends(linked: Option<&Linked>) -> Result<(), ChannelError> {
    if still_main(linked) {
        return Ok(());
    }
    Err(ChannelError {
        detail: String::from(MOVED),
    })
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
            let kept = keep_carried(&heard.message).await;
            let attachments = files
                .into_iter()
                .zip(kept.into_iter().chain(std::iter::repeat(None)))
                .map(|(file, kept)| {
                    kept.unwrap_or_else(|| Attachment {
                        pc: Some(on.clone()),
                        ..file.into_attachment()
                    })
                })
                .collect();
            let Ok(content) = Content::with_attachments(text.unwrap_or_default(), attachments)
            else {
                return true;
            };
            let quote = heard
                .message
                .get("quote")
                .cloned()
                .and_then(|quote| serde_json::from_value::<QuoteForm>(quote).ok());
            let content = content.quoting(quote.map(QuoteForm::into_quote));
            let at = heard
                .message
                .get("at")
                .and_then(Value::as_u64)
                .map(|ms| UNIX_EPOCH + Duration::from_millis(ms));
            let id = heard.message.get("id").and_then(Value::as_str);
            let phone = heard.message.get("phone").and_then(Value::as_bool);
            let topic = heard
                .message
                .get("topic")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let pc = (phone != Some(true)).then_some(on);
            let incoming = app.incoming(id.map(str::to_owned), content, at, pc, topic);
            route
                .take_said(app, linked.runs_main(), incoming, origin)
                .await;
            true
        }
        Some(TURN_LEFT) => {
            let turn = heard.message.get("turn").cloned().unwrap_or_default();
            match left::from_value(turn) {
                Ok(left) => {
                    if linked.runs_main() && route.takes_left(left).await {
                        let id = heard.message.get("id");
                        linked
                            .hub
                            .send(&heard.public_key, json!({ "kind": TURN_TAKEN, "id": id }));
                    }
                }
                Err(error) => eprintln!(
                    "dotori: a turn {} left unfinished does not read: {error}",
                    heard.device
                ),
            }
            true
        }
        Some(TURN_TAKEN) => {
            if let Some(id) = heard.message.get("id").and_then(Value::as_str) {
                route.left_taken(id);
            }
            true
        }
        Some("retry") => {
            let topic = heard
                .message
                .get("topic")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let here = route.retries.lock().expect("unpoisoned").clone();
            if let Some(retries) = here.filter(|_| linked.runs_main()) {
                retries.retry(topic).await;
            }
            true
        }
        Some("working") => {
            if heard.public_key != linked.own
                && let Some(busy) = heard.message.get("busy").and_then(Value::as_bool)
            {
                let topic = heard
                    .message
                    .get("topic")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                app.working_elsewhere(&heard.public_key, topic, busy);
            }
            true
        }
        Some("window") => {
            let from_here =
                heard.message.get("origin").and_then(Value::as_str) == Some(linked.own.as_str());
            let run = heard.message.get("run").and_then(Value::as_str);
            let seq = heard.message.get("seq").and_then(Value::as_u64);
            let topic = heard.message.get("topic").and_then(Value::as_str);
            let said = heard.message.get("said").and_then(Value::as_str);
            if let Some(id) = said {
                app.shown_elsewhere(id.to_owned());
            }
            if linked.runs_main() {
                return true;
            }
            if let Some(id) = said {
                app.answerer_shows(&[id.to_owned()]);
            }
            if !from_here
                && let Some(line) = heard.message.get("line").and_then(Value::as_str)
                && let (Some(run), Some(seq)) = (run, seq)
            {
                match app.show_line(topic, line, &heard.public_key, run, seq) {
                    Followed::Shown => {
                        if let Some(id) = said {
                            app.shown_here(id.to_owned());
                        }
                    }
                    Followed::Passed => {}
                    Followed::Behind => {
                        if !linked.hub.send(&heard.public_key, backlog_ask(app, topic)) {
                            app.ask_failed(topic);
                        }
                    }
                }
            }
            true
        }
        Some(BACKLOG_ASK) => {
            let topic = heard.message.get("topic").and_then(Value::as_str);
            let lines = heard
                .message
                .get("lines")
                .cloned()
                .and_then(|lines| serde_json::from_value::<Vec<String>>(lines).ok())
                .unwrap_or_default();
            let said = heard
                .message
                .get("said")
                .cloned()
                .and_then(|said| serde_json::from_value::<Vec<Option<String>>>(said).ok())
                .unwrap_or_default();
            let lines = lines
                .into_iter()
                .zip(said.into_iter().chain(std::iter::repeat(None)))
                .map(|(line, said)| OwnLine { line, said })
                .collect();
            let added = app.add_lines(topic, lines);
            let backlog =
                json!({ "kind": BACKLOG, "backlog": app.backlog(topic), "said": app.said_here() });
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
                    let shown = heard
                        .message
                        .get("said")
                        .cloned()
                        .and_then(|said| serde_json::from_value::<Vec<String>>(said).ok())
                        .unwrap_or_default();
                    app.answerer_shows(&shown);
                    for id in shown {
                        app.shown_here(id);
                    }
                    app.take_backlog(&heard.public_key, backlog);
                }
                Some(backlog) => app.ask_failed(backlog.topic.as_deref()),
                None => app.ask_failed(None),
            }
            true
        }
        _ => false,
    }
}

async fn keep_carried(message: &Value) -> Vec<Option<Attachment>> {
    let carried = message
        .get("carried")
        .cloned()
        .and_then(|carried| serde_json::from_value::<Vec<Option<Carried>>>(carried).ok())
        .filter(|carried| carried.iter().any(Option::is_some));
    let Some(carried) = carried else {
        return Vec::new();
    };
    tokio::task::spawn_blocking(move || files::keep(carried))
        .await
        .unwrap_or_default()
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
        linked.hub.send(&main, backlog_ask(app, None));
        let mut topics: std::collections::HashSet<String> =
            app.own_topics().into_iter().flatten().collect();
        topics.extend(app.known_topics());
        for topic in topics {
            linked.hub.send(&main, backlog_ask(app, Some(&topic)));
        }
    }
}

fn backlog_ask(app: &AppChannel, topic: Option<&str>) -> Value {
    let (lines, said): (Vec<String>, Vec<Option<String>>) = app
        .own_lines(topic)
        .into_iter()
        .map(|own| (own.line, own.said))
        .unzip();
    json!({
        "kind": BACKLOG_ASK,
        "topic": topic,
        "lines": lines,
        "said": said,
    })
}

/// Asks for the backlog again when the PC that runs the main session links again, since lines
/// it showed while the PCs were apart never came here. A PC that links to the one running the
/// main session is told whether dotori is at work, since it heard none of the changes before.
pub(crate) fn hear_link(linked: &Linked, app: &AppChannel, heard: &Heard) {
    if heard.message.get("kind").and_then(Value::as_str) != Some("linked") {
        return;
    }
    if linked.main_pc().as_deref() == Some(heard.public_key.as_str()) {
        ask_backlog(linked, app);
    }
    if linked.runs_main() {
        let active = app.working_changes().borrow().clone();
        linked.hub.send(
            &heard.public_key,
            working_message(None, active.get(&None).copied().unwrap_or(false)),
        );
        for (topic, busy) in active {
            if topic.is_some() && busy {
                linked
                    .hub
                    .send(&heard.public_key, working_message(topic.as_deref(), true));
            }
        }
    }
}

fn working_message(topic: Option<&str>, busy: bool) -> Value {
    json!({ "kind": "working", "topic": topic, "busy": busy })
}

/// Sends what the windows here show to the other PCs while this PC runs the main session.
/// Whether dotori is at work goes out each time it changes and once this PC comes to run the
/// main session, so the others hold what is true now and not only the changes they heard.
pub(crate) async fn mirror(linked: Linked, app: Arc<AppChannel>) {
    let mut published = app.published();
    let mut working = app.working_changes();
    let mut prev_working = working.borrow().clone();
    let mut holder = linked.keeper.watch(MAIN_JOB);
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
                            "said": published.said,
                            "topic": published.topic,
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
                let now = working.borrow_and_update().clone();
                if linked.runs_main() {
                    for (topic, busy) in &now {
                        if prev_working.get(topic) != Some(busy) {
                            linked.hub.broadcast(&working_message(topic.as_deref(), *busy));
                        }
                    }
                    for topic in prev_working.keys() {
                        if !now.contains_key(topic) {
                            linked.hub.broadcast(&working_message(topic.as_deref(), false));
                        }
                    }
                }
                prev_working = now;
            }
            () = moved(&mut holder) => {
                if linked.runs_main() {
                    let now = working.borrow().clone();
                    linked.hub.broadcast(&working_message(
                        None,
                        now.get(&None).copied().unwrap_or(false),
                    ));
                    for (topic, busy) in &now {
                        if topic.is_some() && *busy {
                            linked.hub.broadcast(&working_message(topic.as_deref(), true));
                        }
                    }
                    prev_working = now;
                }
            }
        }
    }
}

async fn moved(holder: &mut Option<watch::Receiver<Option<String>>>) {
    if let Some(holder) = holder
        && holder.changed().await.is_ok()
    {
        return;
    }
    future::pending().await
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
