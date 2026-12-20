//! Finding out how a server wants to be signed in to: its challenge, the metadata it
//! publishes, and the scopes to ask for.

use std::time::Duration;

use dotori_http::WebAddress;
use reqwest::Url;
use reqwest::header::WWW_AUTHENTICATE;
use serde_json::Value;
use serde_json::json;

use super::Credential;
use super::NotStarted;
use super::Snag;
use super::Unsigned;
use crate::fetch;

const PUBLISH_WAIT: Duration = Duration::from_secs(5);
const JSON_LONGEST: usize = 256 * 1024;

/// Where the requests of a sign-in may go. Every address in it comes from a server, so each one
/// must be a web address, and for a connector off this machine also a public one: a server cannot
/// point dotori's sign-in at this machine or the local network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    Public,
    /// The connector itself is on this machine or the local network, as the owner set it up.
    Local,
}

impl Reach {
    pub(super) fn of(servers: &[String]) -> Self {
        let local =
            |server: &String| Url::parse(server).is_ok_and(|url| fetch::allowed(&url).is_err());
        if !servers.is_empty() && servers.iter().all(local) {
            Self::Local
        } else {
            Self::Public
        }
    }

    pub(super) fn admit(self, named: &str) -> Result<WebAddress, String> {
        let address = WebAddress::parse(named)?;
        if self == Self::Public {
            fetch::allowed(address.url())?;
        }
        Ok(address)
    }

    pub(super) fn client(self, wait: Duration) -> Result<reqwest::Client, String> {
        let builder = dotori_http::client().timeout(wait);
        match self {
            Self::Public => fetch::public_only(builder),
            Self::Local => builder,
        }
        .build()
        .map_err(|error| error.to_string())
    }
}

/// What a server's `WWW-Authenticate` challenge says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Challenge {
    pub resource_metadata: Option<String>,
    pub scope: Option<String>,
    pub error: Option<String>,
}

/// Reads a `Bearer` challenge. Values may be quoted, with `\` escaping the next character.
pub fn challenge(header: &str) -> Option<Challenge> {
    let rest = header.trim_start();
    let rest = rest
        .get(..6)
        .filter(|scheme| scheme.eq_ignore_ascii_case("bearer"))
        .map(|_| &rest[6..])?;
    let mut found = Challenge::default();
    let mut chars = rest.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace() || *c == ',') {
            chars.next();
        }
        let key: String =
            std::iter::from_fn(|| chars.next_if(|c| *c != '=' && *c != ',' && !c.is_whitespace()))
                .collect();
        if key.is_empty() {
            break;
        }
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        if chars.next_if_eq(&'=').is_none() {
            continue;
        }
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let mut value = String::new();
        if chars.next_if_eq(&'"').is_some() {
            while let Some(c) = chars.next() {
                match c {
                    '\\' => value.extend(chars.next()),
                    '"' => break,
                    c => value.push(c),
                }
            }
        } else {
            value =
                std::iter::from_fn(|| chars.next_if(|c| *c != ',' && !c.is_whitespace())).collect();
        }
        match key.to_ascii_lowercase().as_str() {
            "resource_metadata" => found.resource_metadata = Some(value),
            "scope" => found.scope = Some(value),
            "error" => found.error = Some(value),
            _ => {}
        }
    }
    Some(found)
}

/// The URL as an OAuth resource names it: lowercase scheme and host, no fragment, and no
/// trailing slash unless it is the whole path.
pub fn canonical(url: &str) -> Result<String, String> {
    let mut parsed =
        Url::parse(url).map_err(|error| format!("{url} is not an address: {error}"))?;
    parsed.set_fragment(None);
    let mut text = parsed.to_string();
    if text.ends_with('/') && parsed.query().is_none() {
        text.pop();
    }
    Ok(text)
}

fn covers(resource: &str, server: &str) -> bool {
    let address = server
        .split_once('?')
        .map_or(server, |(address, _)| address);
    server == resource
        || address
            .strip_prefix(resource)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The well-known addresses of a server's protected resource metadata, the path form first.
pub fn resource_metadata_urls(server: &str) -> Result<Vec<String>, String> {
    let parsed = Url::parse(server).map_err(|error| error.to_string())?;
    let origin = parsed.origin().ascii_serialization();
    let path = parsed.path().trim_end_matches('/');
    let mut urls = Vec::new();
    if !path.is_empty() {
        urls.push(format!(
            "{origin}/.well-known/oauth-protected-resource{path}"
        ));
    }
    urls.push(format!("{origin}/.well-known/oauth-protected-resource"));
    Ok(urls)
}

/// The well-known addresses of an authorization server's metadata, in the order MCP asks for.
pub fn authorization_metadata_urls(issuer: &str) -> Result<Vec<String>, String> {
    let parsed = Url::parse(issuer).map_err(|error| error.to_string())?;
    let origin = parsed.origin().ascii_serialization();
    let path = parsed.path().trim_end_matches('/');
    Ok(if path.is_empty() {
        vec![
            format!("{origin}/.well-known/oauth-authorization-server"),
            format!("{origin}/.well-known/openid-configuration"),
        ]
    } else {
        vec![
            format!("{origin}/.well-known/oauth-authorization-server{path}"),
            format!("{origin}/.well-known/openid-configuration{path}"),
            format!("{origin}{path}/.well-known/openid-configuration"),
        ]
    })
}

/// The scopes to ask for: those the challenge names, else every scope the server lists, joined
/// with those an earlier login was given when the server asks for more.
pub fn scopes(
    challenge: &Challenge,
    supported: &[String],
    earlier: Option<&str>,
) -> Option<String> {
    let mut wanted: Vec<String> = match &challenge.scope {
        Some(scope) => scope.split_whitespace().map(str::to_owned).collect(),
        None => supported.to_vec(),
    };
    if challenge.error.as_deref() == Some("insufficient_scope")
        && let Some(earlier) = earlier
    {
        for scope in earlier.split_whitespace() {
            if !wanted.iter().any(|kept| kept == scope) {
                wanted.push(scope.to_owned());
            }
        }
    }
    (!wanted.is_empty()).then(|| wanted.join(" "))
}

pub(super) async fn fetch_json(client: &reqwest::Client, url: &WebAddress) -> Option<Value> {
    let mut response = client
        .get(url.url().clone())
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body = fetch::body(&mut response, JSON_LONGEST).await.ok()?;
    serde_json::from_slice(&body).ok()
}

/// The JSON a sign-in answered with, or null when it is not JSON. An answer larger than any
/// sign-in sends is not read to its end.
pub(super) async fn answered_json(mut response: reqwest::Response) -> Result<Value, String> {
    let body = fetch::body(&mut response, JSON_LONGEST).await?;
    Ok(serde_json::from_slice(&body).unwrap_or(Value::Null))
}

pub(super) fn strings(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Whether a server publishes where to sign in, which says it takes a login even when it
/// answers without one.
pub async fn publishes_login(server: &str) -> bool {
    let reach = Reach::of(&[server.to_owned()]);
    let Ok(client) = reach.client(PUBLISH_WAIT) else {
        return false;
    };
    let Ok(urls) = resource_metadata_urls(server) else {
        return false;
    };
    let urls: Vec<WebAddress> = urls
        .iter()
        .filter_map(|url| reach.admit(url).ok())
        .collect();
    futures_util::future::join_all(urls.iter().map(|url| fetch_json(&client, url)))
        .await
        .iter()
        .flatten()
        .any(|found| !strings(found, "authorization_servers").is_empty())
}

pub(super) struct Found {
    pub(super) resource: String,
    pub(super) issuer: String,
    pub(super) scope: Option<String>,
}

pub(super) async fn protected_resource(
    client: &reqwest::Client,
    reach: Reach,
    server: &str,
    earlier: Option<&Credential>,
) -> Result<Found, NotStarted> {
    let failed = |why: String| NotStarted::Failed(Unsigned::new(Snag::Unusable, why));
    let server_address = reach.admit(server).map_err(failed)?;
    let mut probe = client
        .post(server_address.url().clone())
        .header(
            reqwest::header::ACCEPT,
            "application/json, text/event-stream",
        )
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header("mcp-protocol-version", crate::relay::MODERN)
        .header("mcp-method", "server/discover")
        .body(
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "server/discover",
                "params": { "_meta": {
                    "io.modelcontextprotocol/protocolVersion": crate::relay::MODERN,
                    "io.modelcontextprotocol/clientCapabilities": {},
                } },
            })
            .to_string(),
        );
    if let Some(earlier) = earlier {
        probe = probe.bearer_auth(earlier.access_token.expose());
    }
    let probed = probe.send().await.map_err(|error| {
        NotStarted::Failed(Unsigned::new(
            Snag::Unreached,
            format!("the server did not answer: {error}"),
        ))
    })?;
    let status = probed.status().as_u16();
    let asked = probed
        .headers()
        .get(WWW_AUTHENTICATE)
        .and_then(|value| value.to_str().ok())
        .and_then(challenge);
    let refused = matches!(status, 401 | 403);
    let challenge = asked.unwrap_or_default();
    let resource_urls = match &challenge.resource_metadata {
        Some(url) => vec![url.clone()],
        None => resource_metadata_urls(server).map_err(failed)?,
    }
    .iter()
    .map(|url| reach.admit(url))
    .collect::<Result<Vec<_>, _>>()
    .map_err(|why| failed(format!("the server names where to sign in badly: {why}")))?;
    let mut protected = None;
    for url in &resource_urls {
        if let Some(found) = fetch_json(client, url).await {
            protected = Some(found);
            break;
        }
    }
    let protected = match protected {
        Some(protected) => protected,
        None if refused => {
            return Err(failed(String::from(
                "the server does not say where to sign in",
            )));
        }
        None => return Err(NotStarted::NotNeeded),
    };
    let canonical_server = canonical(server).map_err(failed)?;
    let resource = match protected.get("resource").and_then(Value::as_str) {
        Some(named) => {
            let named = canonical(named).map_err(failed)?;
            if !covers(&named, &canonical_server) {
                return Err(failed(format!(
                    "the server's sign-in is for {named}, not {canonical_server}"
                )));
            }
            named
        }
        None => canonical_server,
    };
    let issuer = strings(&protected, "authorization_servers")
        .into_iter()
        .next()
        .ok_or_else(|| failed(String::from("the server names no authorization server")))?;
    reach.admit(&issuer).map_err(|why| {
        failed(format!(
            "the server names an authorization server dotori does not use: {why}"
        ))
    })?;
    let supported = strings(&protected, "scopes_supported");
    let scope = scopes(
        &challenge,
        &supported,
        earlier.and_then(|earlier| earlier.scope.as_deref()),
    );
    Ok(Found {
        resource,
        issuer,
        scope,
    })
}

pub(super) fn joined(scopes: impl Iterator<Item = String>) -> Option<String> {
    let mut all: Vec<String> = Vec::new();
    for scope in scopes.flat_map(|scope| {
        scope
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    }) {
        if !all.contains(&scope) {
            all.push(scope);
        }
    }
    (!all.is_empty()).then(|| all.join(" "))
}

#[cfg(test)]
#[path = "discovery.test.rs"]
mod tests;
