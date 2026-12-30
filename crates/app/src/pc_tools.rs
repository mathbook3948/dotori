//! The file and shell tools on whichever of the owner's PCs a call names in `pc`. The PC that
//! runs the main session moves, so it says nothing of which PC the owner is talking about: while
//! the owner has more than one PC, a call that names none does nothing. A call for another PC
//! goes there by a number drawn at random and is said again until that PC answers. That PC does
//! it once however often it hears it, with its own folder, reach and sandbox, and only for the PC
//! that runs the main session, though a PC the main session leaves still hears how the calls it
//! made ended. What the rules say of a call is asked of the PC it works on too,
//! since only that PC can tell where a path really leads.

use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_connectors::tool::basic::BasicTools;
use dotori_connectors::tool::basic::EDIT_FILE;
use dotori_connectors::tool::basic::READ_FILE;
use dotori_connectors::tool::basic::RUN_SHELL;
use dotori_connectors::tool::basic::WRITE_FILE;
use dotori_core::BoxFuture;
use dotori_core::lock::locked;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::sync::oneshot;
use tokio::task::AbortHandle;
use tokio::time;
use tokio::time::Instant;

use crate::judge::Ground;
use crate::judge::Looked;
use crate::main_session::Linked;
use crate::places;
use crate::places::Place;

const ASK: &str = "pc_tool_ask";
const TOOK: &str = "pc_tool_took";
const ANSWER: &str = "pc_tool_answer";
const DROP: &str = "pc_tool_drop";
const AGAIN: Duration = Duration::from_secs(3);
const SILENT: Duration = Duration::from_secs(20);
const JOBS_KEPT: usize = 256;

/// Whether `name` is a tool that works on the PC its call names in `pc`.
pub(crate) fn on_a_pc(name: &str) -> bool {
    matches!(name, READ_FILE | WRITE_FILE | EDIT_FILE | RUN_SHELL)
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
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Answer {
    Looked(Looked),
    Ran { text: String, next: Option<String> },
    Failed { text: String, next: Option<String> },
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

/// The file and shell tools of this PC, and the way to those of the linked PCs.
pub(crate) struct PcTools {
    basic: BasicTools,
    ground: Ground,
    name: String,
    linked: OnceLock<Linked>,
    waiting: Mutex<HashMap<u64, Waiting>>,
    jobs: Mutex<Jobs>,
    silent: Duration,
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
        }
    }

    /// Reaches the other PCs through `linked` from now on.
    pub(crate) fn link(&self, linked: Linked) {
        let _ = self.linked.set(linked);
    }

    fn place(&self, call: &ToolCall) -> Result<Place, String> {
        match named_in(call) {
            Some(pc) if self.linked.get().is_none() && places::same_name(&pc, &self.name) => {
                Ok(Place::Here)
            }
            Some(pc) => places::named(self.linked.get(), &pc),
            None => Ok(Place::Here),
        }
    }

    fn place_named(&self, call: &ToolCall) -> Result<Place, ToolError> {
        if named_in(call).is_none()
            && let Some(linked) = self.linked.get()
            && !linked.hub.approved().is_empty()
        {
            return Err(Told::happened(
                "Nothing was done, because the owner has more than one PC and the call does not \
                 say which one it is for.",
            )
            .next(format!(
                "Name in `pc` the PC that has what the owner is talking about, most often the one \
                 they typed on or the one this conversation already worked on. The PCs are {}.",
                places::listed(linked)
            ))
            .into());
        }
        self.place(call).map_err(ToolError::new)
    }

    /// What the rules of the PC `call` works on say of it.
    pub(crate) async fn look(&self, call: &ToolCall) -> Result<Looked, String> {
        if !on_a_pc(&call.name) {
            return Ok(self.ground.look(call));
        }
        match self.place(call)? {
            Place::Here => Ok(self.ground.look(call)),
            Place::There(key) => match self.ask(&key, What::Look, call).await? {
                Answer::Looked(looked) => Ok(looked),
                Answer::Failed { text, .. } => Err(text),
                Answer::Ran { .. } => Err(String::from("the other PC answered something else")),
            },
        }
    }

    async fn run(&self, call: ToolCall) -> Result<ToolOutput, ToolError> {
        match self.place(&call).map_err(ToolError::new)? {
            Place::Here => self.basic.run(&call).await,
            Place::There(key) => match self
                .ask(&key, What::Run, &call)
                .await
                .map_err(ToolError::new)?
            {
                Answer::Ran { text, next } => Ok(ToolOutput {
                    next,
                    ..ToolOutput::from(text)
                }),
                Answer::Failed { text, next } => Err(ToolError { detail: text, next }),
                Answer::Looked(_) => Err(ToolError::new(String::from(
                    "the other PC answered something else",
                ))),
            },
        }
    }

    async fn ask(&self, pc: &str, what: What, call: &ToolCall) -> Result<Answer, String> {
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
        loop {
            linked.hub.send(
                pc,
                json!({
                    "kind": ASK,
                    "id": id,
                    "what": what,
                    "tool": call.name,
                    "input": call.input,
                }),
            );
            tokio::select! {
                answer = &mut answered => {
                    return answer.map_err(|_| String::from("the other PC stopped answering"));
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
                return Err(if taken && what == What::Run {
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
            None if linked.main_pc().as_deref() != Some(key.0.as_str()) => {
                let refused = Answer::Failed {
                    text: String::from(
                        "only the PC that runs the main session may work on this PC",
                    ),
                    next: None,
                };
                linked.hub.send(&key.0, answer_of(key.1, &refused));
            }
            None => {
                linked
                    .hub
                    .send(&key.0, json!({ "kind": TOOK, "id": key.1 }));
                let (tools, linked, job) = (Arc::clone(self), linked.clone(), key.clone());
                let running = tokio::spawn(async move {
                    let answer = answer_of(job.1, &tools.answer(what, call).await);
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

    async fn answer(&self, what: Option<What>, call: ToolCall) -> Answer {
        match what {
            Some(What::Look) if on_a_pc(&call.name) => Answer::Looked(self.ground.look(&call)),
            Some(What::Run) if on_a_pc(&call.name) => match self.basic.run(&call).await {
                Ok(output) => Answer::Ran {
                    text: output.text,
                    next: output.next,
                },
                Err(error) => Answer::Failed {
                    text: error.detail,
                    next: error.next,
                },
            },
            _ => Answer::Failed {
                text: String::from("that PC's dotori does not know this kind of call"),
                next: None,
            },
        }
    }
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

/// The file and shell tools in front of `rest`, which gets every other call. A call that names no
/// PC works on this one, as a routine's check does.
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
                .filter(|spec| !on_a_pc(spec.name.as_str())),
        );
        specs
    }

    fn only_reads(&self, call: &ToolCall) -> bool {
        !on_a_pc(&call.name) && self.rest.only_reads(call)
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        if !on_a_pc(&call.name) {
            return self.rest.run(call);
        }
        Box::pin(self.tools.run(call))
    }
}

/// The main session's tools, where a file or shell call goes on only once it says which PC it is
/// for and that PC can be reached, so no card asks the owner about a call that could not run.
pub(crate) struct Placed {
    pub(crate) tools: Arc<PcTools>,
    pub(crate) rest: Arc<dyn Toolbox>,
}

impl Placed {
    fn refused(&self, call: &ToolCall) -> Option<ToolError> {
        on_a_pc(&call.name)
            .then(|| self.tools.place_named(call).err())
            .flatten()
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
mod tests;
