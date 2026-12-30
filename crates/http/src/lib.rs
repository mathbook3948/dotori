#![forbid(unsafe_code)]

//! Every HTTP client in dotori is made here. A client that carries a credential, such as an API
//! key, a token or a bot token in the path, never follows a redirect, so no other host is ever
//! sent it. Only a client that carries nothing secret follows redirects, under a policy its
//! caller names.

use reqwest::ClientBuilder;
use reqwest::redirect::Policy;

pub use address::WebAddress;
pub use address::WebPage;
pub use address::on_this_machine;

/// A client for requests that may carry a credential. A redirect comes back as the answer
/// instead of being followed.
pub fn client() -> ClientBuilder {
    builder(Policy::none())
}

/// A client for requests that carry nothing secret, which follows redirects as `redirects`
/// says, for example after checking where each one goes.
pub fn credential_free(redirects: Policy) -> ClientBuilder {
    builder(redirects)
}

#[expect(
    clippy::disallowed_methods,
    reason = "the one place a client is made and its redirects are chosen"
)]
fn builder(redirects: Policy) -> ClientBuilder {
    reqwest::Client::builder().redirect(redirects)
}

mod address;

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
