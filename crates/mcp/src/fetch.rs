use std::io::Cursor;
use std::net::IpAddr;
use std::net::Ipv4Addr;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dotori_core::tool::Told;
use dotori_core::tool::ToolName;
use dotori_core::tool::quoted;
use dotori_document::Kind;
use dotori_secret::Secret;
use reqwest::Client;
use reqwest::Method;
use reqwest::StatusCode;
pub use reqwest::Url;
use reqwest::dns::Addrs;
use reqwest::dns::Name;
use reqwest::dns::Resolve;
use reqwest::dns::Resolving;
use reqwest::header::CONTENT_TYPE;
use reqwest::redirect;
use serde_json::Value;
use serde_json::json;

use crate::Given;
use crate::SAVED;
use crate::Tool;
use crate::ToolFuture;
use crate::browser::RUN;
use crate::charset;
use crate::downloads;
use crate::intranet;
use crate::intranet::OwnerNamed;
use crate::intranet::Place;
use crate::skills;

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_DOWNLOAD: usize = 5 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
/// The tool that reads a web page.
pub const FETCH_URL: &str = "fetch_url";
const DEFAULT_LENGTH: usize = 20_000;
const MAX_LENGTH: usize = 200_000;
pub(crate) const MAX_SENT: usize = 256 * 1024;
const MAX_HEADERS: usize = 50;
const METHODS: [Method; 6] = [
    Method::GET,
    Method::POST,
    Method::PUT,
    Method::PATCH,
    Method::DELETE,
    Method::HEAD,
];
const AGENT: &str = concat!("dotori/", env!("CARGO_PKG_VERSION"));

/// Reads a web page as Markdown. It reaches public addresses, and inside the owner's network only
/// a site the owner named, so a page cannot steer it into this machine or the local network.
#[derive(Debug)]
pub struct WebFetch {
    client: Client,
    staying: Client,
    inside: Client,
    inside_staying: Client,
    named: Option<Arc<dyn OwnerNamed>>,
    skills: Option<PathBuf>,
    work: Option<PathBuf>,
    browser: bool,
}

impl WebFetch {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            client: public_client(TIMEOUT)?,
            staying: client(TIMEOUT, redirect::Policy::none())?,
            inside: inside_client(TIMEOUT, same_host())?,
            inside_staying: inside_client(TIMEOUT, redirect::Policy::none())?,
            named: None,
            skills: None,
            work: None,
            browser: false,
        })
    }

    /// Reads a site inside the owner's network too, when `named` says the owner named it.
    #[must_use]
    pub fn with_named(mut self, named: Arc<dyn OwnerNamed>) -> Self {
        self.named = Some(named);
        self
    }

    /// Points the model at the browser, with its tools beside this one, when a site refuses
    /// what this fetches.
    #[must_use]
    pub fn with_browser(mut self) -> Self {
        self.browser = true;
        self
    }

    /// Saves a document the model fetches, such as a PDF, in the `downloads` folder of `work`
    /// for `read_document`, instead of refusing it as not text.
    #[must_use]
    pub fn with_downloads(mut self, work: PathBuf) -> Self {
        self.work = Some(work);
        self
    }

    /// Names the skill of the site in front of a page whose address has one in the skills folder.
    #[must_use]
    pub fn with_skills(mut self, folder: PathBuf) -> Self {
        self.skills = Some(folder);
        self
    }

    fn told(&self, reached: &str, text: String) -> String {
        match &self.skills {
            Some(folder) => skills::with_header(folder, Some(reached), text),
            None => text,
        }
    }

    async fn fetch(&self, arguments: Value) -> Result<String, String> {
        let url = arguments
            .get("url")
            .and_then(Value::as_str)
            .ok_or("`url` is required")?;
        let url = Url::parse(url).map_err(|error| format!("not a URL: {error}"))?;
        if self.browser && dotori_http::on_this_machine(&url) {
            return Err(Told::happened("A server on a PC itself is not fetched.")
                .next(format!("Open the address with {RUN}."))
                .text());
        }
        let client = match intranet::place(&url, self.named.as_ref()).await? {
            Place::Internet => &self.client,
            Place::Intranet | Place::ThisPc => &self.inside,
        };
        let start = number(&arguments, "start_index").unwrap_or(0);
        let length = number(&arguments, "max_length")
            .unwrap_or(DEFAULT_LENGTH)
            .clamp(1, MAX_LENGTH);
        let raw = arguments
            .get("raw")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut response = client.get(url).send().await.map_err(|error| {
            self.refused(
                None,
                format!("could not fetch: {}", chain(&error.without_url())),
            )
        })?;
        let status = response.status();
        let reached = response.url().to_string();
        let kind = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let body = body(&mut response, MAX_DOWNLOAD).await?;
        if let Some(work) = self.work.clone()
            && let Ok(Kind::Document(format)) = dotori_document::sniff(&mut Cursor::new(&body))
        {
            let from = response.url().clone();
            let saved =
                tokio::task::spawn_blocking(move || downloads::save(&work, &from, format, &body))
                    .await
                    .map_err(|error| error.to_string())??;
            let note = format!(
                "This address answered with a {} document, {SAVED} {}. Read it with \
                 read_document.",
                format.name(),
                saved.display()
            );
            return if status.is_success() {
                Ok(self.told(&reached, note))
            } else {
                Err(self.refused(
                    Some(status),
                    self.told(&reached, format!("the server answered {status}\n\n{note}")),
                ))
            };
        }
        let text = tokio::task::spawn_blocking(move || read(&kind, &body, raw))
            .await
            .map_err(|error| error.to_string())??;
        let page = window(&quoted(&text), start, length);
        if status.is_success() {
            Ok(self.told(&reached, page))
        } else {
            Err(self.refused(
                Some(status),
                self.told(&reached, format!("the server answered {status}\n\n{page}")),
            ))
        }
    }

    /// What the model reads when a fetch did not get the page: an address that answered it is
    /// gone stays a plain failure, and any other may still open in the browser, which a site
    /// treats like a person's.
    pub(crate) fn refused(&self, status: Option<StatusCode>, happened: String) -> String {
        let gone =
            status.is_some_and(|status| matches!(status, StatusCode::NOT_FOUND | StatusCode::GONE));
        let told = Told::happened(happened);
        if gone || !self.browser {
            return told.text();
        }
        told.next(format!(
            "Sites often refuse requests that do not come from a browser. Open the same \
             address with {RUN} and read it there before telling the owner the page cannot \
             be opened."
        ))
        .text()
    }
}

impl WebFetch {
    /// Sends one request as a routine's script asks, to a public address or a host inside the
    /// owner's network that the script holds something from the vault for, and gives back
    /// the answer's status, headers and body as text whatever the status.
    pub async fn request(&self, request: WebRequest) -> Result<WebAnswer, String> {
        let url = Url::parse(&request.url).map_err(|error| format!("not a URL: {error}"))?;
        let inside = request.inside && intranet::led_inside(&url).await;
        if !inside {
            allowed(&url)?;
        }
        let method = Method::from_bytes(request.method.to_ascii_uppercase().as_bytes())
            .ok()
            .filter(|method| METHODS.contains(method))
            .ok_or_else(|| format!("`{}` is not a method fetch sends", request.method))?;
        let client = match (inside, request.stay) {
            (true, true) => &self.inside_staying,
            (true, false) => &self.inside,
            (false, true) => &self.staying,
            (false, false) => &self.client,
        };
        let place = |url: &Url| {
            (
                url.scheme().to_owned(),
                url.host_str().map(str::to_ascii_lowercase),
            )
        };
        let asked = place(&url);
        let mut sending = client.request(method, url);
        for (name, value) in request.headers.iter().take(MAX_HEADERS) {
            sending = sending.header(name.as_str(), value.expose().as_str());
        }
        if let Some(body) = request.body {
            if body.len() > MAX_SENT {
                return Err(format!("the body is larger than {MAX_SENT} bytes"));
            }
            sending = sending.body(body);
        }
        let mut response = sending
            .send()
            .await
            .map_err(|error| format!("could not fetch: {}", chain(&error.without_url())))?;
        let status = response.status().as_u16();
        let answered = place(response.url());
        let elsewhere = answered.1.clone().filter(|_| answered != asked);
        let kind = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let headers = response
            .headers()
            .iter()
            .take(MAX_HEADERS)
            .filter_map(|(name, value)| {
                Some((
                    name.as_str().to_owned(),
                    Secret::new(value.to_str().ok()?.to_owned()),
                ))
            })
            .collect();
        let body = body(&mut response, MAX_DOWNLOAD).await?;
        Ok(WebAnswer {
            status,
            headers,
            body: charset::text(&kind, &body),
            elsewhere,
        })
    }
}

/// One request a routine's script sends. A header's value may be a credential, such as
/// `Authorization`, so it is held as a secret.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebRequest {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, Secret<String>)>,
    pub body: Option<String>,
    /// Whether the request carries something from the vault or a cookie, so an answer that
    /// redirects comes back to the script instead of taking it to another address.
    pub stay: bool,
    /// Whether the owner gave the script something from the vault for this very host, so it may be
    /// reached inside the owner's network too.
    pub inside: bool,
}

/// What came back for a [`WebRequest`]. A header's value may be a credential, such as
/// `Set-Cookie`, so it is held as a secret.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebAnswer {
    pub status: u16,
    pub headers: Vec<(String, Secret<String>)>,
    pub body: String,
    /// The host that answered, in lowercase, when redirects led away from the host asked or
    /// from its scheme.
    pub elsewhere: Option<String>,
}

impl Tool for WebFetch {
    fn name(&self) -> ToolName {
        ToolName::own(FETCH_URL)
    }

    fn description(&self) -> &str {
        "Fetches a public web page that needs no login and returns it as Markdown (or as raw \
         text with `raw`). Try it before the browser for any page: it is quicker and needs nothing \
         from the owner. Long pages come in parts: call again with the `start_index` the reply \
         names. A PDF, Word (DOCX or DOC), or Hangul (HWP or HWPX) document is saved to a file \
         instead, for read_document."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "url": { "type": "string", "description": "An http or https URL." },
                "max_length": { "type": "integer", "minimum": 1, "description": "Characters to return. Default 20000." },
                "start_index": { "type": "integer", "minimum": 0, "description": "Character to start from. Default 0." },
                "raw": { "type": "boolean", "description": "Return the page as fetched, without converting HTML." }
            },
            "required": ["url"]
        })
    }

    fn marks_next(&self) -> bool {
        true
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(async move { self.fetch(arguments).await.map(Given::from) })
    }
}

/// Reads small files, such as a site's icon, from public addresses only, the way [`WebFetch`]
/// reaches them.
#[derive(Debug)]
pub struct PublicGet {
    client: Client,
}

/// A file [`PublicGet`] read: the address it came from after redirects, its content type in
/// lowercase, and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Got {
    pub url: String,
    pub kind: String,
    pub body: Vec<u8>,
}

impl PublicGet {
    pub fn new(timeout: Duration) -> Result<Self, String> {
        Ok(Self {
            client: public_client(timeout)?,
        })
    }

    /// Reads `url` when the server answers with success and the file is at most `longest`
    /// bytes.
    pub async fn get(&self, url: &str, longest: usize) -> Result<Got, String> {
        let url = Url::parse(url).map_err(|error| format!("not a URL: {error}"))?;
        allowed(&url)?;
        let mut response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|error| format!("could not fetch: {}", chain(&error.without_url())))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("the server answered {status}"));
        }
        let url = response.url().to_string();
        let kind = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let body = body(&mut response, longest).await?;
        Ok(Got { url, kind, body })
    }
}

/// Reads files from public `https` addresses only, chunk by chunk, so a large file never sits
/// whole in memory. Every redirect must stay on `https` too. There is no limit on the whole
/// read, only on how long the server may go quiet, so a slow line still finishes.
#[derive(Debug)]
pub struct HttpsStream {
    client: Client,
}

impl HttpsStream {
    /// A reader that gives up when the server sends nothing for `stall`.
    pub fn new(stall: Duration) -> Result<Self, String> {
        let client = public_only(
            dotori_http::credential_free(redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= MAX_REDIRECTS {
                    attempt.error("too many redirects")
                } else if let Err(error) = https(attempt.url()) {
                    attempt.error(error)
                } else {
                    attempt.follow()
                }
            }))
            .connect_timeout(stall)
            .read_timeout(stall)
            .user_agent(AGENT),
        )
        .build()
        .map_err(|error| error.to_string())?;
        Ok(Self { client })
    }

    /// Hands each chunk of `url` to `take` as it comes, when the server answers with success
    /// and sends at most `longest` bytes.
    pub async fn each_chunk(
        &self,
        url: &str,
        longest: usize,
        take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        let url = Url::parse(url).map_err(|error| format!("not a URL: {error}"))?;
        https(&url)?;
        let mut response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|error| format!("could not fetch: {}", chain(&error.without_url())))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("the server answered {status}"));
        }
        let mut read = 0;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| format!("could not read: {}", chain(&error.without_url())))?
        {
            read += chunk.len();
            if read > longest {
                return Err(format!("the answer is larger than {longest} bytes"));
            }
            take(&chunk)?;
        }
        Ok(())
    }
}

/// Only `https` to a host that is not written as a private address.
pub fn https(url: &Url) -> Result<(), String> {
    if url.scheme() != "https" {
        return Err(format!(
            "`{}` URLs are not read here, only https",
            url.scheme()
        ));
    }
    allowed(url)
}

fn public_client(timeout: Duration) -> Result<Client, String> {
    client(
        timeout,
        redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error("too many redirects")
            } else if let Err(error) = allowed(attempt.url()) {
                attempt.error(error)
            } else {
                attempt.follow()
            }
        }),
    )
}

fn same_host() -> redirect::Policy {
    let host = |url: &Url| url.host_str().map(str::to_ascii_lowercase);
    redirect::Policy::custom(move |attempt| {
        let first = attempt.previous().first().and_then(host);
        if attempt.previous().len() >= MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else if first == host(attempt.url()) {
            attempt.follow()
        } else {
            let to = attempt.url().host_str().unwrap_or_default().to_owned();
            attempt.error(format!("it sends its readers on to {to}"))
        }
    })
}

fn inside_client(timeout: Duration, redirects: redirect::Policy) -> Result<Client, String> {
    dotori_http::credential_free(redirects)
        .timeout(timeout)
        .user_agent(AGENT)
        .dns_resolver(Reaches {
            proxies: named_proxies(),
            open: |address| public(address) || intranet::inside(address),
        })
        .build()
        .map_err(|error| error.to_string())
}

fn client(timeout: Duration, redirects: redirect::Policy) -> Result<Client, String> {
    public_only(
        dotori_http::credential_free(redirects)
            .timeout(timeout)
            .user_agent(AGENT),
    )
    .build()
    .map_err(|error| error.to_string())
}

/// `builder` made to reach only public addresses, whatever a name resolves to. A proxy the
/// environment names may be anywhere, and it resolves the names of what goes through it.
pub(crate) fn public_only(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    builder.dns_resolver(Reaches {
        proxies: named_proxies(),
        open: public,
    })
}

fn proxy_hosts(named: impl Iterator<Item = String>) -> Vec<String> {
    named
        .filter_map(|address| {
            let address = address.trim();
            let whole = if address.contains("://") {
                address.to_owned()
            } else {
                format!("http://{address}")
            };
            Url::parse(&whole)
                .ok()?
                .host_str()
                .map(|host| host.trim_end_matches('.').to_ascii_lowercase())
        })
        .collect()
}

pub(crate) async fn body(
    response: &mut reqwest::Response,
    longest: usize,
) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("could not read: {}", chain(&error.without_url())))?
    {
        if body.len() + chunk.len() > longest {
            return Err(format!("the answer is larger than {longest} bytes"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Only http and https to a host that is not written as a private address and is not a proxy
/// the environment names, whose name may resolve anywhere.
pub fn allowed(url: &Url) -> Result<(), String> {
    allowed_beside(url, &named_proxies())
}

fn named_proxies() -> Vec<String> {
    proxy_hosts(PROXIES.iter().filter_map(|name| std::env::var(name).ok()))
}

/// As [`allowed`], but also a host written as an address inside a private network, which opens
/// only when the owner named it.
pub(crate) fn askable(url: &Url) -> Result<(), String> {
    askable_beside(url, &named_proxies(), |address| {
        public(address) || intranet::inside(address)
    })
}

fn allowed_beside(url: &Url, proxies: &[String]) -> Result<(), String> {
    askable_beside(url, proxies, public)
}

fn askable_beside(
    url: &Url,
    proxies: &[String],
    open: impl Fn(IpAddr) -> bool,
) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!("`{}` URLs are not fetched", url.scheme()));
    }
    let host = url.host_str().ok_or("the URL has no host")?;
    if let Some(address) = intranet::literal(url)
        && !open(address)
    {
        return Err(format!("{host} is not a public address"));
    }
    let name = host.trim_end_matches('.').to_ascii_lowercase();
    if name == "localhost" || name.ends_with(".localhost") {
        return Err(format!("{host} is this machine"));
    }
    if proxies.contains(&name) {
        return Err(format!("{host} is the proxy, not a page"));
    }
    Ok(())
}

/// Whether an address is on the public internet.
pub(crate) fn public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_multicast()
                || a == 0
                || (a == 100 && (64..128).contains(&b))
                || (a == 198 && (b == 18 || b == 19))
                || (a == 192 && b == 0 && v4.octets()[2] == 0)
                || a >= 240)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return public(IpAddr::V4(v4));
            }
            let segments = v6.segments();
            let first = segments[0];
            if first == 0x2002 {
                let [a, b] = segments[1].to_be_bytes();
                let [c, d] = segments[2].to_be_bytes();
                return public(IpAddr::V4(Ipv4Addr::new(a, b, c, d)));
            }
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || segments[..6].iter().all(|segment| *segment == 0)
                || (first == 0x64 && segments[1] == 0xff9b)
                || (first == 0x2001 && segments[1] == 0)
                || (first == 0x2001 && segments[1] == 0xdb8)
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || (first & 0xffc0) == 0xfec0)
        }
    }
}

/// The page as the model reads it: HTML as Markdown, other text as it is.
pub(crate) fn read(kind: &str, body: &[u8], raw: bool) -> Result<String, String> {
    let text = charset::text(kind, body);
    if !raw && (kind.contains("html") || (kind.is_empty() && looks_like_html(&text))) {
        htmd::HtmlToMarkdown::builder()
            .skip_tags(vec![
                "script", "style", "noscript", "template", "svg", "head",
            ])
            .build()
            .convert(&text)
            .map_err(|error| format!("could not read the page: {error}"))
    } else if raw || readable(kind) {
        Ok(text)
    } else {
        Err(format!("the page is `{kind}`, not text"))
    }
}

/// `max_length` characters from `start`, with a note on where the rest begins.
pub(crate) fn window(text: &str, start: usize, length: usize) -> String {
    let total = text.chars().count();
    if start >= total {
        return format!("[nothing at start_index {start}; the page has {total} characters]");
    }
    let end = start.saturating_add(length).min(total);
    let part: String = text.chars().skip(start).take(end - start).collect();
    if end < total {
        format!(
            "{part}\n\n[the page goes on: {} more characters, call again with start_index {end}]",
            total - end
        )
    } else {
        part
    }
}

/// With a proxy the proxy looks names up, so only addresses written in the URL are checked here.
pub(crate) fn proxied() -> bool {
    PROXIES
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

const PROXIES: [&str; 6] = [
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "ALL_PROXY",
    "all_proxy",
];

fn number(arguments: &Value, key: &str) -> Option<usize> {
    arguments
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
}

fn readable(kind: &str) -> bool {
    kind.is_empty()
        || kind.starts_with("text/")
        || kind.contains("json")
        || kind.contains("xml")
        || kind.contains("javascript")
}

fn looks_like_html(text: &str) -> bool {
    let start: String = text
        .trim_start()
        .chars()
        .take(100)
        .collect::<String>()
        .to_ascii_lowercase();
    start.starts_with("<!doctype html") || start.starts_with("<html")
}

fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

struct Reaches {
    proxies: Vec<String>,
    open: fn(IpAddr) -> bool,
}

impl Resolve for Reaches {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        let proxy = self
            .proxies
            .contains(&host.trim_end_matches('.').to_ascii_lowercase());
        let open = self.open;
        Box::pin(async move {
            let found = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let addresses: Vec<SocketAddr> = found
                .filter(|address| proxy || open(address.ip()))
                .collect();
            if addresses.is_empty() {
                return Err(format!("{host} has no public address").into());
            }
            let addresses: Addrs = Box::new(addresses.into_iter());
            Ok(addresses)
        })
    }
}

#[cfg(test)]
#[path = "fetch.test.rs"]
mod tests;
