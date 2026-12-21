//! Runs the model's code in QuickJS. Everything the browser owns stays on the Rust side: the
//! script sees natives such as `page` as proxies whose every method call is a request to the
//! `Host`.
//!
//! A QuickJS context is not `Send`, so it lives on a thread of its own that exists only for the
//! length of one run. The thread never calls the host. A call Playwright answers at once, such as
//! `page.locator()`, blocks the thread until this module's async side has the host's answer. Any
//! other call records a request and returns a promise, the async side awaits the host (several at
//! once, so `Promise.all` runs them together) and hands each answer back, and the thread settles
//! the promise and drains the job queue. A standing call waits for something the page may never
//! do, such as show its next dialog, so the run ends without it once the code is done. Nothing of
//! the engine outlives the run.

use std::cell::Cell;
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;
use std::time::Instant;

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use serde_json::Value as Json;
use serde_json::json;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time;

use crate::script::quickjs;
use crate::script::value::BoxFuture;
use crate::script::value::Host;
use crate::script::value::Native;
use crate::script::value::Outcome;
use crate::script::value::Value;
use crate::script::value::array;
use crate::script::value::cut;
use crate::script::value::number_text;
use crate::script::value::object;
use crate::script::value::shown;
use crate::script::value::string;

const PRELUDE: &str = include_str!("prelude.js");
const TAG: &str = "$dotori";
const LOGS: usize = 200;
const LONGEST_TIMER: Duration = Duration::from_secs(60);
/// How long the script itself may compute in all, not counting the time it waits on the browser.
pub(super) const BUSY: Duration = Duration::from_secs(5);
/// How long the script's computing may take on the wall clock, however little processor time a
/// busy machine gives it.
pub(super) const BUSY_WALL: Duration = Duration::from_secs(30);
const THREAD_STACK: usize = 16 << 20;

thread_local! {
    static BUDGET: Cell<(Option<Mark>, Spent)> = const {
        Cell::new((
            None,
            Spent {
                processor: Duration::ZERO,
                wall: Duration::ZERO,
            },
        ))
    };
    static BRIDGE: RefCell<Option<Bridge>> = const { RefCell::new(None) };
}

enum Up {
    Call(String),
    Standing(String),
    Now(String),
    Timer(String),
    Log(String),
    Prop(String),
    Done(String),
}

struct Settled {
    id: u64,
    timer: bool,
    ok: bool,
    text: String,
}

struct Bridge {
    up: UnboundedSender<Up>,
    replies: mpsc::Receiver<String>,
    calls: usize,
    standing: std::collections::HashSet<u64>,
    timers: usize,
    done: Option<bool>,
}

/// What JS's one native function does, called from inside the engine as `send(op, json)`.
pub(super) fn send(op: &str, payload: String) -> String {
    BRIDGE.with(|bridge| {
        let mut bridge = bridge.borrow_mut();
        let Some(bridge) = bridge.as_mut() else {
            return String::new();
        };
        match op {
            "call" => {
                bridge.calls += 1;
                let _ = bridge.up.send(Up::Call(payload));
            }
            "standing" => {
                if let Some(id) = serde_json::from_str::<Json>(&payload)
                    .ok()
                    .and_then(|request| request.get("id")?.as_u64())
                {
                    bridge.standing.insert(id);
                }
                let _ = bridge.up.send(Up::Standing(payload));
            }
            "timer" => {
                bridge.timers += 1;
                let _ = bridge.up.send(Up::Timer(payload));
            }
            "log" => {
                let _ = bridge.up.send(Up::Log(payload));
            }
            "done" | "failed" => {
                bridge.done = Some(op == "done");
                let _ = bridge.up.send(Up::Done(payload));
            }
            "prop" => {
                let _ = bridge.up.send(Up::Prop(payload));
                return bridge.answer();
            }
            "now" => {
                let _ = bridge.up.send(Up::Now(payload));
                return bridge.answer();
            }
            _ => {}
        }
        String::new()
    })
}

impl Bridge {
    fn answer(&self) -> String {
        untimed(|| self.replies.recv()).unwrap_or_else(|_| {
            json!({ TAG: "none", "ok": false, "value": "the run ended" }).to_string()
        })
    }
}

pub(super) fn over_budget() -> bool {
    let (since, spent) = BUDGET.with(Cell::get);
    since.is_some_and(|since| spent.plus(since.used()).over())
}

fn spent() -> Spent {
    let (since, spent) = BUDGET.with(Cell::get);
    since.map_or(spent, |since| spent.plus(since.used()))
}

fn timed<T>(step: impl FnOnce() -> T) -> T {
    BUDGET.with(|budget| budget.set((Some(Mark::now()), spent())));
    let result = step();
    BUDGET.with(|budget| budget.set((None, spent())));
    result
}

fn untimed<T>(wait: impl FnOnce() -> T) -> T {
    let counting = BUDGET.with(Cell::get).0.is_some();
    BUDGET.with(|budget| budget.set((None, spent())));
    let result = wait();
    if counting {
        BUDGET.with(|budget| budget.set((Some(Mark::now()), spent())));
    }
    result
}

#[derive(Clone, Copy)]
struct Mark {
    processor: Option<Duration>,
    wall: Instant,
}

impl Mark {
    fn now() -> Self {
        Self {
            processor: dotori_native::thread_cpu_time(),
            wall: Instant::now(),
        }
    }

    fn used(self) -> Spent {
        let wall = self.wall.elapsed();
        let processor = self
            .processor
            .zip(dotori_native::thread_cpu_time())
            .map_or(wall, |(then, now)| now.saturating_sub(then));
        Spent { processor, wall }
    }
}

#[derive(Clone, Copy, Default)]
struct Spent {
    processor: Duration,
    wall: Duration,
}

impl Spent {
    fn plus(self, more: Self) -> Self {
        Self {
            processor: self.processor + more.processor,
            wall: self.wall + more.wall,
        }
    }

    fn over(self) -> bool {
        self.processor > BUSY || self.wall > BUSY_WALL
    }
}

fn engine_thread(
    code: String,
    globals: String,
    up: UnboundedSender<Up>,
    settled: mpsc::Receiver<Settled>,
    replies: mpsc::Receiver<String>,
) {
    BRIDGE.with(|bridge| {
        *bridge.borrow_mut() = Some(Bridge {
            up: up.clone(),
            replies,
            calls: 0,
            standing: std::collections::HashSet::new(),
            timers: 0,
            done: None,
        });
    });
    if let Err(stop) = drive(&code, &globals, &settled) {
        let done = match stop {
            Stop::Parse(error) => json!({ "ok": false, "parse": true, "error": error }),
            Stop::Engine(error) => json!({ "ok": false, "engine": error }),
        };
        let _ = up.send(Up::Done(done.to_string()));
    }
    BRIDGE.with(|bridge| *bridge.borrow_mut() = None);
}

enum Stop {
    Parse(String),
    Engine(String),
}

impl From<String> for Stop {
    fn from(error: String) -> Self {
        Self::Engine(error)
    }
}

fn drive(code: &str, globals: &str, settled: &mpsc::Receiver<Settled>) -> Result<(), Stop> {
    let mut js = quickjs::start()?;
    timed(|| js.eval(PRELUDE))?;
    timed(|| js.eval(&format!("__bind({globals});")))?;
    let main = format!("globalThis.__main = async function () {{\n{code}\n}};");
    timed(|| js.eval(&main)).map_err(Stop::Parse)?;
    timed(|| js.eval("__start();"))?;
    loop {
        timed(|| js.jobs())?;
        let (done, calls, standing, timers) = BRIDGE.with(|bridge| {
            let bridge = bridge.borrow();
            bridge.as_ref().map_or((Some(false), 0, 0, 0), |b| {
                (b.done, b.calls, b.standing.len(), b.timers)
            })
        });
        if let Some(ok) = done
            && (!ok || calls == 0)
        {
            return Ok(());
        }
        if calls + standing + timers == 0 {
            return Err(Stop::Engine(String::from(
                "the code is waiting on a promise that nothing will settle",
            )));
        }
        let Ok(answer) = settled.recv() else {
            return Ok(());
        };
        BRIDGE.with(|bridge| {
            if let Some(bridge) = bridge.borrow_mut().as_mut() {
                if answer.timer {
                    bridge.timers -= 1;
                } else if !bridge.standing.remove(&answer.id) {
                    bridge.calls -= 1;
                }
            }
        });
        let settle = format!(
            "__settle({}, {}, {});",
            answer.id,
            answer.ok,
            json!(answer.text)
        );
        timed(|| js.eval(&settle))?;
    }
}

fn encode(value: &Value, natives: &mut Vec<Native>) -> Json {
    match value {
        Value::Undefined => json!({ TAG: "u" }),
        Value::Null => Json::Null,
        Value::Bool(b) => json!(b),
        Value::Number(n) if n.is_finite() => json!(n),
        Value::Number(n) => json!({ TAG: "num", "v": number_text(*n) }),
        Value::Str(s) => json!(s.as_ref()),
        Value::Array(items) => {
            Json::Array(items.iter().map(|item| encode(item, natives)).collect())
        }
        Value::Object(fields) => Json::Object(
            fields
                .iter()
                .filter(|(_, value)| !matches!(value, Value::Undefined))
                .map(|(name, value)| (name.clone(), encode(value, natives)))
                .collect(),
        ),
        Value::Regex(regex) => json!({ TAG: "re", "source": regex.0, "flags": regex.1 }),
        Value::Native(native) => {
            natives.push(native.clone());
            json!({ TAG: "n", "id": natives.len() - 1, "kind": native.kind })
        }
        Value::Function(source) => json!({ TAG: "fn", "src": source.as_ref() }),
    }
}

fn decode(json: &Json, natives: &[Native]) -> Value {
    match json {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => Value::Number(n.as_f64().unwrap_or(f64::NAN)),
        Json::String(s) => Value::Str(Arc::from(s.as_str())),
        Json::Array(items) => array(items.iter().map(|item| decode(item, natives)).collect()),
        Json::Object(fields) => match fields.get(TAG).and_then(Json::as_str) {
            Some("u") => Value::Undefined,
            Some("num") => Value::Number(match fields.get("v").and_then(Json::as_str) {
                Some("Infinity") => f64::INFINITY,
                Some("-Infinity") => f64::NEG_INFINITY,
                _ => f64::NAN,
            }),
            Some("re") => {
                let text = |key: &str| {
                    fields
                        .get(key)
                        .and_then(Json::as_str)
                        .unwrap_or_default()
                        .to_owned()
                };
                Value::Regex(Arc::new((text("source"), text("flags"))))
            }
            Some("n") => fields
                .get("id")
                .and_then(Json::as_u64)
                .and_then(|id| natives.get(usize::try_from(id).ok()?))
                .map_or(Value::Undefined, |native| Value::Native(native.clone())),
            Some("fn") => Value::Function(Arc::from(
                fields.get("src").and_then(Json::as_str).unwrap_or_default(),
            )),
            _ => object(
                fields
                    .iter()
                    .map(|(name, value)| (name.clone(), decode(value, natives)))
                    .collect(),
            ),
        },
    }
}

fn error_text(value: &Value) -> String {
    if let Value::Object(fields) = value {
        let field = |key: &str| {
            fields
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| string(value))
        };
        if let (Some(name), Some(message)) = (field("name"), field("message")) {
            return format!("{name}: {message}");
        }
    }
    shown(value)
}

fn parse(text: &str) -> Json {
    serde_json::from_str(text).unwrap_or(Json::Null)
}

enum Waiter {
    Promise(u64),
    Thread,
}

type Answer = (Waiter, Result<Value, String>);

fn hand_back(
    waiter: Waiter,
    done: Result<Value, String>,
    natives: &mut Vec<Native>,
    settled: &mpsc::Sender<Settled>,
    replies: &mpsc::Sender<String>,
) {
    let (ok, value) = match done {
        Ok(value) => (true, encode(&value, natives)),
        Err(error) => (false, json!(error)),
    };
    match waiter {
        Waiter::Promise(id) => {
            let text = value.to_string();
            let _ = settled.send(Settled {
                id,
                timer: false,
                ok,
                text,
            });
        }
        Waiter::Thread => {
            let _ = replies.send(json!({ "ok": ok, "value": value }).to_string());
        }
    }
}

fn call_future<'a>(
    host: &'a dyn Host,
    natives: &[Native],
    request: &Json,
    now: bool,
) -> BoxFuture<'a, Answer> {
    let waiter = if now {
        Waiter::Thread
    } else {
        Waiter::Promise(request.get("id").and_then(Json::as_u64).unwrap_or(0))
    };
    let this = request
        .get("this")
        .and_then(Json::as_u64)
        .and_then(|at| natives.get(usize::try_from(at).ok()?))
        .cloned();
    let method = request
        .get("method")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned();
    let args: Vec<Value> = request
        .get("args")
        .and_then(Json::as_array)
        .map(|args| args.iter().map(|arg| decode(arg, natives)).collect())
        .unwrap_or_default();
    Box::pin(async move {
        match this {
            Some(this) => (waiter, host.call(&this, &method, args).await),
            None => (waiter, Err(String::from("that object is gone"))),
        }
    })
}

/// Runs `code` with `page` as the script's `page`, and says what it logged and returned.
pub(crate) async fn run(code: &str, host: &dyn Host, page: Native) -> Result<Outcome, String> {
    let (logs, ended) = evaluate(code, host, vec![("page", page)]).await?;
    match ended {
        Ok(value) => {
            let value = (!matches!(value, Value::Undefined)).then(|| cut(&shown(&value)));
            Ok(Outcome { logs, value })
        }
        Err(error) => {
            let mut said = logs.join("\n");
            if !said.is_empty() {
                said.push_str("\n\n");
            }
            Err(format!("{said}{error}"))
        }
    }
}

/// Runs `code` as the body of an async function, with each of `globals` bound to its name, and
/// gives back what it logged and either the value it returned or why it failed. The outer `Err`
/// means the engine itself did not run.
pub(crate) async fn evaluate(
    code: &str,
    host: &dyn Host,
    globals: Vec<(&'static str, Native)>,
) -> Result<(Vec<String>, Result<Value, String>), String> {
    let (up_tx, mut up_rx): (UnboundedSender<Up>, UnboundedReceiver<Up>) =
        tokio::sync::mpsc::unbounded_channel();
    let (settled_tx, settled_rx) = mpsc::channel();
    let (replies_tx, replies_rx) = mpsc::channel();
    let owned = code.to_owned();
    let names = Json::Array(
        globals
            .iter()
            .map(|(name, native)| json!([name, native.kind]))
            .collect(),
    )
    .to_string();
    std::thread::Builder::new()
        .name(String::from("dotori-js"))
        .stack_size(THREAD_STACK)
        .spawn(move || engine_thread(owned, names, up_tx, settled_rx, replies_rx))
        .map_err(|error| format!("the script engine could not start: {error}"))?;

    let mut natives: Vec<Native> = globals.into_iter().map(|(_, native)| native).collect();
    let mut calls: FuturesUnordered<BoxFuture<'_, Answer>> = FuturesUnordered::new();
    let mut standing: FuturesUnordered<BoxFuture<'_, Answer>> = FuturesUnordered::new();
    let mut letting_go: Option<BoxFuture<'_, ()>> = None;
    let mut timers = FuturesUnordered::new();
    let mut logs: Vec<String> = Vec::new();
    let mut finished: Option<Json> = None;
    loop {
        tokio::select! {
            up = up_rx.recv() => match up {
                None if finished.is_some() => break,
                None => return Err(String::from("the script engine stopped without an answer")),
                Some(Up::Call(text)) => calls.push(call_future(host, &natives, &parse(&text), false)),
                Some(Up::Standing(text)) if finished.is_none() => {
                    standing.push(call_future(host, &natives, &parse(&text), false));
                }
                Some(Up::Standing(_)) => {}
                Some(Up::Now(text)) => calls.push(call_future(host, &natives, &parse(&text), true)),
                Some(Up::Timer(text)) => {
                    let request = parse(&text);
                    let id = request.get("id").and_then(Json::as_u64).unwrap_or(0);
                    let ms = request.get("ms").and_then(Json::as_f64).unwrap_or(0.0);
                    let wait = Duration::from_millis(ms as u64).min(LONGEST_TIMER);
                    timers.push(async move {
                        time::sleep(wait).await;
                        id
                    });
                }
                Some(Up::Log(text)) => {
                    let line = parse(&text)
                        .as_array()
                        .map(|args| {
                            args.iter()
                                .map(|arg| shown(&decode(arg, &natives)))
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .unwrap_or_default();
                    if logs.len() < LOGS {
                        logs.push(cut(&line));
                    }
                }
                Some(Up::Prop(text)) => {
                    let request = parse(&text);
                    let this = request
                        .get("this")
                        .and_then(Json::as_u64)
                        .and_then(|at| natives.get(usize::try_from(at).ok()?).cloned());
                    let name = request.get("name").and_then(Json::as_str).unwrap_or_default();
                    let reply = match this.as_ref().and_then(|this| host.property(this, name)) {
                        Some(value) => encode(&value, &mut natives),
                        None => json!({
                            TAG: "none",
                            "now": this.is_some_and(|this| host.at_once(&this, name)),
                        }),
                    };
                    let _ = replies_tx.send(reply.to_string());
                }
                Some(Up::Done(text)) => {
                    let done = parse(&text);
                    let ended = done.get("ok").and_then(Json::as_bool) != Some(true);
                    finished = Some(done);
                    if ended {
                        break;
                    }
                    standing.clear();
                    letting_go = Some(host.code_done());
                }
            },
            Some(()) = futures_util::future::OptionFuture::from(letting_go.as_mut()) => {
                letting_go = None;
            }
            Some((waiter, done)) = calls.next(), if !calls.is_empty() => {
                hand_back(waiter, done, &mut natives, &settled_tx, &replies_tx);
            }
            Some((waiter, done)) = standing.next(), if !standing.is_empty() => {
                hand_back(waiter, done, &mut natives, &settled_tx, &replies_tx);
            }
            Some(id) = timers.next(), if !timers.is_empty() => {
                let _ = settled_tx.send(Settled { id, timer: true, ok: true, text: String::from("null") });
            }
        }
    }
    let finished = finished.unwrap_or(Json::Null);

    if finished.get("ok").and_then(Json::as_bool) == Some(true) {
        let value = decode(finished.get("value").unwrap_or(&Json::Null), &natives);
        return Ok((logs, Ok(value)));
    }
    let error = decode(finished.get("error").unwrap_or(&Json::Null), &natives);
    let failed = if let Some(engine) = finished.get("engine").and_then(Json::as_str) {
        engine.to_owned()
    } else if finished.get("parse").and_then(Json::as_bool) == Some(true) {
        format!("the code does not parse: {}", error_text(&error))
    } else {
        format!("Uncaught {}", error_text(&error))
    };
    Ok((logs, Err(failed)))
}

#[cfg(test)]
#[path = "engine.test.rs"]
mod tests;
