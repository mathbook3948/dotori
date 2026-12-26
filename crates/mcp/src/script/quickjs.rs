//! QuickJS through rquickjs. Memory, stack and run time are capped so a script cannot take the
//! process with it; it reaches nothing but what `send` gives it.

use rquickjs::CatchResultExt;
use rquickjs::Context;
use rquickjs::Function;
use rquickjs::Module;
use rquickjs::Runtime;

use crate::script::engine::BUSY;
use crate::script::engine::over_budget;
use crate::script::engine::send;

const MEMORY: usize = 256 << 20;
const STACK: usize = 1 << 20;

pub(super) struct Quick {
    context: Context,
    _runtime: Runtime,
}

pub(super) fn start() -> Result<Quick, String> {
    let engine = |error: rquickjs::Error| format!("QuickJS did not start: {error}");
    let runtime = Runtime::new().map_err(engine)?;
    runtime.set_memory_limit(MEMORY);
    runtime.set_max_stack_size(STACK);
    runtime.set_interrupt_handler(Some(Box::new(over_budget)));
    let context = Context::full(&runtime).map_err(engine)?;
    context
        .with(|ctx| {
            let native = Function::new(ctx.clone(), |op: String, payload: String| {
                send(&op, payload)
            })?;
            ctx.globals().set("__send", native)
        })
        .map_err(engine)?;
    Ok(Quick {
        context,
        _runtime: runtime,
    })
}

impl Quick {
    pub(super) fn eval(&mut self, source: &str) -> Result<(), String> {
        let ran = self.context.with(|ctx| {
            ctx.eval::<(), _>(source)
                .catch(&ctx)
                .map_err(|error| error.to_string())
        });
        ran.map_err(stopped)
    }

    pub(super) fn jobs(&mut self) -> Result<(), String> {
        let ran = self
            .context
            .with(|ctx| ctx.drain_jobs().map_err(|error| error.to_string()));
        ran.map_err(stopped)
    }
}

fn stopped(error: String) -> String {
    if over_budget() {
        format!(
            "the code ran for more than {} seconds without waiting and was stopped",
            BUSY.as_secs()
        )
    } else {
        error
    }
}

/// Compiles `source` with QuickJS `JS_EVAL_FLAG_COMPILE_ONLY` via `Module::declare` so no
/// bytecode ever runs. Compiling raw `source` first rejects unbalanced delimiters, wrapper
/// breakouts, and top-level `return`; compiling the same source inside a synchronous arrow
/// function then rejects top-level `await` and module-only `import`/`export` statements.
pub(crate) fn check_syntax(source: &str) -> Result<(), String> {
    let engine = |error: rquickjs::Error| format!("QuickJS did not start: {error}");
    let runtime = Runtime::new().map_err(engine)?;
    runtime.set_memory_limit(MEMORY);
    runtime.set_max_stack_size(STACK);
    let context = Context::full(&runtime).map_err(engine)?;
    context.with(|ctx| {
        Module::declare(ctx.clone(), "connector.js", source)
            .catch(&ctx)
            .map_err(format_caught)?;
        let wrapped = format!("const __dotori_check = () => {{\n{source}\n}};");
        Module::declare(ctx.clone(), "connector_body.js", wrapped)
            .catch(&ctx)
            .map_err(format_caught)?;
        Ok(())
    })
}

fn format_caught(error: rquickjs::CaughtError<'_>) -> String {
    match error {
        rquickjs::CaughtError::Exception(exc) => {
            let name = exc
                .as_object()
                .get::<_, String>("name")
                .ok()
                .filter(|name| !name.is_empty());
            match (name, exc.message()) {
                (Some(name), Some(message)) => format!("{name}: {message}"),
                _ => exc.to_string(),
            }
        }
        other => other.to_string(),
    }
}
