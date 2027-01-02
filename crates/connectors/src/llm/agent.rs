//! A coding agent the owner is signed in to, such as Claude Code, as the main session's model.
//!
//! The agent keeps one session and runs its own loop, but its only tools are dotori's, each a
//! bridge that hands the call to dotori. A call becomes the reply of [`Model::complete`], and the
//! next request's result for it answers the call, so dotori still runs every tool and keeps the
//! conversation. When a request is not the last one carried on, a new session starts with the
//! conversation retold. The agent has no tool of its own, so between a prompt or a result and its
//! next call or answer it only waits for its model, and one that says nothing for [`STEP_WAIT`] is
//! taken as stopped.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::carried::Room;
use dotori_core::llm::Failure;
use dotori_core::llm::Model;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::ModelTrace;
use dotori_core::llm::SummaryRequest;
use dotori_core::llm::TaskRequest;
use dotori_core::llm::Unsent;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolSpec;
use dotori_mcp::Given;
use dotori_mcp::Tool;
use dotori_mcp::ToolFuture;
use dotori_mcp::picture::Picture;
use dotori_mcp::server::Server;
use dotori_secret::Secret;
use serde_json::Value;
use serde_json::value::RawValue;
use tokio::io::AsyncBufRead;
use tokio::io::AsyncWrite;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::agent::Asker;
use crate::agent::CodingAgent;
use crate::agent::Ended;
use crate::agent::McpAddress;
use crate::agent::Opening;
use crate::agent::PermissionAsk;
use crate::agent::Piece;
use crate::agent::Protocol;
use crate::agent::Session;
use crate::agent::Wire;
use crate::agent::launch::ChatFiles;
use crate::agent::launch::ChatStart;
use crate::agent::launch::Launch;
use crate::agent::launch::Running;
use crate::agent::launch::chat_start;
use crate::agent::launch::protocol_model;
use crate::llm::SUMMARY_SYSTEM;
use crate::llm::files;
use crate::llm::reply;
use crate::llm::reply::Trace;
use crate::llm::reply::Use;
use crate::llm::transcript;
use crate::llm::transcript::Part;
use crate::llm::transcript::Turn;

/// The provider name in the traces of an agent's replies.
pub(crate) const PROVIDER: &str = "coding-agent";
const DONE: &str = "Done.";
const STEP_WAIT: Duration = Duration::from_secs(30 * 60);

/// How dotori starts the agent that carries its conversation.
#[derive(Clone, Debug)]
pub struct AgentConfig {
    pub agent: CodingAgent,
    pub program: PathBuf,
    /// The model the agent is asked for. Without one the agent uses its own default.
    pub model: Option<String>,
    /// The folder of the account the agent signs in with, if it has one of its own.
    pub account: Option<PathBuf>,
    /// A folder of dotori's own the agent starts in, where nobody else may write.
    pub folder: PathBuf,
    /// Environment variables the agent must not see.
    pub hidden_env: Vec<String>,
    pub system: String,
}

pub struct AgentModel {
    config: AgentConfig,
    live: Mutex<Option<Live>>,
}

impl std::fmt::Debug for AgentModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentModel")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl AgentModel {
    /// A model on `config.agent`, which must be one that [`CodingAgent::chats`].
    pub fn new(config: AgentConfig) -> Result<Self, String> {
        if !config.agent.chats() {
            return Err(format!(
                "{} cannot carry dotori's conversation",
                config.agent.program()
            ));
        }
        Ok(Self {
            config,
            live: Mutex::new(None),
        })
    }

    async fn reply(&self, request: ModelRequest) -> Result<ModelReply, ModelError> {
        let system = reply::system(&self.config.system, request.context.as_deref());
        let tools = reply::tools(&request.tools);
        let files = files::look(&request, self.room()).await;
        let turns = transcript::build_for_agent(
            &request.conversation,
            &request.attached,
            &files,
            PROVIDER,
            &reply::zone(request.time_zone.as_deref()),
            self.room(),
        );
        let setup = Setup::of(&system, &tools);
        let mut live = self.live.lock().await;
        let step = live
            .as_ref()
            .filter(|live| live.setup == setup)
            .and_then(|live| live.follow(&turns));
        let step = match step {
            Some(step) => step,
            None => {
                *live = None;
                *live = Some(Live::open(&self.config, setup, &system, &tools).await?);
                Step::Prompt(retold(&turns))
            }
        };
        let current = live.as_mut().expect("a session was just opened");
        current.take(step);
        current.sent = turns;
        let next = current.next().await;
        if next.is_err() {
            *live = None;
        }
        next
    }

    async fn summary(&self, request: SummaryRequest) -> Result<String, ModelError> {
        let input = transcript::summary_input(
            request.previous.as_deref(),
            &request.conversation,
            &reply::zone(request.time_zone.as_deref()),
            self.room(),
        );
        let setup = Setup::of(SUMMARY_SYSTEM, &[]);
        let mut live = Live::open(&self.config, setup, SUMMARY_SYSTEM, &[]).await?;
        live.take(Step::Prompt(vec![Piece::Text(input)]));
        loop {
            match live.event().await? {
                Event::Called { answer, .. } => {
                    let _ = answer.send(Err(String::from("This task has no tools.")));
                }
                Event::Ended(text) => {
                    let text = text.map_err(ModelError::other)?;
                    let text = text.trim();
                    if text.is_empty() {
                        return Err(ModelError::other("the agent wrote no summary"));
                    }
                    return Ok(text.to_owned());
                }
            }
        }
    }

    async fn task_answer(&self, request: TaskRequest) -> Result<String, ModelError> {
        let tools = [request.tool.clone()];
        let setup = Setup::of(&request.instructions, &tools);
        let mut live = Live::open(&self.config, setup, &request.instructions, &tools).await?;
        live.take(Step::Prompt(vec![Piece::Text(request.input)]));
        loop {
            match live.event().await? {
                Event::Called {
                    name,
                    input,
                    answer,
                } if name == request.tool.name.as_str() => {
                    let _ = answer.send(Ok(Given::from(DONE)));
                    return Ok(input.to_string());
                }
                Event::Called { answer, .. } => {
                    let _ = answer.send(Err(String::from("No such tool.")));
                }
                Event::Ended(ended) => {
                    ended.map_err(ModelError::other)?;
                    return Err(ModelError::other(format!(
                        "the agent did not call {}",
                        request.tool.name
                    )));
                }
            }
        }
    }
}

impl Model for AgentModel {
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        Box::pin(self.reply(request))
    }

    fn summarize(&self, request: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        Box::pin(self.summary(request))
    }

    fn task(&self, request: TaskRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        Box::pin(self.task_answer(request))
    }

    fn restarts_when_dropped(&self) -> bool {
        true
    }

    fn room(&self) -> Room {
        Room::DEFAULT
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Setup(String);

impl Setup {
    fn of(system: &str, tools: &[ToolSpec]) -> Self {
        let mut told = String::from(system);
        for tool in tools {
            told.push('\0');
            told.push_str(tool.name.as_str());
            told.push('\0');
            told.push_str(&tool.description);
            told.push('\0');
            told.push_str(&tool.input_schema);
        }
        Self(told)
    }
}

enum Event {
    /// It called one of dotori's tools and waits for `answer`.
    Called {
        name: String,
        input: Value,
        answer: oneshot::Sender<Result<Given, String>>,
    },
    /// Its turn ended, with its last words or why it failed.
    Ended(Result<String, String>),
}

#[derive(Debug, PartialEq)]
enum Step {
    /// A new turn for an agent that is waiting.
    Prompt(Vec<Piece>),
    /// The results of the calls the agent waits on, each with its id, and the notes and pictures
    /// it gets with them.
    Answer {
        results: Vec<(String, Result<String, String>)>,
        notes: Vec<String>,
        pictures: Vec<Arc<Picture>>,
    },
}

struct Held {
    id: String,
    answer: oneshot::Sender<Result<Given, String>>,
}

struct Live {
    setup: Setup,
    sent: Vec<Turn>,
    held: Vec<Held>,
    busy: bool,
    later: Vec<Piece>,
    ended: bool,
    prompts: mpsc::UnboundedSender<Vec<Piece>>,
    events: mpsc::UnboundedReceiver<Event>,
    _tasks: Vec<Aborted>,
}

struct Opened {
    agent: CodingAgent,
    files: Option<ChatFiles>,
    protocol: Protocol,
    folder: PathBuf,
    model: Option<String>,
    system: String,
    server: Arc<Server>,
}

struct Aborted(JoinHandle<()>);

impl Drop for Aborted {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Live {
    async fn open(
        config: &AgentConfig,
        setup: Setup,
        system: &str,
        tools: &[ToolSpec],
    ) -> Result<Self, ModelError> {
        let failed = |why: String| ModelError::other(why);
        if !config.program.is_file() {
            return Err(ModelError {
                failure: Failure::NoAgent,
                detail: format!("{} is not on this PC", config.agent.program()),
            });
        }
        if !config.agent.chats() {
            return Err(failed(format!("{} cannot chat", config.agent.program())));
        }
        let protocol = config.agent.protocol();
        let (said, events) = mpsc::unbounded_channel();
        let bridges: Vec<Arc<dyn Tool>> = tools
            .iter()
            .map(|spec| Bridge::tool(spec, said.clone()))
            .collect::<Result<_, _>>()
            .map_err(failed)?;
        let token = Secret::new(token().map_err(failed)?);
        let server = Arc::new(Server::new(token.clone(), bridges.clone()));
        let mut tasks = Vec::new();
        let mut address = None;
        if protocol == Protocol::Acp {
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .map_err(|error| failed(format!("cannot serve dotori's tools: {error}")))?;
            let port = listener
                .local_addr()
                .map_err(|error| failed(error.to_string()))?
                .port();
            let served = Server::new(token.clone(), bridges);
            tasks.push(Aborted(tokio::spawn(served.serve(listener))));
            address = Some(McpAddress {
                url: format!("http://127.0.0.1:{port}/mcp"),
                token,
                tools: tools.iter().map(|tool| tool.name.to_string()).collect(),
            });
        }
        let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
        let ChatStart {
            arguments,
            env,
            folder,
            files,
        } = chat_start(
            config.agent,
            &config.folder,
            system,
            &names,
            address.as_ref(),
            config.model.as_deref(),
        )
        .map_err(failed)?;
        let mut running = Launch {
            agent: config.agent,
            program: &config.program,
            folder: &folder,
            account: config.account.as_deref(),
            sandbox: None,
            hidden_env: &config.hidden_env,
            mcp: None,
            instructions: None,
            arguments,
            env,
        }
        .start()
        .await
        .map_err(failed)?;
        let (reader, writer) = running
            .talk()
            .ok_or_else(|| failed(String::from("the agent has no input or output")))?;
        let opened = Opened {
            agent: config.agent,
            files,
            protocol,
            folder,
            model: config.model.clone(),
            system: system.to_owned(),
            server,
        };
        Ok(Self::over(
            setup,
            opened,
            reader,
            writer,
            Some(running),
            said,
            events,
            tasks,
        ))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the parts of one session, each used once"
    )]
    fn over<R, W>(
        setup: Setup,
        opened: Opened,
        reader: R,
        writer: W,
        mut running: Option<Running>,
        said: mpsc::UnboundedSender<Event>,
        events: mpsc::UnboundedReceiver<Event>,
        mut tasks: Vec<Aborted>,
    ) -> Self
    where
        R: AsyncBufRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (prompts, mut asked) = mpsc::unbounded_channel::<Vec<Piece>>();
        tasks.push(Aborted(tokio::spawn(async move {
            let failed = async |running: &mut Option<Running>, ended: Ended| {
                let why = reason(ended);
                match running {
                    Some(running) => running.failed(why).await,
                    None => why,
                }
            };
            let Opened {
                agent,
                files: _files,
                protocol,
                folder,
                model,
                system,
                server,
            } = opened;
            let name = agent.program();
            let mut wire = Wire::new(name, reader, writer, protocol, None);
            let opening = Opening {
                agent,
                folder: &folder,
                mcp: None,
                mcp_in_settings: false,
                outbox: None,
                model: protocol_model(agent, model.as_deref()),
                system: (protocol == Protocol::Codex).then_some(system.as_str()),
                only: (protocol != Protocol::Acp).then_some(&server),
                resume: None,
                auto_mode: false,
                skip_permissions: false,
            };
            let mut session = match Session::open(protocol, &mut wire, &opening, &Refuse).await {
                Ok(session) => session,
                Err(ended) => {
                    let why = failed(&mut running, ended).await;
                    let _ = said.send(Event::Ended(Err(why)));
                    return;
                }
            };
            while let Some(prompt) = asked.recv().await {
                match session.prompt(&mut wire, &prompt, &Refuse).await {
                    Ok(text) => {
                        let _ = said.send(Event::Ended(Ok(text)));
                    }
                    Err(ended) => {
                        let why = failed(&mut running, ended).await;
                        let _ = said.send(Event::Ended(Err(why)));
                        return;
                    }
                }
            }
        })));
        Self {
            setup,
            sent: Vec::new(),
            held: Vec::new(),
            busy: false,
            later: Vec::new(),
            ended: false,
            prompts,
            events,
            _tasks: tasks,
        }
    }

    fn follow(&self, turns: &[Turn]) -> Option<Step> {
        let (Turn::User(heard), earlier) = self.sent.split_last()? else {
            return None;
        };
        let count = earlier.len();
        if turns.get(..count)? != earlier {
            return None;
        }
        let Turn::User(now) = turns.get(count)? else {
            return None;
        };
        let grown = now.strip_prefix(heard.as_slice())?;
        let after = &turns[count + 1..];
        if self.held.is_empty() {
            if self.busy || !after.is_empty() || grown.is_empty() {
                return None;
            }
            return grown
                .iter()
                .map(|part| match part {
                    Part::Result(_) => None,
                    part => Some(piece(part)),
                })
                .collect::<Option<Vec<_>>>()
                .map(Step::Prompt);
        }
        let [Turn::Assistant(said), Turn::User(parts)] = after else {
            return None;
        };
        let called: Vec<&str> = said.calls.iter().map(|call| call.id.as_str()).collect();
        let held: Vec<&str> = self.held.iter().map(|held| held.id.as_str()).collect();
        if !grown.is_empty() || !called.iter().all(|id| held.contains(id)) {
            return None;
        }
        let mut results = Vec::new();
        let mut notes = Vec::new();
        let mut pictures = Vec::new();
        for part in parts {
            match part {
                Part::Result(outcome) if held.contains(&outcome.id.as_str()) => {
                    let text = outcome.shown().into_owned();
                    results.push((
                        outcome.id.clone(),
                        if outcome.failed { Err(text) } else { Ok(text) },
                    ));
                }
                Part::Result(outcome) => notes.push(transcript::result_note(outcome)),
                Part::Note(text) => notes.push(text.clone()),
                Part::Image(picture) => pictures.push(Arc::clone(picture)),
            }
        }
        if results.len() != held.len() {
            return None;
        }
        Some(Step::Answer {
            results,
            notes,
            pictures,
        })
    }

    fn take(&mut self, step: Step) {
        match step {
            Step::Prompt(prompt) => {
                self.busy = true;
                let _ = self.prompts.send(prompt);
            }
            Step::Answer {
                results,
                notes,
                pictures,
            } => {
                let last = results.len().checked_sub(1);
                let shows = results.iter().rposition(|(_, result)| result.is_ok());
                let mut unheard = notes;
                let mut unseen = pictures;
                for (at, (held, (_, mut result))) in self.held.drain(..).zip(results).enumerate() {
                    let carries = Some(at) == last;
                    if carries {
                        let (Ok(text) | Err(text)) = &mut result;
                        for note in &unheard {
                            text.push_str("\n\n");
                            text.push_str(note);
                        }
                    }
                    let shown = Some(at) == shows;
                    let given = result.map(|text| Given {
                        text,
                        pictures: unseen
                            .iter()
                            .filter(|_| shown)
                            .map(|picture| picture.path.clone())
                            .collect(),
                    });
                    if held.answer.send(given).is_ok() {
                        if carries {
                            unheard.clear();
                        }
                        if shown {
                            unseen.clear();
                        }
                    }
                }
                self.later.extend(unheard.into_iter().map(Piece::Text));
                self.later
                    .extend(unseen.iter().map(|picture| image(picture)));
            }
        }
    }

    async fn event(&mut self) -> Result<Event, ModelError> {
        tokio::time::timeout(STEP_WAIT, self.events.recv())
            .await
            .map_err(|_| {
                ModelError::other(format!(
                    "the agent said nothing for {} minutes",
                    STEP_WAIT.as_secs() / 60
                ))
            })?
            .ok_or_else(|| ModelError::other("the agent stopped"))
    }

    async fn next(&mut self) -> Result<ModelReply, ModelError> {
        loop {
            match self.event().await? {
                Event::Called {
                    name,
                    input,
                    answer,
                } => {
                    let id = format!("agent-{}", uuid::Uuid::now_v7().simple());
                    let decided = reply::decide(vec![Use {
                        id: id.clone(),
                        name,
                        input: input.to_string(),
                    }]);
                    if let Some(rejected) = decided.rejected.into_iter().next() {
                        self.ended |= rejected.ended;
                        let _ = answer.send(if rejected.ended {
                            Ok(Given {
                                text: rejected.detail,
                                pictures: Vec::new(),
                            })
                        } else {
                            Err(rejected.detail)
                        });
                        continue;
                    }
                    self.held.push(Held { id, answer });
                    return Ok(ModelReply {
                        actions: decided.actions,
                        more: decided.more,
                        trace: Some(trace(decided.ids)),
                        unsent: None,
                    });
                }
                Event::Ended(Ok(text)) => {
                    self.busy = false;
                    self.held.clear();
                    let ended = std::mem::take(&mut self.ended);
                    if !self.later.is_empty() {
                        let later = std::mem::take(&mut self.later);
                        self.take(Step::Prompt(later));
                        continue;
                    }
                    let text = text.trim();
                    return Ok(ModelReply {
                        actions: Vec::new(),
                        more: false,
                        trace: None,
                        unsent: (!text.is_empty()).then(|| Unsent {
                            text: text.to_owned(),
                            ended,
                        }),
                    });
                }
                Event::Ended(Err(why)) => return Err(ModelError::other(why)),
            }
        }
    }
}

fn retold(turns: &[Turn]) -> Vec<Piece> {
    let mut prompt: Vec<Piece> = transcript::retold(turns)
        .map(Piece::Text)
        .into_iter()
        .collect();
    if let Some(Turn::User(parts)) = turns.last() {
        prompt.extend(parts.iter().map(|part| match part {
            Part::Result(outcome) => Piece::Text(transcript::result_note(outcome)),
            part => piece(part),
        }));
    }
    prompt
}

fn piece(part: &Part) -> Piece {
    match part {
        Part::Image(picture) => image(picture),
        Part::Note(text) => Piece::Text(text.clone()),
        Part::Result(outcome) => Piece::Text(transcript::result_note(outcome)),
    }
}

fn image(picture: &Picture) -> Piece {
    Piece::Image {
        media_type: picture.media_type.to_owned(),
        data: picture.data.clone(),
    }
}

fn trace(ids: Vec<String>) -> ModelTrace {
    let trace = Trace {
        raw: RawValue::from_string(String::from("null")).expect("null is JSON"),
        ids,
        rejected: Vec::new(),
    };
    ModelTrace {
        provider: String::from(PROVIDER),
        data: serde_json::to_string(&trace).expect("a trace is JSON"),
    }
}

fn reason(ended: Ended) -> String {
    match ended {
        Ended::Failed(why) | Ended::NoModel(why) | Ended::Limited { why, .. } => why,
        Ended::Stuck => String::from("the agent got stuck"),
    }
}

fn token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| format!("no random source: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

struct Refuse;

impl Asker for Refuse {
    fn allow(&self, _ask: PermissionAsk) -> BoxFuture<'_, bool> {
        Box::pin(async { false })
    }
}

struct Bridge {
    name: ToolName,
    description: String,
    schema: Value,
    said: mpsc::UnboundedSender<Event>,
}

impl Bridge {
    fn tool(spec: &ToolSpec, said: mpsc::UnboundedSender<Event>) -> Result<Arc<dyn Tool>, String> {
        let schema = serde_json::from_str(&spec.input_schema).map_err(|error| {
            format!("tool `{}` has an invalid input schema: {error}", spec.name)
        })?;
        Ok(Arc::new(Self {
            name: spec.name.clone(),
            description: spec.description.clone(),
            schema,
            said,
        }))
    }
}

impl Tool for Bridge {
    fn name(&self) -> ToolName {
        self.name.clone()
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn input_schema(&self) -> Value {
        self.schema.clone()
    }

    fn marks_next(&self) -> bool {
        true
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(async move {
            let (answer, answered) = oneshot::channel();
            self.said
                .send(Event::Called {
                    name: self.name.as_str().to_owned(),
                    input: arguments,
                    answer,
                })
                .map_err(|_| String::from("dotori is not listening"))?;
            answered
                .await
                .unwrap_or_else(|_| Err(String::from("dotori did not run this call")))
        })
    }
}

#[cfg(test)]
#[path = "agent.test.rs"]
mod tests;
