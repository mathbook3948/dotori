//! Which PC's browser each site was opened and logged in to, which picks the browser a site opens
//! in. What this PC's own browser did is written by the MCP server and told to the other PCs; what
//! theirs did is kept as they told it, so a site is also known to be on a PC that is off.

use dotori_connectors::versioned::immediate;
use dotori_mcp::browser::Copied;
use dotori_mcp::site;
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

/// A site a PC's browser was on: when it was last opened there, and when the owner's login was
/// last typed there, in milliseconds since the Unix epoch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Visited {
    pub(crate) site: String,
    pub(crate) opened_ms: i64,
    pub(crate) logged_in_ms: Option<i64>,
}

/// A PC whose browser was on a site, by its key, or `None` for this PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct On {
    pub(crate) pc: Option<String>,
    pub(crate) opened_ms: i64,
    pub(crate) logged_in_ms: Option<i64>,
}

pub(super) fn visit(
    connection: &rusqlite::Connection,
    pc: &str,
    visited: &Visited,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO site_browsers (site, pc, opened_ms, logged_in_ms) VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT (site, pc) DO UPDATE SET \
         opened_ms = MAX(opened_ms, excluded.opened_ms), \
         logged_in_ms = MAX(COALESCE(logged_in_ms, excluded.logged_in_ms), \
         COALESCE(excluded.logged_in_ms, logged_in_ms))",
        params![visited.site, pc, visited.opened_ms, visited.logged_in_ms],
    )?;
    Ok(())
}

impl PcStore {
    /// Notes that the browser here was on the site of `origin` at `at_ms`, and that the owner
    /// logged in there then when `logged_in`.
    pub(super) fn visited(&self, origin: &str, at_ms: i64, logged_in: bool) -> Result<(), String> {
        let Some(site) = site::site_of(origin) else {
            return Ok(());
        };
        let visited = Visited {
            site,
            opened_ms: at_ms,
            logged_in_ms: logged_in.then_some(at_ms),
        };
        self.with(|connection| visit(connection, HERE, &visited))
    }

    /// The sites the browser here was on at `since_ms` or later.
    pub(crate) fn sites_here(&self, since_ms: i64) -> Result<Vec<Visited>, String> {
        self.with(|connection| {
            let mut select = connection.prepare_cached(
                "SELECT site, opened_ms, logged_in_ms FROM site_browsers WHERE pc = ?1 \
                 AND opened_ms >= ?2 ORDER BY site",
            )?;
            select
                .query_map(params![HERE, since_ms], |row| {
                    Ok(Visited {
                        site: row.get(0)?,
                        opened_ms: row.get(1)?,
                        logged_in_ms: row.get(2)?,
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

    /// The PCs whose browsers were on `site`.
    pub(crate) fn browsers_on(&self, site: &str) -> Result<Vec<On>, String> {
        self.with(|connection| {
            let mut select = connection.prepare_cached(
                "SELECT pc, opened_ms, logged_in_ms FROM site_browsers WHERE site = ?1 ORDER BY pc",
            )?;
            select
                .query_map([site], |row| {
                    let pc: String = row.get(0)?;
                    Ok(On {
                        pc: (pc != HERE).then_some(pc),
                        opened_ms: row.get(1)?,
                        logged_in_ms: row.get(2)?,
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
                        opened_ms: at,
                        logged_in_ms: None,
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
