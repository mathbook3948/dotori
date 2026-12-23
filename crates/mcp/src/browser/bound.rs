//! The sites whose logins this browser holds bound to this PC.
//!
//! A site can bind a login to a key the browser keeps in this PC's hardware (Device Bound Session
//! Credentials). Its cookies stop working within minutes on any other PC, and another PC's cookies
//! for the site are no login here. Such a site's cookies stay with the browser that logged in:
//! they are left out of the copy made for the owner's other PCs, and a copy taken from another PC
//! leaves them alone.
//!
//! The browser tells which sessions it holds over the DevTools protocol, a while after a tab asks.
//! `dotori-bound` in the profile keeps every session it told and has not said ended, a site and a
//! session id on each line, so a browser that just started knows them before it tells again. A
//! session that ended unheard only keeps its site's cookies on this PC.

use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::Value;

const KEPT: &str = "dotori-bound";

/// Sites, each named by its host, such as `example.com`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sites(BTreeSet<String>);

impl Sites {
    /// Whether a cookie for `domain` belongs to one of the sites.
    pub fn hold(&self, domain: &str) -> bool {
        let domain = domain.trim_start_matches('.');
        self.0.iter().any(|site| {
            domain == site
                || domain
                    .strip_suffix(site.as_str())
                    .is_some_and(|under| under.ends_with('.'))
        })
    }

    /// Whether the cookie belongs to one of the sites.
    pub(super) fn hold_cookie(&self, cookie: &Value) -> bool {
        cookie
            .get("domain")
            .and_then(Value::as_str)
            .is_some_and(|domain| self.hold(domain))
    }

    pub(super) fn with(mut self, more: &[String]) -> Self {
        self.0.extend(more.iter().cloned());
        self
    }

    pub(super) fn names(&self) -> Vec<String> {
        self.0.iter().cloned().collect()
    }
}

impl<const N: usize> From<[&str; N]> for Sites {
    fn from(sites: [&str; N]) -> Self {
        Self(sites.into_iter().map(str::to_owned).collect())
    }
}

#[derive(Debug, Default)]
struct Told {
    file: Option<PathBuf>,
    sessions: BTreeSet<(String, String)>,
}

impl Told {
    fn keep(&self) {
        let Some(file) = &self.file else {
            return;
        };
        let lines: String = self
            .sessions
            .iter()
            .map(|(site, id)| format!("{site} {id}\n"))
            .collect();
        if let Err(error) = std::fs::write(file, lines) {
            eprintln!("dotori: {}: {error}", file.display());
        }
    }
}

/// The bound sessions the running browser holds.
#[derive(Debug, Default)]
pub(crate) struct Bound {
    told: Mutex<Told>,
}

impl Bound {
    /// Starts over for the browser starting on `profile`, with what the browser there told last.
    pub(super) fn open(&self, profile: &Path) {
        let file = profile.join(KEPT);
        let sessions = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(site, id)| (site.to_owned(), id.to_owned()))
            .collect();
        *self.told.lock().expect("unpoisoned") = Told {
            file: Some(file),
            sessions,
        };
    }

    /// Takes `Network.deviceBoundSessionsAdded`: sessions the browser holds. They add to the ones
    /// known, as a browser may tell them before it has read all it kept, and only a session it
    /// says ended is dropped.
    pub(super) fn added(&self, params: &Value) {
        let sessions: Vec<(String, String)> = params
            .get("sessions")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(key_of)
            .collect();
        self.change(|told| told.extend(sessions));
    }

    /// Takes `Network.deviceBoundSessionEventOccurred`: a session made, changed or ended.
    pub(super) fn happened(&self, params: &Value) {
        if params.get("terminationEventDetails").is_some() {
            let ended = params
                .get("site")
                .and_then(Value::as_str)
                .and_then(host_of)
                .zip(params.get("sessionId").and_then(Value::as_str));
            if let Some((site, id)) = ended {
                self.change(|told| {
                    told.remove(&(site, id.to_owned()));
                });
            }
            return;
        }
        let made = ["creationEventDetails", "refreshEventDetails"]
            .into_iter()
            .find_map(|details| params.get(details)?.get("newSession"))
            .and_then(key_of);
        if let Some(made) = made {
            self.change(|told| {
                told.insert(made);
            });
        }
    }

    fn change(&self, change: impl FnOnce(&mut BTreeSet<(String, String)>)) {
        let mut told = self.told.lock().expect("unpoisoned");
        let before = told.sessions.clone();
        change(&mut told.sessions);
        if told.sessions != before {
            told.keep();
        }
    }

    /// The sites with a login bound to this PC.
    pub(crate) fn sites(&self) -> Sites {
        Sites(
            self.told
                .lock()
                .expect("unpoisoned")
                .sessions
                .iter()
                .map(|(site, _)| site.clone())
                .collect(),
        )
    }
}

fn key_of(session: &Value) -> Option<(String, String)> {
    let key = session.get("key")?;
    Some((
        host_of(key.get("site")?.as_str()?)?,
        key.get("id")?.as_str()?.to_owned(),
    ))
}

fn host_of(site: &str) -> Option<String> {
    let host = site
        .split_once("://")
        .map_or(site, |(_, rest)| rest)
        .split(['/', ':'])
        .next()?;
    (!host.is_empty() && !host.contains(' ')).then(|| host.to_ascii_lowercase())
}

#[cfg(test)]
#[path = "bound.test.rs"]
mod tests;
