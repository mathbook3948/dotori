//! The channel the daemon answers its `dotori mcp` child on, on 127.0.0.1: the memory searches of
//! `search_memory`, and the browser calls a sub-session makes on a PC that does not hold the
//! browser, which the daemon sends on to the PC that does.

use std::sync::Arc;
use std::time::Duration;

use dotori_core::tool::ToolName;
use dotori_link::door::Door;
use dotori_link::door::Lines;
use dotori_link::door::Proven;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::time;

use crate::Tab;
use crate::Tool;
use crate::ToolFuture;
use crate::memory::MAX_LIMIT;
use crate::memory::limit_error;

const MAX_LINE: u64 = 4 * 1024 * 1024;
const ASK_WAIT: Duration = Duration::from_secs(10);
const MAX_CONNECTIONS: usize = 16;

/// One search of memory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    pub query: String,
    pub limit: u64,
}

/// One browser tool call a sub-session made, in the tab of its run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Browse {
    pub name: String,
    pub arguments: Value,
    pub tab: Tab,
}

/// What the child asks the daemon.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Ask {
    Search(Search),
    Browse(Browse),
}

/// What the daemon runs for each search.
pub type Searcher = Arc<dyn Fn(Search) -> ToolFuture<'static> + Send + Sync>;
/// What the daemon runs for each browser call.
pub type Browser = Arc<dyn Fn(Browse) -> ToolFuture<'static> + Send + Sync>;

/// Answers each connection [`Door`] `proven` admits until the future is dropped. Each sends one
/// JSON line of an ask and gets one JSON line back, `{"Ok": text}` or `{"Err": why}`, before it
/// is closed. A line with anything but an ask is closed without an answer.
pub async fn serve(mut proven: Proven, search: Searcher, browse: Browser) {
    let open = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let Ok(permit) = Arc::clone(&open).acquire_owned().await else {
            return;
        };
        let Some(stream) = proven.next().await else {
            return;
        };
        let search = Arc::clone(&search);
        let browse = Arc::clone(&browse);
        tokio::spawn(async move {
            let _permit = permit;
            answer(stream, &search, &browse).await;
        });
    }
}

async fn answer(stream: TcpStream, search: &Searcher, browse: &Browser) {
    let (read, mut write) = stream.into_split();
    let mut lines = Lines::new(read, MAX_LINE);
    let Ok(Ok(Some(line))) = time::timeout(ASK_WAIT, lines.next()).await else {
        return;
    };
    let Ok(asked) = serde_json::from_str::<Ask>(&line) else {
        return;
    };
    let answered = match asked {
        Ask::Search(asked) if (1..=MAX_LIMIT).contains(&asked.limit) => search(asked).await,
        Ask::Search(_) => Err(limit_error()),
        Ask::Browse(asked) => browse(asked).await,
    };
    let Ok(mut reply) = serde_json::to_string(&answered) else {
        return;
    };
    reply.push('\n');
    let _ = write.write_all(reply.as_bytes()).await;
    let _ = write.shutdown().await;
}

/// Asks the daemon at its channel's `door`. `what` names the asking tool in the error when the
/// daemon cannot be reached.
pub async fn ask(door: &Door, what: &str, ask: Ask) -> Result<String, String> {
    let unreachable = |error: std::io::Error| format!("{what} cannot reach dotori: {error}");
    let stream = door.dial().await.map_err(unreachable)?;
    let (read, mut write) = stream.into_split();
    let mut line = serde_json::to_string(&ask).map_err(|error| error.to_string())?;
    line.push('\n');
    write
        .write_all(line.as_bytes())
        .await
        .map_err(unreachable)?;
    let Some(reply) = Lines::new(read, MAX_LINE)
        .next()
        .await
        .map_err(unreachable)?
    else {
        return Err(format!(
            "{what} cannot reach dotori: the channel closed without an answer"
        ));
    };
    serde_json::from_str::<Result<String, String>>(&reply)
        .map_err(|error| format!("{what} got an answer it cannot read: {error}"))?
}

/// A browser tool that runs here while `here` says this PC holds the browser, and otherwise
/// sends its call through the daemon to the PC that does.
pub struct ThroughDaemon {
    pub tool: Arc<dyn Tool>,
    pub channel: Door,
    pub here: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl std::fmt::Debug for ThroughDaemon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThroughDaemon")
            .field("tool", &self.tool.name())
            .finish_non_exhaustive()
    }
}

impl Tool for ThroughDaemon {
    fn name(&self) -> ToolName {
        self.tool.name()
    }

    fn description(&self) -> &str {
        self.tool.description()
    }

    fn input_schema(&self) -> Value {
        self.tool.input_schema()
    }

    fn marks_next(&self) -> bool {
        self.tool.marks_next()
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        self.call_in(Tab::Main, arguments)
    }

    fn call_in(&self, tab: Tab, arguments: Value) -> ToolFuture<'_> {
        if (self.here)() {
            return self.tool.call_in(tab, arguments);
        }
        let browse = Browse {
            name: self.tool.name().to_string(),
            arguments,
            tab,
        };
        Box::pin(async move { ask(&self.channel, "the browser", Ask::Browse(browse)).await })
    }
}

#[cfg(test)]
#[path = "daemon_channel.test.rs"]
mod tests;
