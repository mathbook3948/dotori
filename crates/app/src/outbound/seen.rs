//! Which addresses carry nothing of the assistant's own: one it saw whole, the front page of a
//! site it saw named, and a search at a well known search engine, which only that engine reads. An
//! address on the PC itself carries nothing out, but a page could steer the assistant into a server
//! there with one, so it is free only on a port the owner wrote.

use std::collections::HashSet;

use dotori_http::on_this_machine;
use dotori_mcp::fetch::Url;

const SEARCHES: [(&str, &str); 4] = [
    ("www.google.com", "/search"),
    ("www.bing.com", "/search"),
    ("search.naver.com", "/search.naver"),
    ("search.daum.net", "/search"),
];

#[derive(Default)]
pub(super) struct Seen {
    whole: HashSet<String>,
    hosts: HashSet<String>,
    written: String,
    ports: HashSet<u16>,
}

impl Seen {
    /// Takes what the assistant wrote itself. An address in it does not count as seen when a
    /// later page shows it back, such as a search page that repeats the search.
    pub(super) fn wrote(&mut self, text: &str) {
        self.written.push('\n');
        self.written.push_str(&told_back(text));
    }

    /// Takes the addresses in `text`, which the owner wrote, and the servers on a PC in it, such as
    /// `localhost:3000`.
    pub(super) fn owner_wrote(&mut self, text: &str) {
        self.saw(text);
        self.ports.extend(servers(text));
    }

    /// Takes the addresses in `text`, which someone other than the assistant wrote.
    pub(super) fn saw(&mut self, text: &str) {
        for address in addresses(text) {
            if self.whole.contains(address) || self.is_written(address) {
                continue;
            }
            let Some(url) = web(address) else {
                continue;
            };
            if let Some(host) = url.host_str() {
                self.hosts.insert(host.to_owned());
            }
            self.whole.insert(url.to_string());
            if let Some(url) = web(&address.replace("&amp;", "&")) {
                self.whole.insert(url.to_string());
            }
        }
    }

    /// Takes the addresses `before` had seen.
    pub(super) fn also(&mut self, before: Self) {
        self.whole.extend(before.whole);
        self.hosts.extend(before.hosts);
        self.ports.extend(before.ports);
    }

    fn is_written(&self, address: &str) -> bool {
        let shown = told_back(address);
        let named = shown
            .split_once("://")
            .map_or(shown.as_str(), |(_, rest)| rest);
        self.written.contains(named.trim_end_matches('/'))
    }

    pub(super) fn frees(&self, address: &str) -> bool {
        let Some(url) = web(address.trim()) else {
            return false;
        };
        if on_this_machine(&url) {
            return url
                .port_or_known_default()
                .is_some_and(|port| self.ports.contains(&port));
        }
        self.whole.contains(url.as_str()) || self.front(&url) || searches(&url)
    }

    fn front(&self, url: &Url) -> bool {
        plain(url)
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none()
            && url.host_str().is_some_and(|host| self.hosts.contains(host))
    }
}

/// Whether `text`, an address or a page script, writes out an address on the PC itself.
pub(super) fn holds_a_server(text: &str) -> bool {
    servers(text).next().is_some()
}

fn servers(text: &str) -> impl Iterator<Item = u16> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || ".:/[]-_@".contains(c)))
        .filter_map(|word| {
            let word = word.trim_end_matches(['.', ':']);
            let whole = if word.contains("://") {
                Url::parse(word)
            } else {
                Url::parse(&format!("http://{word}"))
            };
            let url = whole.ok().filter(on_this_machine)?;
            url.port_or_known_default()
        })
}

fn told_back(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        let hex = after.get(..2).and_then(|digits| {
            let digits = std::str::from_utf8(digits).ok()?;
            u8::from_str_radix(digits, 16).ok()
        });
        match (first, hex) {
            (b'%', Some(byte)) => {
                bytes.push(byte);
                rest = &after[2..];
            }
            _ => {
                bytes.push(*first);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&bytes)
        .replace("&amp;", "&")
        .to_lowercase()
}

fn web(address: &str) -> Option<Url> {
    let url = Url::parse(address).ok()?;
    matches!(url.scheme(), "http" | "https").then_some(url)
}

fn plain(url: &Url) -> bool {
    url.username().is_empty() && url.password().is_none() && url.port().is_none()
}

fn searches(url: &Url) -> bool {
    plain(url)
        && url.scheme() == "https"
        && url.fragment().is_none()
        && url
            .host_str()
            .is_some_and(|host| SEARCHES.contains(&(host, url.path())))
}

fn addresses(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let start = ["http://", "https://"]
            .into_iter()
            .filter_map(|scheme| rest.find(scheme))
            .min()?;
        let from = &rest[start..];
        let end = from
            .find(|c: char| c.is_whitespace() || "<>\"'`()[]{}|\\^".contains(c))
            .unwrap_or(from.len());
        rest = &from[end..];
        Some(from[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_', '~']))
    })
}

#[cfg(test)]
#[path = "seen.test.rs"]
mod tests;
