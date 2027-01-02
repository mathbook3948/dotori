use std::future;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::time;

use crate::BoxFuture;
use crate::channel::AppWindow;
use crate::channel::Channel;
use crate::channel::ChannelError;
use crate::channel::Inbox;
use crate::channel::Traffic;
use crate::id::ChannelId;
use crate::id::ExternalMessageId;
use crate::id::ExternalUserId;
use crate::llm::Failure;
use crate::llm::Model;
use crate::llm::ModelError;
use crate::llm::ModelReply;
use crate::llm::ModelRequest;
use crate::llm::SummaryRequest;
use crate::message::Audience;
use crate::message::Content;
use crate::message::Incoming;
use crate::message::Place;
use crate::record::Marked;
use crate::record::Record;
use crate::record::RecordError;
use crate::record::RecordStore;
use crate::runtime::Ports;
use crate::sub_session::SubSessionOutcome;
use crate::sub_session::SubSessionRunner;
use crate::sub_session::SubSessionSpec;
use crate::tool::Ends;
use crate::tool::Origin;
use crate::tool::Running;
use crate::tool::ToolCall;
use crate::tool::ToolError;
use crate::tool::ToolName;
use crate::tool::ToolOutput;
use crate::tool::ToolSpec;
use crate::tool::Toolbox;

const WAIT: Duration = Duration::from_secs(5);

pub(crate) fn channel_id(raw: &str) -> ChannelId {
    ChannelId::parse(raw).expect("valid channel id")
}

pub(crate) fn incoming(id: &str, place: &str, sender: &str, text: &str) -> Incoming {
    Incoming {
        id: ExternalMessageId::new(id),
        place: Place::new(place),
        sender_id: ExternalUserId::new(sender),
        sender_name: sender.to_owned(),
        content: Content::parse(text).expect("non-empty"),
        audience: Audience::Owner,
        at: None,
        pc: None,
        topic: None,
    }
}

pub(crate) async fn next<T>(rx: &mut mpsc::UnboundedReceiver<T>) -> T {
    time::timeout(WAIT, rx.recv())
        .await
        .expect("arrived in time")
        .expect("sender alive")
}

/// A channel whose inbound messages the test sends and whose deliveries the test reads.
pub(crate) struct FakeChannel {
    id: ChannelId,
    inbound: Mutex<Option<mpsc::UnboundedReceiver<Incoming>>>,
    delivered: mpsc::UnboundedSender<(Place, String)>,
    shown: mpsc::UnboundedSender<Traffic>,
    working: mpsc::UnboundedSender<bool>,
    failed: mpsc::UnboundedSender<(Failure, String, Option<Origin>)>,
    retried: mpsc::UnboundedSender<()>,
    deliver_delay: Duration,
}

pub(crate) struct FakeChannelProbe {
    pub(crate) say: mpsc::UnboundedSender<Incoming>,
    pub(crate) delivered: mpsc::UnboundedReceiver<(Place, String)>,
    pub(crate) shown: mpsc::UnboundedReceiver<Traffic>,
    pub(crate) working: mpsc::UnboundedReceiver<bool>,
    pub(crate) failed: mpsc::UnboundedReceiver<(Failure, String, Option<Origin>)>,
    pub(crate) retried: mpsc::UnboundedReceiver<()>,
}

impl FakeChannel {
    pub(crate) fn new(id: &str) -> (Arc<Self>, FakeChannelProbe) {
        Self::slow(id, Duration::ZERO)
    }

    /// Each delivery takes `deliver_delay` before it counts as delivered.
    pub(crate) fn slow(id: &str, deliver_delay: Duration) -> (Arc<Self>, FakeChannelProbe) {
        let (say, inbound) = mpsc::unbounded_channel();
        let (delivered_tx, delivered) = mpsc::unbounded_channel();
        let (shown_tx, shown) = mpsc::unbounded_channel();
        let (working_tx, working) = mpsc::unbounded_channel();
        let (failed_tx, failed) = mpsc::unbounded_channel();
        let (retried_tx, retried) = mpsc::unbounded_channel();
        let channel = Arc::new(Self {
            id: channel_id(id),
            inbound: Mutex::new(Some(inbound)),
            delivered: delivered_tx,
            shown: shown_tx,
            working: working_tx,
            failed: failed_tx,
            retried: retried_tx,
            deliver_delay,
        });
        let probe = FakeChannelProbe {
            say,
            delivered,
            shown,
            working,
            failed,
            retried,
        };
        (channel, probe)
    }
}

impl Channel for FakeChannel {
    fn id(&self) -> &ChannelId {
        &self.id
    }

    fn run(&self, inbox: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        let inbound = self.inbound.lock().expect("unpoisoned").take();
        Box::pin(async move {
            let Some(mut inbound) = inbound else {
                return future::pending().await;
            };
            while let Some(message) = inbound.recv().await {
                if inbox.push(message).await.is_err() {
                    return Ok(());
                }
            }
            future::pending().await
        })
    }

    fn private_place(&self) -> Place {
        Place::new("private")
    }

    fn deliver(&self, place: Place, content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async move {
            time::sleep(self.deliver_delay).await;
            let _ = self.delivered.send((place, content.as_str().to_owned()));
            Ok(())
        })
    }
}

impl AppWindow for FakeChannel {
    fn host(&self) -> Option<String> {
        Some(format!("{} PC", self.id.as_str()))
    }

    fn show(&self, traffic: Traffic) -> BoxFuture<'_, Result<(), ChannelError>> {
        let _ = self.shown.send(traffic);
        Box::pin(async { Ok(()) })
    }

    fn working(&self, _topic: Option<&str>, busy: bool) {
        let _ = self.working.send(busy);
    }

    fn failed(
        &self,
        _topic: Option<&str>,
        failure: Failure,
        detail: String,
        origin: Option<Origin>,
    ) {
        let _ = self.failed.send((failure, detail, origin));
    }

    fn retried(&self, _topic: Option<&str>) {
        let _ = self.retried.send(());
    }
}

type Reply<T> = BoxFuture<'static, T>;

/// A model that answers each request with whatever the test's function returns.
pub(crate) struct FnModel(
    pub(crate) Box<dyn Fn(ModelRequest) -> Reply<Result<ModelReply, ModelError>> + Send + Sync>,
);

impl Model for FnModel {
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        (self.0)(request)
    }
}

/// A model that also answers each summary request with whatever the test's function returns.
pub(crate) struct SummarizingModel {
    pub(crate) complete: FnModel,
    pub(crate) summarize:
        Box<dyn Fn(SummaryRequest) -> Reply<Result<String, ModelError>> + Send + Sync>,
    pub(crate) cache: Option<Duration>,
}

impl Model for SummarizingModel {
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        self.complete.complete(request)
    }

    fn summarize(&self, request: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        (self.summarize)(request)
    }

    fn cache(&self) -> Option<Duration> {
        self.cache
    }
}

pub(crate) struct FnToolbox(
    pub(crate) Box<dyn Fn(ToolCall) -> Reply<Result<ToolOutput, ToolError>> + Send + Sync>,
);

impl Toolbox for FnToolbox {
    fn specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: ToolName::own("read_file"),
            description: String::from("Reads a file."),
            input_schema: String::from(r#"{"type":"object"}"#),
        }]
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        (self.0)(call)
    }
}

pub(crate) struct FnSubSessions(
    pub(crate) Box<dyn Fn(SubSessionSpec) -> Reply<SubSessionOutcome> + Send + Sync>,
);

impl SubSessionRunner for FnSubSessions {
    fn run(&self, spec: SubSessionSpec) -> BoxFuture<'_, crate::sub_session::SubSessionReply> {
        let future = (self.0)(spec);
        Box::pin(async move { future.await.into() })
    }
}

pub(crate) fn idle_model() -> Arc<dyn Model> {
    Arc::new(FnModel(Box::new(|_| Box::pin(future::pending()))))
}

pub(crate) fn idle_toolbox() -> Arc<dyn Toolbox> {
    Arc::new(FnToolbox(Box::new(|_| Box::pin(future::pending()))))
}

pub(crate) struct NeverEnds;

impl Ends for NeverEnds {
    fn end_of(&self, _: Running) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(future::pending())
    }

    fn ended(&self, _: &Running) -> Option<Result<ToolOutput, ToolError>> {
        None
    }
}

/// Work that ended, which the one who waits for its end has not heard yet.
pub(crate) struct EndedUnheard;

impl Ends for EndedUnheard {
    fn end_of(&self, _: Running) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(future::pending())
    }

    fn ended(&self, _: &Running) -> Option<Result<ToolOutput, ToolError>> {
        Some(Err(ToolError::new(String::from("stopped with dotori"))))
    }
}

pub(crate) fn idle_sub_sessions() -> Arc<dyn SubSessionRunner> {
    Arc::new(FnSubSessions(Box::new(|_| Box::pin(future::pending()))))
}

pub(crate) fn ports(app: Arc<FakeChannel>, channels: Vec<Arc<dyn Channel>>) -> Ports {
    Ports {
        app,
        channels,
        model: idle_model(),
        toolbox: idle_toolbox(),
        ends: Arc::new(NeverEnds),
        sub_sessions: idle_sub_sessions(),
        records: Arc::new(MemoryStore::default()),
    }
}

/// A record store in memory. It can refuse the next few appends, or every load, and can say
/// that the records at some positions were made on another PC.
#[derive(Default)]
pub(crate) struct MemoryStore {
    pub(crate) records: Mutex<Vec<Record>>,
    pub(crate) failing_appends: AtomicUsize,
    pub(crate) append_delay: Duration,
    pub(crate) failing_load: bool,
    pub(crate) elsewhere: Vec<usize>,
}

impl RecordStore for MemoryStore {
    fn load(&self) -> BoxFuture<'_, Result<Vec<Record>, RecordError>> {
        let result = if self.failing_load {
            Err(RecordError {
                detail: String::from("disk unreadable"),
            })
        } else {
            Ok(self.records.lock().expect("unpoisoned").clone())
        };
        Box::pin(async move { result })
    }

    fn load_marked(&self) -> BoxFuture<'_, Result<Vec<Marked>, RecordError>> {
        Box::pin(async move {
            Ok(self
                .load()
                .await?
                .into_iter()
                .enumerate()
                .map(|(n, record)| Marked {
                    record,
                    here: !self.elsewhere.contains(&n),
                    device: None,
                })
                .collect())
        })
    }

    fn append(&self, records: Vec<Record>) -> BoxFuture<'_, Result<(), RecordError>> {
        let refused = self
            .failing_appends
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            })
            .is_ok();
        Box::pin(async move {
            if !self.append_delay.is_zero() {
                time::sleep(self.append_delay).await;
            }
            if !refused {
                self.records.lock().expect("unpoisoned").extend(records);
            }
            if refused {
                Err(RecordError {
                    detail: String::from("disk full"),
                })
            } else {
                Ok(())
            }
        })
    }
}
