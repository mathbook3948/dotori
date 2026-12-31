#![forbid(unsafe_code)]

use std::pin::Pin;

pub mod asker;
pub mod carried;
pub mod channel;
pub mod clock;
pub mod conversation;
pub mod id;
pub mod llm;
pub mod lock;
pub mod markdown;
pub mod message;
pub mod record;
pub mod runtime;
pub mod sub_session;
pub mod tool;
pub mod unseen;

mod agent;

/// A boxed future, so ports can be stored as trait objects.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
