use std::fmt;

use reqwest::Url;
use serde::Deserialize;
use serde::Serialize;
use url::Host;

/// An address that came from somewhere dotori does not control, such as a server's metadata or
/// a page, checked to be a web page and nothing else: `https`, or `http` to this machine, with no
/// user name or password in it. Only this type reaches the browser opener and the sign-in
/// requests, so another scheme, such as `file:` or `search-ms:`, never gets to the system.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct WebAddress(Url);

impl WebAddress {
    pub fn parse(text: &str) -> Result<Self, String> {
        let url = Url::parse(text).map_err(|error| format!("not a web address: {error}"))?;
        match url.scheme() {
            "https" => {}
            "http" if loopback(&url) => {}
            "http" => return Err(String::from("a web address off this machine must be https")),
            other => return Err(format!("`{other}` addresses are not web pages")),
        }
        if url.host_str().is_none_or(str::is_empty) {
            return Err(String::from("the web address has no host"));
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(String::from(
                "the web address has a user name or password in it",
            ));
        }
        Ok(Self(url))
    }

    pub fn url(&self) -> &Url {
        &self.0
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// Whether the address is on this machine.
    pub fn on_this_machine(&self) -> bool {
        loopback(&self.0)
    }
}

fn loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            name == "localhost" || name.ends_with(".localhost")
        }
        None => false,
    }
}

impl fmt::Display for WebAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl TryFrom<String> for WebAddress {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<WebAddress> for String {
    fn from(address: WebAddress) -> Self {
        address.0.into()
    }
}
