//! Which PC's browser a call goes to: the PC it names, else the one the site is logged in on,
//! else the one that opened it last, else the one that serves what belongs in no PC's. A call that opens
//! no site goes where its tab last was. An address such as `localhost` means another server on each
//! PC, so it goes to the PC the sub-session or routine runs on, and the main session names one.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use dotori_core::lock::locked;
use dotori_mcp::Tab;
use dotori_mcp::fetch::Url;
use dotori_mcp::site;
use serde_json::Value;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::main_session::Linked;
use crate::pc_store::On;
use crate::pc_store::PcStore;
use crate::places;

const ON_A_PC: &str = "localhost";
const TAB_KEPT: Duration = Duration::from_secs(24 * 60 * 60);

/// What the browser calls of a linked PC go by.
#[derive(Clone)]
pub(crate) struct BrowserLinks {
    pub(crate) linked: Linked,
    pub(crate) store: PcStore,
    /// The PC whose browser the owner's windows show.
    pub(crate) shown: watch::Receiver<Option<String>>,
    /// Whether the vault keeps an account for a site, so any PC can log in to it.
    pub(crate) has_account: Arc<dyn Fn(&str) -> bool + Send + Sync>,
}

#[derive(Clone, Debug)]
struct Stood {
    pc: String,
    site: Option<String>,
    named: bool,
    at: Instant,
}

/// The PC a call goes to, and whether its tab was on another before.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Picked {
    pub(super) pc: String,
    pub(super) moved: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Wish {
    pc: Option<String>,
    site: Option<String>,
    on_a_pc: bool,
}

#[derive(Default)]
pub(super) struct Picks {
    stood: Mutex<HashMap<Tab, Stood>>,
}

impl Picks {
    /// Picks the PC for a call with `input` from `tab`, and keeps that the tab is there now.
    pub(super) fn pick(
        &self,
        links: &BrowserLinks,
        tab: &Tab,
        input: &str,
    ) -> Result<Picked, String> {
        let wish = Wish::of(input);
        let mut tabs = locked(&self.stood);
        let stood = tabs.get(tab).cloned();
        let named = match &wish.pc {
            Some(name) => Some(links.linked.pc_named(name)?),
            None => None,
        };
        let pc = match (&named, &wish.site) {
            (Some(pc), _) => pc.clone(),
            (None, Some(site)) if wish.on_a_pc => links.for_server(tab, site, stood.as_ref())?,
            (None, Some(site)) => links.for_site(site, stood.as_ref())?,
            (None, None) => links.for_open_page(tab, stood.as_ref())?,
        };
        let was_there = stood.as_ref().filter(|stood| stood.pc == pc);
        let now = Stood {
            named: named.is_some() || was_there.is_some_and(|stood| stood.named),
            site: wish
                .site
                .or_else(|| was_there.and_then(|stood| stood.site.clone())),
            pc: pc.clone(),
            at: Instant::now(),
        };
        let moved = was_there.is_none();
        tabs.retain(|_, stood| stood.at.elapsed() < TAB_KEPT);
        tabs.insert(tab.clone(), now);
        Ok(Picked { pc, moved })
    }
}

impl BrowserLinks {
    fn runs(&self, pc: &str) -> bool {
        pc == self.linked.own || self.linked.hub.linked().iter().any(|(key, _)| key == pc)
    }

    fn home(&self) -> String {
        self.linked
            .browser_home()
            .filter(|home| self.runs(home))
            .unwrap_or_else(|| self.linked.own.clone())
    }

    fn for_open_page(&self, tab: &Tab, stood: Option<&Stood>) -> Result<String, String> {
        match stood {
            Some(stood) if self.runs(&stood.pc) => Ok(stood.pc.clone()),
            Some(stood) => Err(format!(
                "the page is open in the browser on {}, which is off or asleep now; open the \
                 page again by its address",
                self.linked.hub.name_of(&stood.pc)
            )),
            None => Ok((*tab == Tab::Main)
                .then(|| self.shown.borrow().clone())
                .flatten()
                .filter(|shown| self.runs(shown))
                .unwrap_or_else(|| self.home())),
        }
    }

    fn for_server(&self, tab: &Tab, site: &str, stood: Option<&Stood>) -> Result<String, String> {
        if let Some(stood) = stood
            && stood.site.as_deref() == Some(site)
            && self.runs(&stood.pc)
        {
            return Ok(stood.pc.clone());
        }
        if *tab == Tab::Main && !self.linked.hub.approved().is_empty() {
            return Err(places::unsaid(&self.linked).text());
        }
        Ok(self.linked.own.clone())
    }

    fn for_site(&self, site: &str, stood: Option<&Stood>) -> Result<String, String> {
        let stays = stood.filter(|stood| stood.named && self.runs(&stood.pc));
        if let Some(stood) = stays
            && stood.site.as_deref() == Some(site)
        {
            return Ok(stood.pc.clone());
        }
        let known = self.known_on(site)?;
        let latest = |at: fn(&On) -> Option<i64>, only_running: bool| {
            known
                .iter()
                .filter(|(pc, _)| !only_running || self.runs(pc))
                .filter_map(|(pc, on)| at(on).map(|at| (at, pc)))
                .max()
                .map(|(_, pc)| pc.clone())
        };
        let logged_in: fn(&On) -> Option<i64> = |on| on.logged_in_ms;
        if let Some(pc) = latest(logged_in, true) {
            return Ok(pc);
        }
        if let Some(off) = latest(logged_in, false) {
            if (self.has_account)(site) {
                return Ok(self.home());
            }
            return Err(format!(
                "the owner is logged in to {site} in the browser on {}, which is off or asleep \
                 now, and the vault keeps no account to log in with on another PC; tell the owner \
                 which PC to turn on, or name another PC in `pc` to open the site there logged out",
                self.linked.hub.name_of(&off)
            ));
        }
        Ok(latest(|on| Some(on.opened_ms), true)
            .or_else(|| stays.map(|stood| stood.pc.clone()))
            .unwrap_or_else(|| self.home()))
    }

    fn known_on(&self, site: &str) -> Result<Vec<(String, On)>, String> {
        let approved = self.linked.hub.approved();
        Ok(self
            .store
            .browsers_on(site)?
            .into_iter()
            .map(|on| {
                let pc = on.pc.clone().unwrap_or_else(|| self.linked.own.clone());
                (pc, on)
            })
            .filter(|(pc, _)| *pc == self.linked.own || approved.contains(pc))
            .collect())
    }
}

impl Wish {
    fn of(input: &str) -> Self {
        let input: Value = serde_json::from_str(input).unwrap_or_default();
        let text = |key: &str| input.get(key).and_then(Value::as_str);
        let address = text("url").or_else(|| text("code").and_then(first_opened));
        let on_a_pc = address
            .and_then(|address| Url::parse(address).ok())
            .is_some_and(|url| dotori_http::on_this_machine(&url));
        Self {
            pc: text("pc")
                .map(str::trim)
                .filter(|pc| !pc.is_empty())
                .map(str::to_owned),
            site: if on_a_pc {
                Some(String::from(ON_A_PC))
            } else {
                address.and_then(site::site_of)
            },
            on_a_pc,
        }
    }
}

fn first_opened(code: &str) -> Option<&str> {
    code.split(".goto(").skip(1).find_map(|rest| {
        let rest = rest.trim_start();
        let quote = rest.chars().next().filter(|c| "'\"`".contains(*c))?;
        let (address, _) = rest.get(1..)?.split_once(quote)?;
        let whole = quote != '`' || !address.contains("${");
        whole.then_some(address)
    })
}

#[cfg(test)]
#[path = "picks.test.rs"]
mod tests;
