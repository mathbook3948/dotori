//! How the browser presents itself: the user agent and client hints of the windowed browser it
//! is, the same in pages, frames, workers and the requests they all send.
//!
//! A headless Chrome names itself `HeadlessChrome` wherever DevTools has not reached, such as a
//! service worker or the request that fetches its script. So the browser starts with the windowed
//! user agent on its command line, which reaches every request, and DevTools gives every page,
//! frame and worker the client hints that go with it, since the command line empties them. Both
//! come from what the same browser reported once without them, kept in its profile until its
//! version changes.

use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use serde_json::json;
use tokio::time;

use super::Kind;
use crate::cdp::Cdp;

const KEPT: &str = "dotori-agent";
const ASKED: &str = "http://127.0.0.1:9/";
const HINTS: &str = "(async () => location.href === 'http://127.0.0.1:9/' && navigator.userAgentData \
    ? navigator.userAgentData.getHighEntropyValues(['architecture', 'bitness', 'formFactors', \
    'fullVersionList', 'model', 'platformVersion', 'wow64']) : null)()";
const NO_ICON: &str = "PGxpbmsgcmVsPSJpY29uIiBocmVmPSJkYXRhOiwiPg==";
const READ_WAIT: Duration = Duration::from_secs(10);
const READ_POLL: Duration = Duration::from_millis(50);

/// The user agent and client hints the browser shows sites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Agent {
    /// The browser's full version, from `Browser.getVersion`'s product.
    pub(crate) version: String,
    /// The user agent of the windowed browser.
    pub(crate) agent: String,
    pub(crate) platform: String,
    pub(crate) platform_version: String,
    pub(crate) architecture: String,
    pub(crate) bitness: String,
    pub(crate) model: String,
    pub(crate) wow64: bool,
    pub(crate) form_factors: Vec<String>,
    /// Each brand with its major version.
    pub(crate) brands: Vec<(String, String)>,
    /// Each brand with its full version.
    pub(crate) full: Vec<(String, String)>,
}

impl Agent {
    /// What `Emulation.setUserAgentOverride` and `Network.setUserAgentOverride` take.
    pub(crate) fn overriding(&self) -> Value {
        let listed = |brands: &[(String, String)]| {
            brands
                .iter()
                .map(|(brand, version)| json!({ "brand": brand, "version": version }))
                .collect::<Vec<_>>()
        };
        json!({
            "userAgent": self.agent,
            "userAgentMetadata": {
                "brands": listed(&self.brands),
                "fullVersionList": listed(&self.full),
                "fullVersion": self.version,
                "platform": self.platform,
                "platformVersion": self.platform_version,
                "architecture": self.architecture,
                "bitness": self.bitness,
                "model": self.model,
                "mobile": false,
                "wow64": self.wow64,
                "formFactors": self.form_factors,
            }
        })
    }

    /// The look kept in `profile`, if any.
    pub(crate) fn kept(profile: &Path) -> Option<Self> {
        Self::parse(&std::fs::read_to_string(profile.join(KEPT)).ok()?)
    }

    pub(crate) fn keep(&self, profile: &Path) -> Result<(), String> {
        std::fs::write(profile.join(KEPT), self.lines()).map_err(|error| error.to_string())
    }

    pub(crate) fn forget(profile: &Path) {
        let _ = std::fs::remove_file(profile.join(KEPT));
    }

    /// One `name value` line each, a brand's version after its last space.
    pub(crate) fn lines(&self) -> String {
        let mut lines = vec![
            format!("version {}", self.version),
            format!("agent {}", self.agent),
            format!("platform {}", self.platform),
            format!("platform-version {}", self.platform_version),
            format!("architecture {}", self.architecture),
            format!("bitness {}", self.bitness),
            format!("model {}", self.model),
            format!("wow64 {}", self.wow64),
        ];
        lines.extend(
            self.form_factors
                .iter()
                .map(|each| format!("form-factor {each}")),
        );
        lines.extend(
            self.brands
                .iter()
                .map(|(brand, version)| format!("brand {brand} {version}")),
        );
        lines.extend(
            self.full
                .iter()
                .map(|(brand, version)| format!("full {brand} {version}")),
        );
        lines.join("\n") + "\n"
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        let mut agent = Self {
            version: String::new(),
            agent: String::new(),
            platform: String::new(),
            platform_version: String::new(),
            architecture: String::new(),
            bitness: String::new(),
            model: String::new(),
            wow64: false,
            form_factors: Vec::new(),
            brands: Vec::new(),
            full: Vec::new(),
        };
        let branded = |rest: &str| {
            rest.rsplit_once(' ')
                .map(|(brand, version)| (brand.to_owned(), version.to_owned()))
        };
        for line in text.lines() {
            let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
            match name {
                "version" => rest.clone_into(&mut agent.version),
                "agent" => rest.clone_into(&mut agent.agent),
                "platform" => rest.clone_into(&mut agent.platform),
                "platform-version" => rest.clone_into(&mut agent.platform_version),
                "architecture" => rest.clone_into(&mut agent.architecture),
                "bitness" => rest.clone_into(&mut agent.bitness),
                "model" => rest.clone_into(&mut agent.model),
                "wow64" => agent.wow64 = rest == "true",
                "form-factor" => agent.form_factors.push(rest.to_owned()),
                "brand" => agent.brands.push(branded(rest)?),
                "full" => agent.full.push(branded(rest)?),
                _ => return None,
            }
        }
        (!agent.version.is_empty() && !agent.agent.is_empty() && !agent.brands.is_empty())
            .then_some(agent)
    }

    /// The look of the windowed browser, from `version` (`Browser.getVersion`) and `hints`
    /// (`getHighEntropyValues`) that the headless browser reported: its `Headless` names become
    /// the windowed browser's.
    pub(crate) fn windowed(kind: Kind, version: &Value, hints: &Value) -> Result<Self, String> {
        let text = |value: &Value, key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("the browser gave no {key}"))
        };
        let full_version = text(version, "product")?
            .rsplit_once('/')
            .map(|(_, version)| version.to_owned())
            .ok_or("the browser's product has no version")?;
        let agent = text(version, "userAgent")?.replace("HeadlessChrome", "Chrome");
        let brands = |key: &str| -> Result<Vec<(String, String)>, String> {
            let listed = hints
                .get(key)
                .and_then(Value::as_array)
                .ok_or_else(|| format!("the browser gave no {key}"))?;
            Ok(listed
                .iter()
                .filter_map(|each| {
                    let brand = each.get("brand")?.as_str()?;
                    let version = each.get("version")?.as_str()?.to_owned();
                    if !brand.contains("Headless") {
                        return Some((brand.to_owned(), version));
                    }
                    windowed_brand(kind).map(|brand| (brand.to_owned(), version))
                })
                .collect())
        };
        Ok(Self {
            version: full_version,
            agent,
            platform: text(hints, "platform")?,
            platform_version: text(hints, "platformVersion")?,
            architecture: text(hints, "architecture")?,
            bitness: text(hints, "bitness")?,
            model: text(hints, "model")?,
            wow64: hints.get("wow64").and_then(Value::as_bool).unwrap_or(false),
            form_factors: hints
                .get("formFactors")
                .and_then(Value::as_array)
                .map(|each| {
                    each.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            brands: brands("brands")?,
            full: brands("fullVersionList")?,
        })
    }
}

fn windowed_brand(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Chrome => Some("Google Chrome"),
        Kind::Edge => Some("Microsoft Edge"),
        Kind::Testing | Kind::Custom => None,
    }
}

/// The browser's full version, from `Browser.getVersion`.
pub(crate) fn version_of(version: &Value) -> Option<&str> {
    version
        .get("product")
        .and_then(Value::as_str)
        .and_then(|product| product.rsplit_once('/'))
        .map(|(_, version)| version)
}

/// Reads the client hints of the page `session` shows, by opening a page that never leaves the
/// browser: its request is answered here. Takes the browser's events, so only for a browser
/// started for this alone.
pub(crate) async fn read_hints(cdp: &Cdp, session: &str) -> Result<Value, String> {
    let mut events = cdp
        .events()
        .ok_or("the browser's events are already taken")?;
    cdp.send(
        "Fetch.enable",
        json!({ "patterns": [{ "urlPattern": format!("{ASKED}*"), "requestStage": "Request" }] }),
        Some(session),
    )
    .await?;
    let answering = async {
        while let Some(event) = events.recv().await {
            if event.get("method").and_then(Value::as_str) != Some("Fetch.requestPaused") {
                continue;
            }
            let Some(request) = event.pointer("/params/requestId").cloned() else {
                continue;
            };
            let answered = event.get("sessionId").and_then(Value::as_str);
            let _ = cdp.post(
                "Fetch.fulfillRequest",
                json!({
                    "requestId": request,
                    "responseCode": 200,
                    "responseHeaders": [{ "name": "content-type", "value": "text/html" }],
                    "body": NO_ICON,
                }),
                answered,
            );
        }
    };
    let reading = async {
        cdp.send("Page.navigate", json!({ "url": ASKED }), Some(session))
            .await?;
        time::timeout(READ_WAIT, async {
            loop {
                let read = cdp
                    .send(
                        "Runtime.evaluate",
                        json!({ "expression": HINTS, "returnByValue": true, "awaitPromise": true }),
                        Some(session),
                    )
                    .await;
                if let Some(hints) = read
                    .ok()
                    .and_then(|read| read.pointer("/result/value").cloned())
                    .filter(Value::is_object)
                {
                    return hints;
                }
                time::sleep(READ_POLL).await;
            }
        })
        .await
        .map_err(|_| String::from("the browser did not show its client hints in time"))
    };
    tokio::select! {
        () = answering => Err(String::from("the browser connection closed")),
        read = reading => read,
    }
}
