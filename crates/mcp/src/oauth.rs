//! Signing in to an MCP server that takes OAuth: the server names its authorization server, dotori
//! registers itself there, the owner signs in in their browser, and the browser comes back to a
//! port on this PC with a code dotori trades for tokens.

use std::time::Duration;

use base64::Engine as _;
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
    fn read(&self, name: &str) -> Option<String>;
    fn write(&self, name: &str, value: &str) -> Result<(), String>;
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
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credential {
    pub issuer: String,
    pub token_endpoint: String,
    pub client_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    pub resources: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<i64>,
}

impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credential")
            .field("issuer", &self.issuer)
            .field("token_endpoint", &self.token_endpoint)
            .field("client_id", &self.client_id)
            .field("resources", &self.resources)
            .field("scope", &self.scope)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish_non_exhaustive()
    }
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
pub struct Started {
    /// The page the owner opens to sign in.
    pub authorize_url: String,
    listener: TcpListener,
    back: Back,
    verifier: String,
    redirect_uri: String,
    token_endpoint: String,
    client_id: String,
    client_secret: Option<String>,
    resources: Vec<String>,
    scope: Option<String>,
}

#[derive(Clone)]
struct Back {
    state: String,
    issuer: String,
    iss_required: bool,
}

impl std::fmt::Debug for Started {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Started")
            .field("authorize_url", &self.authorize_url)
            .finish_non_exhaustive()
    }
}

/// Why a login could not start.
#[derive(Debug, PartialEq, Eq)]
pub enum NotStarted {
    /// The server answered without asking for a login.
    NotNeeded,
    /// The authorization server takes neither a registered client nor one that registers
    /// itself, so the owner gives a client id made for dotori.
    NeedsClientId,
    Failed(String),
}

impl std::fmt::Display for NotStarted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotNeeded => f.write_str("the server needs no login"),
            Self::NeedsClientId => f.write_str(
                "the server's sign-in takes only apps registered with it; give a client id",
            ),
            Self::Failed(why) => f.write_str(why),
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
#[derive(Clone, PartialEq, Eq)]
pub struct OwnClient {
    pub id: String,
    pub secret: Option<String>,
}

impl std::fmt::Debug for OwnClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnClient")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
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
}

const ISSUER_PARAMETERS: &[(&str, &[(&str, &str)])] = &[(
    "https://accounts.google.com",
    &[("access_type", "offline"), ("prompt", "consent")],
)];

fn issuer_parameters(issuer: &str) -> &'static [(&'static str, &'static str)] {
    ISSUER_PARAMETERS
        .iter()
        .find(|(known, _)| canonical(issuer).is_ok_and(|issuer| issuer == *known))
        .map_or(&[], |(_, parameters)| parameters)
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
    let failed = NotStarted::Failed;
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
        probe = probe.bearer_auth(&earlier.access_token);
    }
    let probed = probe
        .send()
        .await
        .map_err(|error| failed(format!("the server did not answer: {error}")))?;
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
    let failed = NotStarted::Failed;
    let client = reqwest::Client::builder()
        .timeout(FETCH_WAIT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| failed(error.to_string()))?;
    if servers.is_empty() {
        return Err(failed(String::from("there is no server to sign in to")));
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
        .map_err(|error| failed(format!("no port for the browser to come back to: {error}")))?;
    let port = listener
        .local_addr()
        .map_err(|error| failed(error.to_string()))?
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
                .map_err(failed)?
        }
    };
    let state = random(32).map_err(failed)?;
    let verifier = random(48).map_err(failed)?;
    let mut authorize =
        Url::parse(&authorization_endpoint).map_err(|error| failed(error.to_string()))?;
    {
        let mut query = authorize.query_pairs_mut();
        query
            .append_pair("response_type", "code")
            .append_pair("client_id", &client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("code_challenge", &code_challenge(&verifier))
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state);
        for resource in &resources {
            query.append_pair("resource", resource);
        }
        if let Some(scope) = &scope {
            query.append_pair("scope", scope);
        }
        for (key, value) in issuer_parameters(&issuer) {
            query.append_pair(key, value);
        }
    }
    Ok(Started {
        authorize_url: authorize.to_string(),
        listener,
        back: Back {
            state,
            issuer,
            iss_required,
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
) -> Result<(String, Option<String>), String> {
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
        .map_err(|error| format!("registering with the sign-in failed: {error}"))?;
    let status = response.status();
    let given: Value = response.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let said = given
            .get("error_description")
            .or_else(|| given.get("error"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        return Err(format!(
            "the sign-in refused to register dotori ({status}) {said}"
        ));
    }
    let client_id = given
        .get("client_id")
        .and_then(Value::as_str)
        .ok_or("the sign-in registered dotori without a client id")?;
    let secret = given
        .get("client_secret")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok((client_id.to_owned(), secret))
}

const CAME_BACK: &str = "<!doctype html><meta charset=utf-8><title>dotori</title>\
<body style=\"font:16px system-ui;margin:4em auto;max-width:28em\">\
<p>dotori is signed in. You can close this tab.</p><p>dotori에 로그인했어요. 이 탭은 닫아도 돼요.</p>";
const WENT_WRONG: &str = "<!doctype html><meta charset=utf-8><title>dotori</title>\
<body style=\"font:16px system-ui;margin:4em auto;max-width:28em\">\
<p>The sign-in did not finish. Go back to dotori and try again.</p>\
<p>로그인을 마치지 못했어요. dotori로 돌아가 다시 해 주세요.</p>";

impl Started {
    /// Waits up to `wait` for the browser to come back, then trades the code for tokens.
    pub async fn finish(self, wait: Duration, now_ms: i64) -> Result<Credential, String> {
        let code = time::timeout(wait, self.code())
            .await
            .map_err(|_| String::from("the sign-in was not finished in time"))??;
        let client = reqwest::Client::builder()
            .timeout(FETCH_WAIT)
            .build()
            .map_err(|error| error.to_string())?;
        let mut form = vec![
            ("grant_type", String::from("authorization_code")),
            ("code", code),
            ("redirect_uri", self.redirect_uri.clone()),
            ("client_id", self.client_id.clone()),
            ("code_verifier", self.verifier.clone()),
        ];
        form.extend(
            self.resources
                .iter()
                .map(|resource| ("resource", resource.clone())),
        );
        if let Some(secret) = &self.client_secret {
            form.push(("client_secret", secret.clone()));
        }
        let tokens = token_request(&client, &self.token_endpoint, &form)
            .await
            .map_err(|failed| match failed {
                RefreshFailed::Refused(why) | RefreshFailed::Unreached(why) => why,
            })?;
        Ok(given(
            Credential {
                issuer: self.back.issuer,
                token_endpoint: self.token_endpoint,
                client_id: self.client_id,
                client_secret: self.client_secret,
                resources: self.resources,
                scope: self.scope,
                access_token: String::new(),
                refresh_token: None,
                expires_at_ms: None,
            },
            &tokens,
            now_ms,
        ))
    }

    async fn code(&self) -> Result<String, String> {
        let mut visits = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                accepted = self.listener.accept() => {
                    let (stream, _) = accepted.map_err(|error| error.to_string())?;
                    visits.spawn(self.back.clone().visit(stream));
                }
                Some(Ok(Some(done))) = visits.join_next() => return done,
            }
        }
    }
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
            let _ = stream
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                )
                .await;
            return None;
        }
        let answer = self.answer(&url);
        let page = if answer.is_ok() {
            CAME_BACK
        } else {
            WENT_WRONG
        };
        let _ = stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{page}",
                    page.len()
                )
                .as_bytes(),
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
        credential.access_token = access;
    }
    if let Some(refresh) = text("refresh_token") {
        credential.refresh_token = Some(refresh);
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
        ("refresh_token", refresh_token.clone()),
        ("client_id", credential.client_id.clone()),
    ];
    form.extend(
        credential
            .resources
            .iter()
            .map(|resource| ("resource", resource.clone())),
    );
    if let Some(secret) = &credential.client_secret {
        form.push(("client_secret", secret.clone()));
    }
    let tokens = token_request(&client, &credential.token_endpoint, &form).await?;
    Ok(given(credential.clone(), &tokens, now_ms))
}

#[cfg(test)]
#[path = "oauth.test.rs"]
mod tests;
