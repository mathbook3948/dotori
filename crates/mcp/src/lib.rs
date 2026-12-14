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
mod chrome;
pub mod daemon_channel;
pub mod downloads;
pub mod fetch;
mod held;
mod installed;
pub mod memory;
pub mod oauth;
mod playwright;
pub mod relay;
pub mod routine;
pub mod screen;
mod script;
pub mod server;
pub mod skills;
pub mod trail;
mod upload;

use std::future::Future;
use std::pin::Pin;

use dotori_core::tool::ToolName;
use serde_json::Value;

/// A future a tool returns.
pub type ToolFuture<'a> = Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>>;

/// One tool the server offers. An `Err` is shown to the model as a failed call, not as a
/// protocol error.
pub trait Tool: Send + Sync + 'static {
    fn name(&self) -> ToolName;

    fn description(&self) -> &str;

    /// JSON Schema of the arguments object.
    fn input_schema(&self) -> Value;

    fn call(&self, arguments: Value) -> ToolFuture<'_>;
}
