#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_methods,
        reason = "tests start programs as they are, with no window to keep closed"
    )
)]

pub mod agent;
pub mod askpass;
pub mod attachment;
pub mod backoff;
pub mod channel;
pub mod desktop;
pub mod llm;
pub mod peer;
mod process;
pub mod record;
pub mod sandbox;
pub mod sub_session;
pub mod tool;
pub mod versioned;
