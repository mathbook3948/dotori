//! `search_memory`, which every session and coding agent shares, and the search channel it reaches
//! the daemon by. The daemon keeps memory and answers on the channel, and this server forwards.

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::time;

use crate::Tool;
use crate::ToolFuture;

/// How many hits a search shows when it does not say.
pub const DEFAULT_LIMIT: u64 = 10;
/// The most hits a search can ask for.
pub const MAX_LIMIT: u64 = 50;
const MAX_LINE: u64 = 64 * 1024;
const ASK_WAIT: Duration = Duration::from_secs(10);
const MAX_CONNECTIONS: usize = 16;
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);

/// Where the daemon's search channel listens on 127.0.0.1, and the token every search sends.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchChannel {
    pub port: u16,
    pub token: String,
}

impl std::fmt::Debug for SearchChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchChannel")
            .field("port", &self.port)
            .field("token", &"<hidden>")
            .finish()
    }
}

/// One search of memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    pub query: String,
    pub limit: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    token: String,
    query: String,
    limit: u64,
}

/// What the daemon runs for each search.
pub type Searcher = Arc<dyn Fn(Search) -> ToolFuture<'static> + Send + Sync>;

/// Answers searches on `listener` until the future is dropped. Each connection sends one JSON line
/// of `token`, `query` and `limit`, and gets one JSON line back, `{"Ok": hits}` or
/// `{"Err": why}`, before it is closed. A line with another token, or with anything but a search,
/// is closed without an answer.
pub async fn serve(listener: TcpListener, token: String, search: Searcher) {
    let token = Arc::new(token);
    let open = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let Ok(permit) = Arc::clone(&open).acquire_owned().await else {
            return;
        };
        let Ok((stream, _)) = listener.accept().await else {
            time::sleep(ACCEPT_PAUSE).await;
            continue;
        };
        let token = Arc::clone(&token);
        let search = Arc::clone(&search);
        tokio::spawn(async move {
            let _permit = permit;
            answer(stream, &token, &search).await;
        });
    }
}

async fn answer(stream: TcpStream, token: &str, search: &Searcher) {
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read).take(MAX_LINE);
    let mut line = Vec::new();
    if !matches!(
        time::timeout(ASK_WAIT, read.read_until(b'\n', &mut line)).await,
        Ok(Ok(1..))
    ) {
        return;
    }
    let Ok(asked) = serde_json::from_slice::<Asked>(&line) else {
        return;
    };
    if asked.token != token {
        return;
    }
    let found = if (1..=MAX_LIMIT).contains(&asked.limit) {
        search(Search {
            query: asked.query,
            limit: asked.limit,
        })
        .await
    } else {
        Err(limit_error())
    };
    let Ok(mut reply) = serde_json::to_string(&found) else {
        return;
    };
    reply.push('\n');
    let _ = write.write_all(reply.as_bytes()).await;
    let _ = write.shutdown().await;
}

fn limit_error() -> String {
    format!("`limit` must be from 1 to {MAX_LIMIT}")
}

/// `search_memory`: finds the facts the owner told and the earlier messages and answers, through
/// the daemon's search channel.
#[derive(Debug)]
pub struct MemorySearch {
    channel: SearchChannel,
}

impl MemorySearch {
    pub fn new(channel: SearchChannel) -> Self {
        Self { channel }
    }

    async fn forward(&self, search: Search) -> Result<String, String> {
        let unreachable =
            |error: std::io::Error| format!("memory search cannot reach dotori: {error}");
        let stream = TcpStream::connect(("127.0.0.1", self.channel.port))
            .await
            .map_err(unreachable)?;
        let (read, mut write) = stream.into_split();
        let mut line = serde_json::to_string(&Asked {
            token: self.channel.token.clone(),
            query: search.query,
            limit: search.limit,
        })
        .map_err(|error| error.to_string())?;
        line.push('\n');
        write
            .write_all(line.as_bytes())
            .await
            .map_err(unreachable)?;
        let mut reply = String::new();
        let read = BufReader::new(read)
            .read_line(&mut reply)
            .await
            .map_err(unreachable)?;
        if read == 0 {
            return Err(String::from(
                "memory search cannot reach dotori: the search channel closed without an answer",
            ));
        }
        serde_json::from_str::<Result<String, String>>(&reply)
            .map_err(|error| format!("memory search got an answer it cannot read: {error}"))?
    }
}

impl Tool for MemorySearch {
    fn name(&self) -> &str {
        "search_memory"
    }

    fn description(&self) -> &str {
        "Searches memory for these words, and for their meaning when that is set up, best \
         matches first. Facts the owner told you come first: each shows its fact number, since \
         when it is true, when it ended if a newer fact replaced it, and the records it rests \
         on. Then come the records of everything you have heard and said: each shows its record \
         number, time, place, and who said it. Hits can hold the owner's private messages: pass \
         them on only to the owner."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "Words to look for." },
                "limit": { "type": "integer", "minimum": 1, "maximum": MAX_LIMIT }
            },
            "required": ["query"]
        })
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(async move {
            let query = arguments
                .get("query")
                .and_then(Value::as_str)
                .ok_or("`query` is required")?
                .to_owned();
            let limit = match arguments.get("limit") {
                None => DEFAULT_LIMIT,
                Some(limit) => limit
                    .as_u64()
                    .filter(|limit| (1..=MAX_LIMIT).contains(limit))
                    .ok_or_else(limit_error)?,
            };
            self.forward(Search { query, limit }).await
        })
    }
}

#[cfg(test)]
#[path = "memory.test.rs"]
mod tests;
