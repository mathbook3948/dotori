//! dotori's MCP server: the tools every runner shares, such as fetch_url and the browser, served
//! over HTTP.

#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_methods,
        reason = "tests start programs as they are, with no window to keep closed"
    )
)]

mod auth;
pub mod browser;
pub mod card;
mod cdp;
mod charset;
mod chrome;
pub mod connector;
pub mod daemon_channel;
pub mod downloads;
pub mod fetch;
mod held;
mod installed;
pub mod intranet;
pub mod memory;
pub mod oauth;
pub mod picture;
mod playwright;
pub mod relay;
pub mod routine;
pub mod screen;
mod script;
mod script_web;
pub mod server;
pub mod site;
pub mod skills;
pub mod tls;
pub mod trail;
mod upload;

use std::future::Future;
use std::pin::Pin;

use dotori_core::tool::ToolName;
use dotori_core::tool::quoted;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

pub use picture::Given;

/// What a tool says right before the path of a file it saved on the PC it ran on.
pub const SAVED: &str = "saved at";

/// Whether `address` is a web address of the PC it is opened on, such as `http://localhost:3000`.
pub fn on_this_machine(address: &str) -> bool {
    reqwest::Url::parse(address.trim()).is_ok_and(|url| dotori_http::on_this_machine(&url))
}

/// A future a tool returns. A failed call gives only text.
pub type ToolFuture<'a> = Pin<Box<dyn Future<Output = Result<Given, String>> + Send + 'a>>;

/// One tool the server offers. An `Err` is shown to the model as a failed call, not as a
/// protocol error.
pub trait Tool: Send + Sync + 'static {
    fn name(&self) -> ToolName;

    fn description(&self) -> &str;

    /// JSON Schema of the arguments object.
    fn input_schema(&self) -> Value;

    fn call(&self, arguments: Value) -> ToolFuture<'_>;

    /// Whether every call only reads and changes nothing, as the server that runs the tool says.
    /// A tool that does not say so may change anything.
    fn only_reads(&self) -> bool {
        false
    }

    /// Whether every `<next>` tag in what a call gives is dotori's own, because the tool quotes
    /// what it brings from outside. In what any other tool gives, each one is written as text.
    fn marks_next(&self) -> bool {
        false
    }

    /// Whether only the runs with a tab of their own, such as a sub-session, see the tool, since
    /// the main session reaches it another way.
    fn only_in_runs(&self) -> bool {
        false
    }

    /// The call made from `tab`'s run. Only the browser tools tell runs apart: each run drives a
    /// tab of its own, so runs browse at once without moving each other's pages.
    fn call_in(&self, _tab: Tab, arguments: Value) -> ToolFuture<'_> {
        self.call(arguments)
    }
}

/// Calls `tool` from `tab`'s run, with every `<next>` tag that is not dotori's own written as text,
/// so what the call gives reads with [`dotori_core::tool::Told::read`].
pub async fn call_marked(tool: &dyn Tool, tab: Tab, arguments: Value) -> Result<Given, String> {
    let given = tool.call_in(tab, arguments).await;
    if tool.marks_next() {
        return given;
    }
    given
        .map(|given| Given {
            text: quoted(&given.text),
            ..given
        })
        .map_err(|text| quoted(&text))
}

/// Whose browser tab a call drives: the main session's, or that of one other run, such as a
/// sub-session, named by the address it was given.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tab {
    Main,
    Run(String),
}

impl Tab {
    /// The run named by the last part of an address, when it is a name an address may give.
    pub fn run(name: &str) -> Option<Self> {
        let fits = !name.is_empty()
            && name.len() <= 80
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
        fits.then(|| Self::Run(name.to_owned()))
    }
}

#[cfg(test)]
#[path = "worded.test.rs"]
mod worded;
