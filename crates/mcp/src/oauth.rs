//! Signing in to an MCP server that takes OAuth: the server names its authorization server, dotori
//! registers itself there, the owner signs in in their browser, and the browser comes back to a
//! port on this PC with a code dotori trades for tokens.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use dotori_secret::Secret;
use reqwest::Url;
use reqwest::header::WWW_AUTHENTICATE;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use sha2::Digest as _;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::time;

const EARLY_MS: i64 = 60_000;
const FETCH_WAIT: Duration = Duration::from_secs(20);
const PUBLISH_WAIT: Duration = Duration::from_secs(5);
const REQUEST_LONGEST: usize = 16 * 1024;

/// Where a login is kept. dotori keeps it in its vault; refreshed tokens are written back so
/// that every process and PC that uses the server sees them.
pub trait Store: Send + Sync {
    fn read(&self, name: &str) -> Option<Secret<String>>;
    fn write(&self, name: &str, value: &str) -> Result<(), String>;

    /// Whether this process may refresh the logins kept here. Where several PCs share a login,
    /// only one refreshes it, because a server that rotates refresh tokens refuses the one the
    /// other PC spent, and may sign the login out everywhere. The others use what it wrote back.
    fn refreshes(&self) -> bool {
        true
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

/// Milliseconds since the Unix epoch, as logins count time.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

/// A login to one or several servers of one authorization server, kept as JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credential {
    pub issuer: String,
    pub token_endpoint: String,
    pub client_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<Secret<String>>,
    pub resources: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub access_token: Secret<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<Secret<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<i64>,
}

impl Credential {
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    pub fn text(&self) -> String {
        serde_json::to_string(self).expect("a credential is JSON")
    }

    /// Whether the token runs out within a minute of `now_ms` and can be refreshed.
    pub fn due(&self, now_ms: i64) -> bool {
        self.refresh_token.is_some() && self.expires_at_ms.is_some_and(|at| at - EARLY_MS <= now_ms)
    }
}

/// Why a refresh did not give a new token.
#[derive(Debug, PartialEq, Eq)]
pub enum RefreshFailed {
    /// The authorization server no longer takes the refresh token: the owner signs in again.
    Refused(String),
    /// The server could not be asked, so the same token may work later.
    Unreached(String),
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

fn random(bytes: usize) -> Result<String, String> {
    let mut buffer = vec![0_u8; bytes];
    getrandom::fill(&mut buffer).map_err(|error| format!("no random source: {error}"))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buffer))
}

/// The S256 code challenge of a PKCE verifier.
pub fn code_challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier))
}

async fn fetch_json(client: &reqwest::Client, url: &str) -> Option<Value> {
    let response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.json().await.ok()
}

fn strings(value: &Value, key: &str) -> Vec<String> {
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

/// A login that waits for the owner in the browser.
#[derive(Debug)]
pub struct Started {
    /// The page the owner opens to sign in.
    pub authorize_url: String,
    listener: TcpListener,
    back: Back,
    verifier: Secret<String>,
    redirect_uri: String,
    token_endpoint: String,
    client_id: String,
    client_secret: Option<Secret<String>>,
    resources: Vec<String>,
    scope: Option<String>,
}

#[derive(Clone, Debug)]
struct Back {
    state: String,
    issuer: String,
    iss_required: bool,
    pages: Arc<Pages>,
}

/// What the browser is shown when it comes back from a sign-in. The app that asks for the
/// sign-in draws them, so they look like the app.
#[derive(Clone, Debug, Default)]
pub struct Pages {
    /// The page for a sign-in that came back with its code.
    pub came_back: String,
    /// The page for a sign-in that came back without one.
    pub went_wrong: String,
}

/// Why a login could not start.
#[derive(Debug, PartialEq, Eq)]
pub enum NotStarted {
    /// The server answered without asking for a login.
    NotNeeded,
    /// The authorization server takes neither a registered client nor one that registers
    /// itself, so the owner gives a client id made for dotori.
    NeedsClientId,
    Failed(Unsigned),
}

/// What kind of trouble stopped a sign-in, which is what the owner is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snag {
    /// The server or its sign-in did not answer.
    Unreached,
    /// The server's sign-in is set up in a way dotori cannot use.
    Unusable,
    /// The sign-in ended in the browser without letting dotori in.
    Ended,
    /// The browser did not come back in time.
    Late,
    /// The sign-in refused to give dotori its tokens.
    Refused,
    /// Something on this PC went wrong.
    Other,
}

/// A sign-in that did not finish: its kind, and the details for the log.
#[derive(Debug, PartialEq, Eq)]
pub struct Unsigned {
    pub snag: Snag,
    pub why: String,
}

impl Unsigned {
    fn new(snag: Snag, why: impl Into<String>) -> Self {
        Self {
            snag,
            why: why.into(),
        }
    }
}

impl std::fmt::Display for Unsigned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::fmt::Display for NotStarted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotNeeded => f.write_str("the server needs no login"),
            Self::NeedsClientId => f.write_str(
                "the server's sign-in takes only apps registered with it; give a client id",
            ),
            Self::Failed(unsigned) => unsigned.fmt(f),
        }
    }
}

/// Whether a server publishes where to sign in, which says it takes a login even when it
/// answers without one.
pub async fn publishes_login(server: &str) -> bool {
    let Ok(client) = reqwest::Client::builder()
        .timeout(PUBLISH_WAIT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return false;
    };
    let Ok(urls) = resource_metadata_urls(server) else {
        return false;
    };
    futures_util::future::join_all(urls.iter().map(|url| fetch_json(&client, url)))
        .await
        .iter()
        .flatten()
        .any(|found| !strings(found, "authorization_servers").is_empty())
}

/// A client the owner registered for dotori.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnClient {
    pub id: String,
    pub secret: Option<Secret<String>>,
}

/// What a login is asked for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wanted<'a> {
    /// The login kept now, whose token tells a server that wants more permission what it
    /// already has.
    pub earlier: Option<&'a Credential>,
    /// A client the owner registered for dotori, if any.
    pub client: Option<&'a OwnClient>,
    /// The scope to ask for, when the owner's connector names it.
    pub scope: Option<&'a str>,
    /// What the browser is shown when it comes back; blank pages when none are given.
    pub pages: Option<&'a Arc<Pages>>,
}

struct Found {
    resource: String,
    issuer: String,
    scope: Option<String>,
}

async fn protected_resource(
    client: &reqwest::Client,
    server: &str,
    earlier: Option<&Credential>,
) -> Result<Found, NotStarted> {
    let failed = |why: String| NotStarted::Failed(Unsigned::new(Snag::Unusable, why));
    let mut probe = client
        .post(server)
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
    };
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

fn joined(scopes: impl Iterator<Item = String>) -> Option<String> {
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

/// Asks the servers of one connector how to sign in to them and readies the browser's way
/// back. One sign-in covers all of them, so they must name the same authorization server.
pub async fn start(servers: &[String], wanted: Wanted<'_>) -> Result<Started, NotStarted> {
    let failed = |why: String| NotStarted::Failed(Unsigned::new(Snag::Unusable, why));
    let here = |why: String| NotStarted::Failed(Unsigned::new(Snag::Other, why));
    let client = reqwest::Client::builder()
        .timeout(FETCH_WAIT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| here(error.to_string()))?;
    if servers.is_empty() {
        return Err(here(String::from("there is no server to sign in to")));
    }
    let mut found: Vec<Found> = Vec::new();
    for server in servers {
        match protected_resource(&client, server, wanted.earlier).await {
            Ok(guarded) => found.push(guarded),
            Err(NotStarted::NotNeeded) => {}
            Err(other) => return Err(other),
        }
    }
    let first = found.first().ok_or(NotStarted::NotNeeded)?;
    let named = canonical(&first.issuer).map_err(failed)?;
    for other in &found {
        if canonical(&other.issuer).map_err(failed)? != named {
            return Err(failed(format!(
                "the servers name different authorization servers: {} and {}",
                first.issuer, other.issuer
            )));
        }
    }
    let issuer_url = first.issuer.clone();
    let mut metadata = None;
    for url in authorization_metadata_urls(&issuer_url).map_err(failed)? {
        if let Some(found) = fetch_json(&client, &url).await {
            metadata = Some(found);
            break;
        }
    }
    let metadata =
        metadata.ok_or_else(|| failed(format!("{issuer_url} does not describe its sign-in")))?;
    let issuer = match metadata.get("issuer").and_then(Value::as_str) {
        Some(described) if canonical(described).as_deref() == Ok(named.as_str()) => {
            described.to_owned()
        }
        _ => return Err(failed(format!("{issuer_url} describes another issuer"))),
    };
    if !strings(&metadata, "code_challenge_methods_supported")
        .iter()
        .any(|method| method == "S256")
    {
        return Err(failed(format!("{issuer} does not offer PKCE with S256")));
    }
    let endpoint = |key: &str| {
        metadata
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| failed(format!("{issuer} gives no {key}")))
    };
    let authorization_endpoint = endpoint("authorization_endpoint")?;
    let token_endpoint = endpoint("token_endpoint")?;
    let iss_required = metadata
        .get("authorization_response_iss_parameter_supported")
        .and_then(Value::as_bool)
        == Some(true);
    let scope = match wanted.scope {
        Some(given) => joined(std::iter::once(given.to_owned())),
        None => joined(found.iter().filter_map(|server| server.scope.clone())),
    };
    let resources: Vec<String> = found.iter().map(|server| server.resource.clone()).collect();
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|error| here(format!("no port for the browser to come back to: {error}")))?;
    let port = listener
        .local_addr()
        .map_err(|error| here(error.to_string()))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let (client_id, client_secret) = match wanted.client {
        Some(own) => (own.id.clone(), own.secret.clone()),
        None => {
            let registration = metadata
                .get("registration_endpoint")
                .and_then(Value::as_str)
                .ok_or(NotStarted::NeedsClientId)?;
            register(&client, registration, &redirect_uri, scope.as_deref())
                .await
                .map_err(NotStarted::Failed)?
        }
    };
    let state = random(32).map_err(here)?;
    let verifier = Secret::new(random(48).map_err(here)?);
    let mut authorize =
        Url::parse(&authorization_endpoint).map_err(|error| failed(error.to_string()))?;
    {
        let mut query = authorize.query_pairs_mut();
        query
            .append_pair("response_type", "code")
            .append_pair("client_id", &client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("code_challenge", &code_challenge(verifier.expose()))
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state);
        for resource in &resources {
            query.append_pair("resource", resource);
        }
        if let Some(scope) = &scope {
            query.append_pair("scope", scope);
        }
    }
    Ok(Started {
        authorize_url: authorize.to_string(),
        listener,
        back: Back {
            state,
            issuer,
            iss_required,
            pages: wanted.pages.cloned().unwrap_or_default(),
        },
        verifier,
        redirect_uri,
        token_endpoint,
        client_id,
        client_secret,
        resources,
        scope,
    })
}

async fn register(
    client: &reqwest::Client,
    endpoint: &str,
    redirect_uri: &str,
    scope: Option<&str>,
) -> Result<(String, Option<Secret<String>>), Unsigned> {
    let mut asked = json!({
        "client_name": "dotori",
        "application_type": "native",
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    if let Some(scope) = scope {
        asked["scope"] = json!(scope);
    }
    let response = client
        .post(endpoint)
        .json(&asked)
        .send()
        .await
        .map_err(|error| {
            Unsigned::new(
                Snag::Unreached,
                format!("registering with the sign-in failed: {error}"),
            )
        })?;
    let status = response.status();
    let given: Value = response.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let said = given
            .get("error_description")
            .or_else(|| given.get("error"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        return Err(Unsigned::new(
            Snag::Unusable,
            format!("the sign-in refused to register dotori ({status}) {said}"),
        ));
    }
    let client_id = given
        .get("client_id")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            Unsigned::new(
                Snag::Unusable,
                "the sign-in registered dotori without a client id",
            )
        })?;
    let secret = given
        .get("client_secret")
        .and_then(Value::as_str)
        .map(|secret| Secret::new(secret.to_owned()));
    Ok((client_id.to_owned(), secret))
}

impl Started {
    /// Waits up to `wait` for the browser to come back, then trades the code for tokens.
    pub async fn finish(self, wait: Duration, now_ms: i64) -> Result<Credential, Unsigned> {
        let code = time::timeout(wait, self.code())
            .await
            .map_err(|_| Unsigned::new(Snag::Late, "the sign-in was not finished in time"))??;
        let client = reqwest::Client::builder()
            .timeout(FETCH_WAIT)
            .build()
            .map_err(|error| Unsigned::new(Snag::Other, error.to_string()))?;
        let mut form = vec![
            ("grant_type", String::from("authorization_code")),
            ("code", code),
            ("redirect_uri", self.redirect_uri.clone()),
            ("client_id", self.client_id.clone()),
            ("code_verifier", self.verifier.expose().clone()),
        ];
        form.extend(
            self.resources
                .iter()
                .map(|resource| ("resource", resource.clone())),
        );
        if let Some(secret) = &self.client_secret {
            form.push(("client_secret", secret.expose().clone()));
        }
        let tokens = token_request(&client, &self.token_endpoint, &form)
            .await
            .map_err(|failed| match failed {
                RefreshFailed::Refused(why) => Unsigned::new(Snag::Refused, why),
                RefreshFailed::Unreached(why) => Unsigned::new(Snag::Unreached, why),
            })?;
        Ok(given(
            Credential {
                issuer: self.back.issuer,
                token_endpoint: self.token_endpoint,
                client_id: self.client_id,
                client_secret: self.client_secret,
                resources: self.resources,
                scope: self.scope,
                access_token: Secret::default(),
                refresh_token: None,
                expires_at_ms: None,
            },
            &tokens,
            now_ms,
        ))
    }

    async fn code(&self) -> Result<String, Unsigned> {
        let mut visits = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                accepted = self.listener.accept() => {
                    let (stream, _) = accepted
                        .map_err(|error| Unsigned::new(Snag::Other, error.to_string()))?;
                    visits.spawn(self.back.clone().visit(stream));
                }
                Some(Ok(Some(done))) = visits.join_next() => {
                    return done.map_err(|why| Unsigned::new(Snag::Ended, why));
                }
            }
        }
    }
}

async fn respond(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await
}

impl Back {
    async fn visit(self, mut stream: TcpStream) -> Option<Result<String, String>> {
        let mut read = Vec::new();
        let mut buffer = [0_u8; 2048];
        while !read.windows(4).any(|end| end == b"\r\n\r\n") && read.len() < REQUEST_LONGEST {
            match stream.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(n) => read.extend_from_slice(&buffer[..n]),
            }
        }
        let head = String::from_utf8_lossy(&read);
        let target = head
            .lines()
            .next()
            .and_then(|line| line.strip_prefix("GET "))
            .and_then(|rest| rest.split(' ').next())?;
        let url = Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
        if url.path() != "/callback" {
            let _ = respond(&mut stream, "404 Not Found", "text/plain", b"").await;
            return None;
        }
        let answer = self.answer(&url);
        let page = if answer.is_ok() {
            &self.pages.came_back
        } else {
            &self.pages.went_wrong
        };
        let _ = respond(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            page.as_bytes(),
        )
        .await;
        match answer {
            Ok(code) => Some(Ok(code)),
            Err(None) => None,
            Err(Some(why)) => Some(Err(why)),
        }
    }

    fn answer(&self, url: &Url) -> Result<String, Option<String>> {
        let param = |key: &str| {
            url.query_pairs()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.into_owned())
        };
        if param("state").as_deref() != Some(self.state.as_str()) {
            return Err(None);
        }
        match param("iss") {
            Some(iss) if iss != self.issuer => {
                return Err(Some(String::from(
                    "the sign-in came back from another issuer",
                )));
            }
            None if self.iss_required => {
                return Err(Some(String::from(
                    "the sign-in came back without its issuer",
                )));
            }
            _ => {}
        }
        if let Some(error) = param("error") {
            let about = param("error_description")
                .map(|about| format!(": {about}"))
                .unwrap_or_default();
            return Err(Some(format!("the sign-in ended with {error}{about}")));
        }
        param("code").ok_or_else(|| Some(String::from("the sign-in came back without a code")))
    }
}

async fn token_request(
    client: &reqwest::Client,
    endpoint: &str,
    form: &[(&str, String)],
) -> Result<Value, RefreshFailed> {
    let response = client
        .post(endpoint)
        .header(reqwest::header::ACCEPT, "application/json")
        .form(form)
        .send()
        .await
        .map_err(|error| RefreshFailed::Unreached(format!("the token endpoint: {error}")))?;
    let status = response.status();
    let body: Value = response.json().await.unwrap_or(Value::Null);
    if status.is_success() && body.get("access_token").and_then(Value::as_str).is_some() {
        return Ok(body);
    }
    let said = body
        .get("error_description")
        .or_else(|| body.get("error"))
        .and_then(Value::as_str)
        .unwrap_or("no reason given");
    let why = format!("the token endpoint answered {status}: {said}");
    if status.is_client_error() {
        Err(RefreshFailed::Refused(why))
    } else {
        Err(RefreshFailed::Unreached(why))
    }
}

fn given(mut credential: Credential, tokens: &Value, now_ms: i64) -> Credential {
    let text = |key: &str| tokens.get(key).and_then(Value::as_str).map(str::to_owned);
    if let Some(access) = text("access_token") {
        credential.access_token = Secret::new(access);
    }
    if let Some(refresh) = text("refresh_token") {
        credential.refresh_token = Some(Secret::new(refresh));
    }
    if let Some(scope) = text("scope") {
        credential.scope = Some(scope);
    }
    credential.expires_at_ms = tokens
        .get("expires_in")
        .and_then(Value::as_i64)
        .map(|seconds| now_ms + seconds * 1000);
    credential
}

/// Trades a login's refresh token for a new access token. A refresh token the server does not
/// hand back again stays.
pub async fn refresh(credential: &Credential, now_ms: i64) -> Result<Credential, RefreshFailed> {
    let Some(refresh_token) = &credential.refresh_token else {
        return Err(RefreshFailed::Refused(String::from(
            "the login has no refresh token",
        )));
    };
    let client = reqwest::Client::builder()
        .timeout(FETCH_WAIT)
        .build()
        .map_err(|error| RefreshFailed::Unreached(error.to_string()))?;
    let mut form = vec![
        ("grant_type", String::from("refresh_token")),
        ("refresh_token", refresh_token.expose().clone()),
        ("client_id", credential.client_id.clone()),
    ];
    form.extend(
        credential
            .resources
            .iter()
            .map(|resource| ("resource", resource.clone())),
    );
    if let Some(secret) = &credential.client_secret {
        form.push(("client_secret", secret.expose().clone()));
    }
    let tokens = token_request(&client, &credential.token_endpoint, &form).await?;
    Ok(given(credential.clone(), &tokens, now_ms))
}

#[cfg(test)]
#[path = "oauth.test.rs"]
mod tests;
