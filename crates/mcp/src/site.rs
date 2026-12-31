//! The site an address belongs to: the name someone registered, with every host under it, so
//! `mail.example.com` and `accounts.example.com` are one site.

use std::net::IpAddr;

use reqwest::Url;

/// The site `address` belongs to, when it is on the web.
pub fn site_of(address: &str) -> Option<String> {
    of_host(&host_of(address)?)
}

/// The host of `address`, when it is on the web.
pub fn host_of(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    Some(url.host_str()?.trim_matches('.').to_ascii_lowercase())
}

/// The site `host` or a cookie's domain belongs to. An IP address and a name of one word are
/// sites of their own.
pub fn of_host(host: &str) -> Option<String> {
    let host = host.trim_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if bare.parse::<IpAddr>().is_ok() {
        return Some(bare.to_owned());
    }
    let site = psl::domain_str(&host).map(str::to_owned);
    Some(site.unwrap_or(host))
}

#[cfg(test)]
#[path = "site.test.rs"]
mod tests;
