//! The file, document and shell tools on whichever of the owner's PCs a call names in `pc`. The PC that
//! runs the main session moves, so it says nothing of which PC the owner is talking about: while
//! the owner has more than one PC, a call that names none does nothing. A call for another PC
//! goes there by a number drawn at random and is said again until that PC answers. That PC does
//! it once however often it hears it, with its own folder, reach and sandbox, and only for the PC
//! that runs the main session. Another PC gets no answer to a new call, since the main session may
//! have just moved there and its next word may come once this PC knows; it still hears how the
//! calls it made before the main session left it ended. What the rules say of a call is asked of
//! the PC it works on too, since only that PC can tell where a path really leads.
//!
//! The tools of the connectors that work on one PC alone go the same way. Which PCs have them is
//! kept by [`PcConnectors`].

use std::collections::HashMap;
use std::collections::VecDeque;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;

use dotori_connectors::attachment::AttachmentForm;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::tool::basic;
use dotori_connectors::tool::basic::BasicTools;
use dotori_connectors::tool::basic::READ_FILE;
use dotori_connectors::tool::basic::RUN_SHELL;
use dotori_connectors::tool::document::READ_DOCUMENT;
use dotori_core::BoxFuture;
use dotori_core::lock::locked;
use dotori_core::message::Attachment;
use dotori_core::tool::Ends;
use dotori_core::tool::Running;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_mcp::Given;
use dotori_mcp::SAVED;
use dotori_mcp::ToolFuture;
use dotori_mcp::browser::SCREENSHOT;
use dotori_mcp::daemon_channel::Called;
use dotori_mcp::daemon_channel::Connectors;
use dotori_mcp::daemon_channel::Listed;
use dotori_mcp::picture;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::sync::oneshot;
use tokio::task::AbortHandle;
use tokio::time;
use tokio::time::Instant;

use crate::browser_route::RunsJob;
use crate::file_relay::FileRelay;
use crate::judge::Ground;
use crate::judge::Looked;
use crate::main_session::Linked;
use crate::pc_connectors;
use crate::pc_connectors::Asker;
use crate::pc_connectors::Goes;
use crate::pc_connectors::Holder;
use crate::pc_connectors::PcConnectors;
use crate::pc_connectors::Source;
use crate::pc_files;
use crate::pc_files::Missing;
use crate::places;
use crate::places::Place;
use crate::settings::Ask;
use crate::settings::Asked as Policy;
use crate::tool_place::Works;
use crate::tool_place::asks_with_files;
use crate::tool_place::works;

const ASK: &str = "pc_tool_ask";
const TOOK: &str = "pc_tool_took";
const ANSWER: &str = "pc_tool_answer";
const DROP: &str = "pc_tool_drop";
const AGAIN: Duration = Duration::from_secs(3);
const SILENT: Duration = Duration::from_secs(20);
const LOOK_EVERY: Duration = Duration::from_secs(1);
const UNKNOWN: &str = "that PC's dotori does not know this kind of call";
const TOO_OLD: &str =
    "that PC's dotori is too old for this call; the owner has to update dotori there first";
const JOBS_KEPT: usize = 256;
const SUB_SESSION: &str = "sub_session";
const UNDER: &str = "under";
const WAITS: &str = "waits_for_end";
const TAKEN_AWAY: &str = "the owner took away the PC this command ran on, so it is not known how \
                          it ended";
const ASK_AGAIN: Duration = Duration::from_secs(5);
const KEPT_THERE: &str = "You have not seen this picture, because that PC's dotori is too old to \
                          show it to you; the owner has to update dotori there first. Do not \
                          describe it.";
const SOMETHING_ELSE: &str = "the other PC answered something else";
const RULE_CHANGED: &str = "Nothing was done, because the owner changed this connector or when it \
                            asks them on that PC just now. Make the call again.";

/// Whether `name` is a tool that works on the PC its call names in `pc`.
pub(crate) fn on_a_pc(name: &str) -> bool {
    works(name) == Some(Works::There)
}

fn may_name_a_pc(name: &str) -> bool {
    works(name) == Some(Works::ThereOrHere)
}

/// The secrets of the vault `call` gives the command it runs, by name.
pub(crate) fn asked_of_vault(call: &ToolCall) -> Vec<String> {
    if call.name == RUN_SHELL {
        basic::asked_of_vault(&call.input)
    } else {
        Vec::new()
    }
}

/// The PC `call` names in `pc`, if it names one.
pub(crate) fn named_in(call: &ToolCall) -> Option<String> {
    #[derive(Deserialize)]
    struct Named {
        pc: Option<String>,
    }
    serde_json::from_str::<Named>(&call.input)
        .ok()?
        .pc
        .filter(|pc| !pc.trim().is_empty())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum What {
    /// What the rules of that PC say of the call.
    Look,
    Run,
    /// Look at the file at the path in the input and give it to the PCs that fetch it.
    Lend,
    /// Fetch the file at the path in the input from the PC it names.
    Keep,
    /// How a command that PC left running ended, by the id in the input. Any of the owner's PCs
    /// may ask, since the main session may have moved while the command ran.
    End,
    /// Like `Run`, for a command that gets something from the vault. A PC whose dotori is too old
    /// to give it refuses this, where it would run a plain call without it.
    RunWithVault,
}

#[derive(Serialize, Deserialize)]
struct KeepInput {
    from: String,
    path: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Answer {
    Looked(Looked),
    /// The file asked for, as it is on that PC.
    File(AttachmentForm),
    Ran {
        text: String,
        next: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        running: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files: Option<Vec<AttachmentForm>>,
    },
    Failed {
        text: String,
        next: Option<String>,
    },
}

#[derive(Debug, Serialize, Deserialize)]
struct Under {
    ask: Ask,
    bound: String,
}

struct Waiting {
    pc: String,
    answer: Option<oneshot::Sender<Answer>>,
    taken: bool,
    heard: Instant,
}

enum Job {
    Running(AbortHandle),
    Done(Value),
    Dropped,
}

type JobKey = (String, u64);

#[derive(Default)]
struct Jobs {
    known: HashMap<JobKey, Job>,
    order: VecDeque<JobKey>,
}

impl Jobs {
    fn put(&mut self, key: JobKey, job: Job) {
        if self.known.insert(key.clone(), job).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > JOBS_KEPT {
            let Some(at) = self
                .order
                .iter()
                .position(|key| !matches!(self.known.get(key), Some(Job::Running(_))))
            else {
                return;
            };
            if let Some(key) = self.order.remove(at) {
                self.known.remove(&key);
            }
        }
    }
}

/// The file, document and shell tools of this PC and the tools of its own connectors, and the way to those
/// of the linked PCs.
pub(crate) struct PcTools {
    basic: BasicTools,
    ground: Ground,
    name: String,
    linked: OnceLock<Linked>,
    waiting: Mutex<HashMap<u64, Waiting>>,
    jobs: Mutex<Jobs>,
    silent: Duration,
    connectors: PcConnectors,
    source: OnceLock<Arc<Source>>,
    runs_job: OnceLock<RunsJob>,
    relay: OnceLock<Arc<FileRelay>>,
    missing: Mutex<Missing>,
}

impl PcTools {
    /// `basic` does the calls for this PC, which the owner calls `name`, and `ground` is what its
    /// rules go by.
    pub(crate) fn new(basic: BasicTools, ground: Ground, name: String) -> Self {
        Self {
            basic,
            ground,
            name,
            linked: OnceLock::new(),
            waiting: Mutex::default(),
            jobs: Mutex::default(),
            silent: SILENT,
            connectors: PcConnectors::default(),
            source: OnceLock::new(),
            runs_job: OnceLock::new(),
            relay: OnceLock::new(),
            missing: Mutex::default(),
        }
    }

    /// Moves files between the PCs through `relay` from now on.
    pub(crate) fn move_files_with(&self, relay: Arc<FileRelay>) {
        let _ = self.relay.set(relay);
    }

    pub(crate) fn linked(&self) -> Option<&Linked> {
        self.linked.get()
    }

    pub(crate) fn relay(&self) -> Option<&Arc<FileRelay>> {
        self.relay.get()
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn missing(&self) -> &Mutex<Missing> {
        &self.missing
    }

    /// Reaches the other PCs through `linked` from now on.
    pub(crate) fn link(&self, linked: Linked) {
        let _ = self.linked.set(linked);
    }

    /// Takes the calls of another PC's sub-session from now on while `runs_job` says that PC runs
    /// a delegated job.
    pub(crate) fn serve_jobs(&self, runs_job: RunsJob) {
        let _ = self.runs_job.set(runs_job);
    }

    /// Reads the connectors that work on this PC alone from `source`, and runs their tools with
    /// it. Until it is dropped, the future tells the linked PCs each time they change.
    pub(crate) async fn share_connectors(self: Arc<Self>, source: Source) {
        let _ = self.source.set(Arc::new(source));
        loop {
            self.look_at_connectors().await;
            time::sleep(LOOK_EVERY).await;
        }
    }

    async fn look_at_connectors(self: &Arc<Self>) {
        let tools = Arc::clone(self);
        let looked = tokio::task::spawn_blocking(move || {
            if let Some(source) = tools.source.get() {
                tools.connectors.look(source, tools.linked.get());
            }
        });
        if let Err(error) = looked.await {
            eprintln!("dotori: the connectors of this PC alone cannot be read: {error}");
        }
    }

    /// The connectors of the owner's other PCs that work there alone, by the PC's name.
    pub(crate) fn connectors_elsewhere(&self) -> Vec<(String, Vec<pc_connectors::Connector>)> {
        let Some(linked) = self.linked.get() else {
            return Vec::new();
        };
        self.connectors
            .elsewhere(linked)
            .into_iter()
            .map(|(key, connectors)| (linked.hub.name_of(&key), connectors))
            .collect()
    }

    /// The tools of the other PCs' connectors that a sub-session here has.
    pub(crate) fn for_sub_sessions(&self) -> Vec<ToolSpec> {
        self.linked.get().map_or_else(Vec::new, |linked| {
            self.connectors
                .listed(linked, Asker::SubSession, Vec::new())
        })
    }

    /// Runs a call a sub-session here made to a tool of [`PcTools::for_sub_sessions`].
    pub(crate) async fn run_for_sub_session(
        &self,
        call: ToolCall,
    ) -> Result<ToolOutput, ToolError> {
        let goes = match self.linked.get() {
            Some(linked) => self
                .connectors
                .place(linked, Asker::SubSession, &call, || false)?,
            None => Goes::Here,
        };
        match goes {
            Goes::There(holder) => self.run_there(&holder, Asker::SubSession, call).await,
            Goes::Here => Err(ToolError::new(format!(
                "no other PC has the tool `{}` now",
                call.name
            ))),
        }
    }

    fn goes(&self, call: &ToolCall) -> Result<Goes, ToolError> {
        let Some(linked) = self.linked.get() else {
            return Ok(Goes::Here);
        };
        self.connectors.place(linked, Asker::Main, call, || {
            self.source.get().is_some_and(|source| {
                source
                    .tools
                    .specs()
                    .iter()
                    .any(|spec| spec.name.as_str() == call.name)
            })
        })
    }

    fn holder(&self, call: &ToolCall) -> Option<Holder> {
        match self.goes(call) {
            Ok(Goes::There(holder)) => Some(*holder),
            _ => None,
        }
    }

    /// Which calls ask the owner on the PC `call` goes to, when it goes to a connector there.
    pub(crate) fn asked_there(&self, call: &ToolCall) -> Option<Policy> {
        let holder = self.holder(call)?;
        let mut asked = Policy::default();
        asked.add_prefix(holder.ask, call.name.clone());
        Some(asked)
    }

    /// The name of the PC whose connector `call` goes to, when that is another PC or the call
    /// says which one it is for.
    pub(crate) fn connector_pc(&self, call: &ToolCall) -> Option<String> {
        let linked = self.linked.get()?;
        match self.goes(call).ok()? {
            Goes::There(holder) => Some(linked.hub.name_of(&holder.pc)),
            Goes::Here if call.name.contains("__") => {
                pc_connectors::named_in(&call.input).map(|_| linked.hub.name_of(&linked.own))
            }
            Goes::Here => None,
        }
    }

    /// What `call` goes to now, when it is to a connector that works on one PC alone. It reads the
    /// same wherever the main session runs.
    pub(crate) async fn bound(self: &Arc<Self>, call: &ToolCall) -> Option<String> {
        let linked = self.linked.get()?;
        match self.goes(call) {
            Ok(Goes::There(holder)) => Some(holder.bound()),
            Ok(Goes::Here) => {
                self.look_at_connectors().await;
                let (connector, tool) = self.connectors.own(&call.name)?;
                Some(pc_connectors::bound(&linked.own, &connector.made, &tool))
            }
            Err(_) => Some(String::new()),
        }
    }

    async fn run_there(
        &self,
        holder: &Holder,
        asker: Asker,
        call: ToolCall,
    ) -> Result<ToolOutput, ToolError> {
        if let Some(linked) = self.linked.get() {
            holder.reached(linked)?;
        }
        let call = pc_connectors::without_pc(call);
        let asked = self.ask(&holder.pc, What::Run, &call, asker, Some(holder));
        self.ran(&holder.pc, asked.await)
    }

    fn place(&self, call: &ToolCall) -> Result<Place, String> {
        self.place_at(named_in(call).as_deref())
    }

    /// What the owner calls the PC named `pc`, when it is another one of theirs, reached now or not.
    pub(crate) fn another_pc(&self, pc: &str) -> Option<String> {
        let linked = self.linked.get()?;
        let known = places::known(linked, pc)?;
        (known.public_key != linked.own).then_some(known.name)
    }

    /// The PC named `pc`, or this one when none is.
    pub(crate) fn place_at(&self, pc: Option<&str>) -> Result<Place, String> {
        match pc {
            Some(pc) if self.linked.get().is_none() && places::same_name(pc, &self.name) => {
                Ok(Place::Here)
            }
            Some(pc) => places::named(self.linked.get(), pc),
            None => Ok(Place::Here),
        }
    }

    /// The PC `call` names, which it must while the owner has more than one.
    pub(crate) fn place_named(&self, call: &ToolCall) -> Result<Place, ToolError> {
        if named_in(call).is_none()
            && let Some(linked) = self.linked.get()
            && !linked.hub.approved().is_empty()
        {
            return Err(places::unsaid(linked).into());
        }
        self.place(call).map_err(ToolError::new)
    }

    fn refuses_place(&self, call: &ToolCall) -> Option<ToolError> {
        let input: Value = serde_json::from_str(&call.input).unwrap_or_default();
        let of_one_pc = input.get("path").is_some_and(|path| !path.is_null())
            || (call.name == SCREENSHOT
                && input["url"]
                    .as_str()
                    .is_some_and(dotori_mcp::on_this_machine));
        if of_one_pc {
            self.place_named(call).err()
        } else {
            self.place(call).map_err(ToolError::new).err()
        }
    }

    /// What `call` asks of the vault, each with its name and hosts, or why it gets nothing. Every PC
    /// of the owner keeps the same vault, so this one answers for the PC the call names.
    pub(crate) fn lent(&self, call: &ToolCall) -> Result<Vec<Value>, Told> {
        let names = asked_of_vault(call);
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let Some(vault) = &self.basic.vault else {
            return Err(Told::from("commands get nothing from the vault here"));
        };
        names
            .iter()
            .map(|name| {
                let lent = vault.lend(name)?;
                Ok(json!({ "name": name, "id": lent.id, "hosts": lent.hosts }))
            })
            .collect()
    }

    /// What the rules of the PC `call` works on say of it.
    pub(crate) async fn look(&self, call: &ToolCall) -> Result<Looked, String> {
        let place = match self.holder(call) {
            Some(holder) => Place::There(holder.pc),
            None if on_a_pc(&call.name) => self.place(call)?,
            None => Place::Here,
        };
        match place {
            Place::Here => Ok(self.ground.look(call)),
            Place::There(key) => match self.ask(&key, What::Look, call, Asker::Main, None).await? {
                Answer::Looked(looked) => Ok(looked),
                Answer::Failed { text, .. } => Err(text),
                Answer::Ran { .. } | Answer::File(_) => Err(String::from(SOMETHING_ELSE)),
            },
        }
    }

    /// Asks the PC with `key` to look at its file at `path` and give it to the PCs that fetch it.
    pub(crate) async fn ask_to_lend(&self, key: &str, path: &str) -> Result<Attachment, ToolError> {
        let input = json!({ "path": path });
        self.ask_for_file(key, What::Lend, input).await
    }

    /// Asks the PC with the key `to` to copy the file at `path` of the PC `from` to itself.
    pub(crate) async fn ask_to_keep(
        &self,
        to: &str,
        from: &str,
        path: &str,
    ) -> Result<Attachment, ToolError> {
        let input = json!(KeepInput {
            from: from.to_owned(),
            path: path.to_owned(),
        });
        self.ask_for_file(to, What::Keep, input).await
    }

    async fn ask_for_file(
        &self,
        key: &str,
        what: What,
        input: Value,
    ) -> Result<Attachment, ToolError> {
        let call = ToolCall {
            id: ToolCallId::new("file"),
            name: String::new(),
            input: input.to_string(),
        };
        let answered = self.ask(key, what, &call, Asker::Main, None).await;
        match answered.map_err(ToolError::new)? {
            Answer::File(file) => Ok(file.into_attachment()),
            Answer::Failed { text, next } => Err(ToolError { detail: text, next }),
            Answer::Ran { .. } | Answer::Looked(_) => {
                Err(ToolError::new(String::from(SOMETHING_ELSE)))
            }
        }
    }

    async fn run_where_named(
        &self,
        call: ToolCall,
        rest: &dyn Toolbox,
    ) -> Result<ToolOutput, ToolError> {
        let place = self.place(&call).map_err(ToolError::new)?;
        let key = place.at();
        let ran = match &key {
            None => rest.run(pc_files::without_pc(call)).await,
            Some(key) => {
                let picture = call.name == SCREENSHOT;
                let asked = self.ask(key, What::Run, &call, Asker::Main, None).await;
                match picture {
                    true => self.captured(key, asked),
                    false => self.ran(key, asked),
                }
            }
        };
        let Some(linked) = self
            .linked
            .get()
            .filter(|linked| !linked.hub.approved().is_empty())
        else {
            return ran;
        };
        let mut output = ran?;
        if output.text.contains(SAVED) {
            let pc = linked.hub.name_of(key.as_deref().unwrap_or(&linked.own));
            let at = format!("The file is on {pc}. Name that PC with its path.");
            output.add_next(&at);
        }
        Ok(output)
    }

    async fn run_basic(
        &self,
        call: &ToolCall,
        waits_for_end: bool,
    ) -> Result<ToolOutput, ToolError> {
        if matches!(call.name.as_str(), READ_FILE | READ_DOCUMENT)
            && let Ok(input) = serde_json::from_str::<Value>(&call.input)
            && let Some(path) = input["path"].as_str()
        {
            self.fill_in(path).await;
        }
        if waits_for_end {
            self.basic.run_going_on(call).await
        } else {
            self.basic.run(call).await
        }
    }

    async fn run(&self, call: ToolCall) -> Result<ToolOutput, ToolError> {
        match self.place(&call).map_err(ToolError::new)? {
            Place::Here => {
                let own = self.linked.get().map(|linked| linked.own.clone());
                Ok(on_pc(self.run_basic(&call, true).await?, own))
            }
            Place::There(key) => {
                let what = if asked_of_vault(&call).is_empty() {
                    What::Run
                } else {
                    What::RunWithVault
                };
                let asked = self.ask(&key, what, &call, Asker::Main, None).await;
                self.ran(&key, asked)
            }
        }
    }

    /// Ends the commands this PC left running, as dotori quits here.
    pub(crate) async fn end_commands(&self) {
        self.basic.commands.end_with_dotori().await;
    }

    async fn ended_here(&self, id: &str) -> Result<ToolOutput, ToolError> {
        let ended = self.basic.commands.end_of(id).await;
        ended.map(ToolOutput::from).map_err(ToolError::from)
    }

    async fn end_there(
        &self,
        linked: &Linked,
        pc: &str,
        id: &str,
    ) -> Result<ToolOutput, ToolError> {
        let call = ToolCall {
            id: ToolCallId::new("end"),
            name: String::from(RUN_SHELL),
            input: json!({ "id": id }).to_string(),
        };
        loop {
            match self.ask(pc, What::End, &call, Asker::Main, None).await {
                Err(_) if !linked.hub.approved().iter().any(|key| key == pc) => {
                    return Err(ToolError::new(String::from(TAKEN_AWAY)));
                }
                Err(why) if why != TOO_OLD => time::sleep(ASK_AGAIN).await,
                answered => return self.ran(pc, answered),
            }
        }
    }

    async fn ask(
        &self,
        pc: &str,
        what: What,
        call: &ToolCall,
        asker: Asker,
        holder: Option<&Holder>,
    ) -> Result<Answer, String> {
        let linked = self
            .linked
            .get()
            .ok_or_else(|| String::from("no other PC is linked now"))?;
        let id = uuid::Uuid::now_v7().as_u64_pair().1;
        let (answer, mut answered) = oneshot::channel();
        locked(&self.waiting).insert(
            id,
            Waiting {
                pc: pc.to_owned(),
                answer: Some(answer),
                taken: false,
                heard: Instant::now(),
            },
        );
        let _asked = Asked {
            tools: self,
            linked,
            pc,
            id,
        };
        let mut asked = json!({
            "kind": ASK,
            "id": id,
            "what": what,
            "tool": call.name,
            "input": call.input,
        });
        if asker == Asker::SubSession {
            asked[SUB_SESSION] = Value::Bool(true);
        }
        if call.name == RUN_SHELL {
            asked[WAITS] = Value::Bool(true);
        }
        if let Some(holder) = holder {
            asked[UNDER] = json!(Under {
                ask: holder.ask,
                bound: holder.bound(),
            });
        }
        loop {
            linked.hub.send(pc, asked.clone());
            tokio::select! {
                answer = &mut answered => {
                    return match answer {
                        Ok(Answer::Failed { text, .. }) if text == UNKNOWN => {
                            Err(String::from(TOO_OLD))
                        }
                        answer => answer
                            .map_err(|_| String::from("the other PC stopped answering")),
                    };
                }
                () = time::sleep(AGAIN.min(self.silent)) => {}
            }
            let (taken, silent) = locked(&self.waiting)
                .get(&id)
                .map_or((false, true), |waiting| {
                    (waiting.taken, waiting.heard.elapsed() >= self.silent)
                });
            if silent {
                let name = linked.hub.name_of(pc);
                return Err(if taken && what != What::Look {
                    format!(
                        "{name} took this call and then stopped answering, so it is not known \
                         whether it was done; check before making it again"
                    )
                } else {
                    format!(
                        "{name} did not take this call, as when it just went offline or its \
                         dotori is older than this one"
                    )
                });
            }
        }
    }

    /// Takes another PC's call for this PC, or its answer to such a call, and says whether
    /// `heard` was one.
    pub(crate) fn hear(self: &Arc<Self>, heard: &Heard) -> bool {
        if self.connectors.hear(self.linked.get(), heard) {
            return true;
        }
        let message = &heard.message;
        let kind = message.get("kind").and_then(Value::as_str);
        let Some(kind @ (ASK | TOOK | ANSWER | DROP)) = kind else {
            return false;
        };
        let Some(id) = message.get("id").and_then(Value::as_u64) else {
            return true;
        };
        let key = (heard.public_key.clone(), id);
        match kind {
            ASK => self.take(key, message),
            DROP => {
                let mut jobs = locked(&self.jobs);
                if let Some(Job::Running(running)) = jobs.known.get(&key) {
                    running.abort();
                }
                jobs.put(key, Job::Dropped);
            }
            _ => self.answered(&key, kind, message),
        }
        true
    }

    fn answered(&self, (pc, id): &JobKey, kind: &str, message: &Value) {
        let mut waiting = locked(&self.waiting);
        let Some(waiting) = waiting.get_mut(id).filter(|waiting| waiting.pc == *pc) else {
            return;
        };
        waiting.taken = true;
        waiting.heard = Instant::now();
        if kind == ANSWER
            && let Some(answer) = waiting.answer.take()
        {
            let read = message
                .get("answer")
                .and_then(|answer| Answer::deserialize(answer).ok())
                .unwrap_or_else(|| Answer::Failed {
                    text: String::from("the other PC answered with what could not be read"),
                    next: None,
                });
            let _ = answer.send(read);
        }
    }

    fn take(self: &Arc<Self>, key: JobKey, message: &Value) {
        let Some(linked) = self.linked.get() else {
            return;
        };
        let text = |name: &str| message.get(name).and_then(Value::as_str).unwrap_or("");
        let call = ToolCall {
            id: ToolCallId::new(key.1.to_string()),
            name: text("tool").to_owned(),
            input: text("input").to_owned(),
        };
        let what = message
            .get("what")
            .and_then(|what| What::deserialize(what).ok());
        let asker = match message.get(SUB_SESSION) {
            Some(Value::Bool(true)) => Asker::SubSession,
            _ => Asker::Main,
        };
        let waits_for_end = message.get(WAITS) == Some(&Value::Bool(true));
        let under = message
            .get(UNDER)
            .and_then(|under| Under::deserialize(under).ok());
        let mut jobs = locked(&self.jobs);
        match jobs.known.get(&key) {
            Some(Job::Done(answer)) => {
                linked.hub.send(&key.0, answer.clone());
            }
            Some(Job::Dropped) => {}
            Some(Job::Running(_)) => {
                linked
                    .hub
                    .send(&key.0, json!({ "kind": TOOK, "id": key.1 }));
            }
            None if asker == Asker::Main
                && what != Some(What::End)
                && linked.main_pc().as_deref() != Some(key.0.as_str()) => {}
            None => {
                linked
                    .hub
                    .send(&key.0, json!({ "kind": TOOK, "id": key.1 }));
                let (tools, linked, job) = (Arc::clone(self), linked.clone(), key.clone());
                let running = tokio::spawn(async move {
                    let answer = match asker {
                        Asker::Main => tools.answer(what, call, under, waits_for_end).await,
                        Asker::SubSession => {
                            tools.answer_sub_session(&job.0, what, call, under).await
                        }
                    };
                    let answer = answer_of(job.1, &answer);
                    let mut jobs = locked(&tools.jobs);
                    if matches!(jobs.known.get(&job), Some(Job::Running(_))) {
                        jobs.put(job.clone(), Job::Done(answer.clone()));
                        linked.hub.send(&job.0, answer);
                    }
                });
                jobs.put(key, Job::Running(running.abort_handle()));
            }
        }
    }

    fn has_connector(&self, name: &str) -> bool {
        self.connectors.own(name).is_some()
    }

    async fn run_connector(
        self: &Arc<Self>,
        call: ToolCall,
        under: Option<Under>,
    ) -> Result<ToolOutput, ToolError> {
        self.look_at_connectors().await;
        let (Some(source), Some(linked), Some((connector, tool))) = (
            self.source.get(),
            self.linked.get(),
            self.connectors.own(&call.name),
        ) else {
            return Err(ToolError::new(format!(
                "no connector of that PC has the tool `{}` now",
                call.name
            )));
        };
        let bound = pc_connectors::bound(&linked.own, &connector.made, &tool);
        let still = under.is_some_and(|under| {
            under.bound == bound && (connector.ask.never() || connector.ask == under.ask)
        });
        if !still {
            return Err(ToolError::new(String::from(RULE_CHANGED)));
        }
        source.tools.run(call).await
    }

    async fn answer_sub_session(
        self: &Arc<Self>,
        pc: &str,
        what: Option<What>,
        call: ToolCall,
        under: Option<Under>,
    ) -> Answer {
        let refused = |text: &str| Answer::Failed {
            text: String::from(text),
            next: None,
        };
        let asks_nobody = self
            .connectors
            .own(&call.name)
            .is_some_and(|(connector, _)| connector.ask.never());
        if what != Some(What::Run) || !asks_nobody {
            return refused("a sub-session has no such tool there now");
        }
        match self.runs_job.get() {
            Some(runs_job) if runs_job(pc.to_owned()).await => {
                self.told(self.run_connector(call, under).await)
            }
            _ => {
                refused("only a PC that runs a delegated job may use a connector for a sub-session")
            }
        }
    }

    fn told(&self, ran: Result<ToolOutput, ToolError>) -> Answer {
        match ran {
            Ok(output) => {
                for file in &output.attachments {
                    self.give(&file.path);
                }
                Answer::Ran {
                    text: output.text,
                    next: output.next,
                    running: output.running.map(|running| running.id),
                    files: Some(output.attachments.iter().map(AttachmentForm::of).collect()),
                }
            }
            Err(error) => Answer::Failed {
                text: error.detail,
                next: error.next,
            },
        }
    }

    fn captured(
        &self,
        key: &str,
        answered: Result<Answer, String>,
    ) -> Result<ToolOutput, ToolError> {
        let too_old = matches!(answered, Ok(Answer::Ran { files: None, .. }));
        let mut output = self.ran(key, answered)?;
        if too_old {
            output.add_next(KEPT_THERE);
        }
        Ok(output)
    }

    fn ran(&self, key: &str, answered: Result<Answer, String>) -> Result<ToolOutput, ToolError> {
        match answered.map_err(ToolError::new)? {
            Answer::Ran {
                text,
                next,
                running,
                files,
            } => {
                let pc = self.linked.get().map(|linked| linked.hub.name_of(key));
                let attachments = files.into_iter().flatten().map(|file| Attachment {
                    pc: pc.clone(),
                    ..file.into_attachment()
                });
                Ok(ToolOutput {
                    next,
                    attachments: attachments.collect(),
                    running: running.map(|id| Running {
                        id,
                        pc: Some(key.to_owned()),
                    }),
                    ..ToolOutput::from(text)
                })
            }
            Answer::Failed { text, next } => Err(ToolError { detail: text, next }),
            Answer::Looked(_) | Answer::File(_) => {
                Err(ToolError::new(String::from(SOMETHING_ELSE)))
            }
        }
    }

    async fn brought(&self, mut output: ToolOutput) -> Given {
        let mut pictures = Vec::new();
        for file in std::mem::take(&mut output.attachments) {
            let here = match &file.pc {
                Some(pc) => self.picture(pc, &file).await,
                None => Some(PathBuf::from(&file.path)),
            };
            match here {
                Some(here) => pictures.push(here),
                None => output.add_next(&picture::unseen(Path::new(&file.path))),
            }
        }
        Given {
            text: Told::from(output).text(),
            pictures,
        }
    }

    async fn answer(
        self: &Arc<Self>,
        what: Option<What>,
        call: ToolCall,
        under: Option<Under>,
        waits_for_end: bool,
    ) -> Answer {
        match what {
            Some(What::End) => {
                let input: Value = serde_json::from_str(&call.input).unwrap_or_default();
                let id = input["id"].as_str().unwrap_or_default();
                self.told(self.ended_here(id).await)
            }
            Some(What::Look) if on_a_pc(&call.name) || self.has_connector(&call.name) => {
                Answer::Looked(self.ground.look(&call))
            }
            Some(What::Run | What::RunWithVault) if on_a_pc(&call.name) => {
                self.told(self.run_basic(&call, waits_for_end).await)
            }
            Some(What::Run) if call.name.contains("__") => {
                self.told(self.run_connector(call, under).await)
            }
            Some(What::Run) if may_name_a_pc(&call.name) => match self.source.get() {
                Some(source) => self.told(source.tools.run(pc_files::without_pc(call)).await),
                None => failed(String::from("that PC's dotori is still starting")),
            },
            Some(What::Lend) => {
                let path = serde_json::from_str::<Value>(&call.input)
                    .ok()
                    .and_then(|input| input["path"].as_str().map(str::to_owned))
                    .unwrap_or_default();
                file_answer(self.lend(&path).await)
            }
            Some(What::Keep) => match serde_json::from_str::<KeepInput>(&call.input) {
                Ok(input) => file_answer(self.keep(&input.from, &input.path).await),
                Err(error) => failed(error.to_string()),
            },
            _ => failed(String::from(UNKNOWN)),
        }
    }
}

impl Ends for PcTools {
    fn end_of(&self, running: Running) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            match (&running.pc, self.linked.get()) {
                (Some(pc), Some(linked)) if *pc != linked.own => {
                    self.end_there(linked, pc, &running.id).await
                }
                _ => self.ended_here(&running.id).await,
            }
        })
    }

    fn ended(&self, running: &Running) -> Option<Result<ToolOutput, ToolError>> {
        if let (Some(pc), Some(linked)) = (&running.pc, self.linked.get())
            && *pc != linked.own
        {
            return None;
        }
        let ended = self.basic.commands.ended(&running.id)?;
        Some(ended.map(ToolOutput::from).map_err(ToolError::from))
    }
}

fn on_pc(output: ToolOutput, pc: Option<String>) -> ToolOutput {
    ToolOutput {
        running: output.running.map(|running| Running { pc, ..running }),
        ..output
    }
}

fn failed(text: String) -> Answer {
    Answer::Failed { text, next: None }
}

fn file_answer(found: Result<Attachment, String>) -> Answer {
    found.map_or_else(failed, |file| Answer::File(AttachmentForm::of(&file)))
}

fn answer_of(id: u64, answer: &Answer) -> Value {
    json!({ "kind": ANSWER, "id": id, "answer": answer })
}

struct Asked<'a> {
    tools: &'a PcTools,
    linked: &'a Linked,
    pc: &'a str,
    id: u64,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        locked(&self.tools.waiting).remove(&self.id);
        self.linked
            .hub
            .send(self.pc, json!({ "kind": DROP, "id": self.id }));
    }
}

/// The connectors on other PCs, for the sub-sessions here.
pub(crate) struct ForSubSessions(pub(crate) Arc<PcTools>);

impl Connectors for ForSubSessions {
    fn listed(&self) -> Vec<Listed> {
        self.0
            .for_sub_sessions()
            .into_iter()
            .map(|spec| Listed {
                name: spec.name.to_string(),
                description: spec.description,
                input_schema: serde_json::from_str(&spec.input_schema)
                    .unwrap_or_else(|_| json!({ "type": "object" })),
            })
            .collect()
    }

    fn call(&self, called: Called) -> ToolFuture<'static> {
        let tools = Arc::clone(&self.0);
        Box::pin(async move {
            let call = ToolCall {
                id: ToolCallId::new("sub-session"),
                name: called.name,
                input: called.arguments.to_string(),
            };
            match tools.run_for_sub_session(call).await {
                Ok(output) => Ok(tools.brought(output).await),
                Err(error) => Err(Told::from(error).text()),
            }
        })
    }
}

/// The file and shell tools, and the tools of the connectors that work on another PC, in front of
/// `rest`, which gets every other call. A file or shell call that names no PC works on this one,
/// as a routine's check does.
pub(crate) struct OnPcs {
    pub(crate) tools: Arc<PcTools>,
    pub(crate) rest: Arc<dyn Toolbox>,
}

impl Toolbox for OnPcs {
    fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = self.tools.basic.specs();
        specs.extend(
            self.rest
                .specs()
                .into_iter()
                .filter(|spec| !on_a_pc(spec.name.as_str()))
                .map(|spec| match may_name_a_pc(spec.name.as_str()) {
                    true => ToolSpec {
                        input_schema: pc_files::with_pc(&spec.input_schema),
                        ..spec
                    },
                    false => spec,
                }),
        );
        match self.tools.linked.get() {
            Some(linked) => self.tools.connectors.listed(linked, Asker::Main, specs),
            None => specs,
        }
    }

    fn only_reads(&self, call: &ToolCall) -> bool {
        if on_a_pc(&call.name) {
            return false;
        }
        match self.tools.goes(call) {
            Ok(Goes::There(holder)) => holder.tool.only_reads,
            Ok(Goes::Here) => self.rest.only_reads(call),
            Err(_) => false,
        }
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        if on_a_pc(&call.name) {
            return Box::pin(self.tools.run(call));
        }
        if may_name_a_pc(&call.name) {
            return Box::pin(self.tools.run_where_named(call, self.rest.as_ref()));
        }
        match self.tools.goes(&call) {
            Ok(Goes::There(holder)) => {
                Box::pin(async move { self.tools.run_there(&holder, Asker::Main, call).await })
            }
            Ok(Goes::Here) => self.rest.run(pc_connectors::without_pc(call)),
            Err(error) => Box::pin(async move { Err(error) }),
        }
    }
}

/// The main session's tools, where a file, shell or connector call goes on only once it says which
/// PC it is for, that PC can be reached and what it asks of the vault is there, so no card asks
/// the owner about a call that could not run.
pub(crate) struct Placed {
    pub(crate) tools: Arc<PcTools>,
    pub(crate) rest: Arc<dyn Toolbox>,
}

impl Placed {
    fn refused(&self, call: &ToolCall) -> Option<ToolError> {
        if on_a_pc(&call.name) {
            return self
                .tools
                .place_named(call)
                .err()
                .or_else(|| self.tools.lent(call).err().map(ToolError::from));
        }
        if may_name_a_pc(&call.name) {
            return self.tools.refuses_place(call);
        }
        if asks_with_files(&call.name) {
            return self.tools.refuses_files(call);
        }
        match self.tools.goes(call) {
            Ok(Goes::There(holder)) => holder.reached(self.tools.linked.get()?).err(),
            Ok(Goes::Here) => None,
            Err(error) => Some(error),
        }
    }
}

impl Toolbox for Placed {
    fn specs(&self) -> Vec<ToolSpec> {
        self.rest.specs()
    }

    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        self.refused(call).is_none() && self.rest.waits_for_owner(call)
    }

    fn only_reads(&self, call: &ToolCall) -> bool {
        self.rest.only_reads(call)
    }

    fn holds_words(&self, call: &ToolCall) -> bool {
        self.rest.holds_words(call)
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        match self.refused(&call) {
            Some(refused) => Box::pin(async move { Err(refused) }),
            None => self.rest.run(call),
        }
    }
}

#[cfg(test)]
#[path = "pc_tools.test.rs"]
pub(crate) mod tests;
