//! Which PC's browser each site was opened and logged in to, which picks the browser a site opens
//! in. What this PC's own browser did is written by the MCP server and told to the other PCs; what
//! theirs did is kept as they told it, so a site is also known to be on a PC that is off.

use dotori_connectors::versioned::immediate;
use dotori_mcp::browser::Copied;
use dotori_mcp::site;
use dotori_mcp::trail::Seen;
use rusqlite::OptionalExtension;
use rusqlite::params;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use crate::keychain;

use super::PcStore;

const HERE: &str = "";
const COPIED: &str = "copied_logins";
const OURS: &str = "logins ours";
const OURS_MS: &str = "logins_ours_ms";

/// A host of a site a PC's browser was on: when it last showed itself there, when the owner's
/// login was last typed there, and when it last asked for a login instead, in milliseconds since
/// the Unix epoch. `opened_ms` is 0 when it never showed itself. PCs on 0.1.18 tell of a whole
/// site, with no `host`, and leave out what they do not know here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Visited {
    pub(crate) site: String,
    #[serde(default)]
    pub(crate) host: String,
    pub(crate) opened_ms: i64,
    pub(crate) logged_in_ms: Option<i64>,
    #[serde(default)]
    pub(crate) shut_ms: Option<i64>,
}

/// A PC whose browser was on a host of a site, by its key, or `None` for this PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct On {
    pub(crate) pc: Option<String>,
    pub(crate) host: String,
    pub(crate) opened_ms: i64,
    pub(crate) logged_in_ms: Option<i64>,
    pub(crate) shut_ms: Option<i64>,
}

pub(super) fn visit(
    connection: &rusqlite::Connection,
    pc: &str,
    visited: &Visited,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO site_browsers (site, host, pc, opened_ms, logged_in_ms, shut_ms) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
         ON CONFLICT (site, host, pc) DO UPDATE SET \
         opened_ms = MAX(opened_ms, excluded.opened_ms), \
         logged_in_ms = MAX(COALESCE(logged_in_ms, excluded.logged_in_ms), \
         COALESCE(excluded.logged_in_ms, logged_in_ms)), \
         shut_ms = MAX(COALESCE(shut_ms, excluded.shut_ms), \
         COALESCE(excluded.shut_ms, shut_ms))",
        params![
            visited.site,
            visited.host,
            pc,
            visited.opened_ms,
            visited.logged_in_ms,
            visited.shut_ms
        ],
    )?;
    Ok(())
}

impl PcStore {
    /// Notes how the page at `address` stood in the browser here at `at_ms`.
    pub(super) fn visited(&self, address: &str, at_ms: i64, seen: Seen) -> Result<(), String> {
        let (Some(site), Some(host)) = (site::site_of(address), site::host_of(address)) else {
            return Ok(());
        };
        let visited = Visited {
            site,
            host,
            opened_ms: if seen == Seen::Open { at_ms } else { 0 },
            logged_in_ms: (seen == Seen::LoggedIn).then_some(at_ms),
            shut_ms: (seen == Seen::Shut).then_some(at_ms),
        };
        self.with(|connection| visit(connection, HERE, &visited))
    }

    /// When the page at `host` of `site` last asked for a login here, if it did since `since_ms`.
    pub(crate) fn shut_here(
        &self,
        site: &str,
        host: &str,
        since_ms: i64,
    ) -> Result<Option<i64>, String> {
        self.with(|connection| {
            connection
                .query_row(
                    "SELECT shut_ms FROM site_browsers WHERE site = ?1 AND host = ?2 AND pc = ?3 \
                     AND shut_ms >= ?4 AND shut_ms > opened_ms",
                    params![site, host, HERE, since_ms],
                    |row| row.get(0),
                )
                .optional()
        })
    }

    /// The sites the browser here was on at `since_ms` or later.
    pub(crate) fn sites_here(&self, since_ms: i64) -> Result<Vec<Visited>, String> {
        self.with(|connection| {
            let mut select = connection.prepare_cached(
                "SELECT site, host, opened_ms, logged_in_ms, shut_ms FROM site_browsers \
                 WHERE pc = ?1 AND MAX(opened_ms, COALESCE(logged_in_ms, 0), \
                 COALESCE(shut_ms, 0)) >= ?2 ORDER BY site, host",
            )?;
            select
                .query_map(params![HERE, since_ms], |row| {
                    Ok(Visited {
                        site: row.get(0)?,
                        host: row.get(1)?,
                        opened_ms: row.get(2)?,
                        logged_in_ms: row.get(3)?,
                        shut_ms: row.get(4)?,
                    })
                })?
                .collect()
        })
    }

    /// Keeps the sites the browser of the PC with the key `pc` was on, as it told them.
    pub(crate) fn keep_sites_of(&self, pc: &str, sites: &[Visited]) -> Result<(), String> {
        if pc == HERE {
            return Err(String::from("a PC without a key told of its sites"));
        }
        self.with(|connection| {
            immediate(connection, |connection| {
                sites
                    .iter()
                    .try_for_each(|visited| visit(connection, pc, visited))
            })
        })
    }

    /// The PCs whose browsers were on `site`, by host.
    pub(crate) fn browsers_on(&self, site: &str) -> Result<Vec<On>, String> {
        self.with(|connection| {
            let mut select = connection.prepare_cached(
                "SELECT pc, host, opened_ms, logged_in_ms, shut_ms FROM site_browsers \
                 WHERE site = ?1 ORDER BY pc, host",
            )?;
            select
                .query_map([site], |row| {
                    let pc: String = row.get(0)?;
                    Ok(On {
                        pc: (pc != HERE).then_some(pc),
                        host: row.get(1)?,
                        opened_ms: row.get(2)?,
                        logged_in_ms: row.get(3)?,
                        shut_ms: row.get(4)?,
                    })
                })?
                .collect()
        })
    }

    /// Notes every site an older dotori had cookies of in the one browser all PCs shared, when
    /// that browser was here, so those sites go on opening here. They count as opened when that
    /// copy was made, so what another PC's browser did since goes first. The copy is dropped.
    pub(crate) fn take_over_shared_browser(&self) -> Result<(), String> {
        let Some(sealed) = self.sealed(OURS)? else {
            return Ok(());
        };
        let key = self.seal_key()?;
        let sites = keychain::open(&key, OURS, &sealed)
            .ok()
            .and_then(|opened| serde_json::from_slice::<Value>(&opened).ok())
            .map(|copy| sites_in(&copy))
            .unwrap_or_default();
        let at = self
            .kept(OURS_MS)?
            .and_then(|at| at.parse().ok())
            .unwrap_or(0);
        self.with(|connection| {
            immediate(connection, |connection| {
                for site in &sites {
                    let visited = Visited {
                        site: site.clone(),
                        host: String::new(),
                        opened_ms: at,
                        logged_in_ms: None,
                        shut_ms: None,
                    };
                    visit(connection, HERE, &visited)?;
                }
                connection.execute("DELETE FROM sealed WHERE name = ?1", [OURS])?;
                connection.execute("DELETE FROM kept WHERE key = ?1", [OURS_MS])?;
                Ok(())
            })
        })
    }
}

fn sites_in(copy: &Value) -> Vec<String> {
    let cookies = copy.get("cookies").unwrap_or(copy).as_array();
    let mut sites: Vec<String> = cookies
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|cookie| site::of_host(cookie.get("domain")?.as_str()?))
        .collect();
    sites.sort();
    sites.dedup();
    sites
}

impl Copied for PcStore {
    fn are_copies(&self) -> bool {
        self.kept(COPIED).ok().flatten().is_some()
    }

    fn cleared(&self) -> Result<(), String> {
        self.with(|connection| {
            connection.execute("DELETE FROM kept WHERE key = ?1", [COPIED])?;
            Ok(())
        })
    }
}
