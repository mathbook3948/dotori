//! Which PC's browser a call goes to: the PC it names, else the one the site is logged in on,
//! else the one that opened it last, else the one that serves what belongs in no PC's. A PC where
//! the site asked for a login since counts for nothing while another has it open, and a login on
//! the very host of the address goes before one elsewhere on its site. A call that opens
//! no site goes where its tab last was. An address such as `localhost` means another server on each
//! PC, so it goes to the PC the sub-session or routine runs on, and the main session names one.

use std::collections::BTreeMap;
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
use crate::pc_store::PcStore;
use crate::places;

const ON_A_PC: &str = "localhost";
const TAB_KEPT: Duration = Duration::from_secs(24 * 60 * 60);

type HasAccount = Arc<dyn Fn(&str, bool) -> bool + Send + Sync>;

/// What the browser calls of a linked PC go by.
#[derive(Clone)]
pub(crate) struct BrowserLinks {
    pub(crate) linked: Linked,
    pub(crate) store: PcStore,
    /// The PC whose browser the owner's windows show.
    pub(crate) shown: watch::Receiver<Option<String>>,
    /// Whether the vault keeps an account for a site, so any PC can log in to it, and with `true`
    /// whether one of them needs no OK of the owner's.
    pub(crate) has_account: HasAccount,
}

#[derive(Clone, Debug)]
struct Stood {
    pc: String,
    site: Option<Site>,
    named: bool,
    at: Instant,
}

/// The PC a call goes to, whether its tab was on another before, and the site it opens.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Picked {
    pub(super) pc: String,
    pub(super) moved: bool,
    pub(super) site: Option<Site>,
}

/// Where an address leads: the site, and the host of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Site {
    pub(super) name: String,
    pub(super) host: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Last {
    on_host: Option<i64>,
    on_site: Option<i64>,
}

#[derive(Debug, Default)]
struct Known {
    logged_in: Last,
    opened: Last,
    shut: Option<i64>,
}

impl Known {
    fn is_shut(&self) -> bool {
        self.shut.is_some_and(|shut| {
            Some(shut) > self.opened.on_host && Some(shut) >= self.logged_in.on_site
        })
    }

    fn has_login(&self) -> bool {
        self.logged_in.on_site.is_some()
    }

    fn was_open(&self) -> bool {
        self.opened.on_site.is_some()
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Wish {
    pc: Option<String>,
    site: Option<Site>,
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
            (None, Some(site)) => links.for_site(tab, site, stood.as_ref())?,
            (None, None) => links.for_open_page(tab, stood.as_ref())?,
        };
        let was_there = stood.as_ref().filter(|stood| stood.pc == pc);
        let now = Stood {
            named: named.is_some() || was_there.is_some_and(|stood| stood.named),
            site: wish
                .site
                .clone()
                .or_else(|| was_there.and_then(|stood| stood.site.clone())),
            pc: pc.clone(),
            at: Instant::now(),
        };
        let moved = was_there.is_none();
        tabs.retain(|_, stood| stood.at.elapsed() < TAB_KEPT);
        tabs.insert(tab.clone(), now);
        Ok(Picked {
            pc,
            moved,
            site: wish.site.filter(|_| !wish.on_a_pc),
        })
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

    fn for_server(&self, tab: &Tab, site: &Site, stood: Option<&Stood>) -> Result<String, String> {
        if let Some(stood) = stood
            && stood.site.as_ref() == Some(site)
            && self.runs(&stood.pc)
        {
            return Ok(stood.pc.clone());
        }
        if *tab == Tab::Main && !self.linked.hub.approved().is_empty() {
            return Err(places::unsaid(&self.linked).text());
        }
        Ok(self.linked.own.clone())
    }

    fn for_site(&self, tab: &Tab, site: &Site, stood: Option<&Stood>) -> Result<String, String> {
        let known = self.known_on(site)?;
        let stays = stood.filter(|stood| stood.named && self.runs(&stood.pc));
        if let Some(stood) = stays
            && stood.site.as_ref().is_some_and(|was| was.name == site.name)
            && !known.get(&stood.pc).is_some_and(Known::is_shut)
        {
            return Ok(stood.pc.clone());
        }
        if let Some(pc) = self.logged_in(&known, true) {
            return Ok(pc);
        }
        if let Some(off) = self.logged_in(&known, false) {
            if self.can_log_in(tab, site) {
                return Ok(self.home());
            }
            return Err(format!(
                "the owner is logged in to {} in the browser on {}, which is off or asleep \
                 now, and the vault keeps no account you can log in with on another PC; tell the owner \
                 which PC to turn on, or name another PC in `pc` to open the site there logged out",
                site.name,
                self.linked.hub.name_of(&off)
            ));
        }
        let last = |known: &BTreeMap<String, Known>, key: fn(&Known) -> Last| {
            known
                .iter()
                .filter(|(pc, known)| self.runs(pc) && key(known).on_site.is_some())
                .max_by_key(|(_, known)| key(known))
                .map(|(pc, _)| pc.clone())
        };
        Ok(self
            .open_on(&known)
            .or_else(|| stays.map(|stood| stood.pc.clone()))
            .or_else(|| last(&known, |known| known.logged_in))
            .or_else(|| last(&known, |known| known.opened))
            .unwrap_or_else(|| self.home()))
    }

    fn can_log_in(&self, tab: &Tab, site: &Site) -> bool {
        (self.has_account)(&site.name, *tab != Tab::Main)
    }

    fn logged_in(&self, known: &BTreeMap<String, Known>, running: bool) -> Option<String> {
        known
            .iter()
            .filter(|(pc, known)| known.has_login() && !known.is_shut() && self.runs(pc) == running)
            .max_by_key(|(_, known)| known.logged_in)
            .map(|(pc, _)| pc.clone())
    }

    fn open_on(&self, known: &BTreeMap<String, Known>) -> Option<String> {
        known
            .iter()
            .filter(|(pc, known)| known.was_open() && !known.is_shut() && self.runs(pc))
            .max_by_key(|(_, known)| known.opened)
            .map(|(pc, _)| pc.clone())
    }

    /// How a call goes on that was asked for a login by `site` in the browser on `pc`: with the
    /// PC that has the site open, or the account the vault keeps, so the owner is not asked to
    /// log in to what they already are.
    pub(super) fn past_login(&self, tab: &Tab, site: &Site, pc: &str) -> Option<String> {
        let mut known = self.known_on(site).ok()?;
        known.remove(pc);
        let here = self.linked.hub.name_of(pc);
        let open = self
            .logged_in(&known, true)
            .map(|pc| (pc, "logged in to it"))
            .or_else(|| {
                known.retain(|_, known| known.opened.on_host.is_some());
                self.open_on(&known)
                    .map(|pc| (pc, "past that, as it last opened"))
            });
        let kept = self.can_log_in(tab, site);
        let with_account = format!(
            "The vault keeps an account for {}: log in on {here} with fill_login",
            site.name
        );
        match open {
            Some((other, how)) => {
                let other = self.linked.hub.name_of(&other);
                let else_here = if kept {
                    format!(" If it does not open there, come back with `pc`. {with_account}.")
                } else {
                    String::new()
                };
                Some(format!(
                    "{} asks for a login in the browser on {here}, but the browser on {other} is \
                     {how}. Open the address again without `pc` to use that one, unless the owner \
                     wants it on {here}.{else_here}",
                    site.host
                ))
            }
            None => kept.then(|| format!("{with_account}, rather than asking the owner to.")),
        }
    }

    fn known_on(&self, site: &Site) -> Result<BTreeMap<String, Known>, String> {
        let approved = self.linked.hub.approved();
        let mut known: BTreeMap<String, Known> = BTreeMap::new();
        for on in self.store.browsers_on(&site.name)? {
            let pc = on.pc.unwrap_or_else(|| self.linked.own.clone());
            if pc != self.linked.own && !approved.contains(&pc) {
                continue;
            }
            let known = known.entry(pc).or_default();
            let opened = Some(on.opened_ms).filter(|at| *at > 0);
            known.logged_in.on_site = known.logged_in.on_site.max(on.logged_in_ms);
            known.opened.on_site = known.opened.on_site.max(opened);
            if on.host == site.host {
                known.logged_in.on_host = on.logged_in_ms;
                known.opened.on_host = opened;
                known.shut = on.shut_ms;
            }
        }
        Ok(known)
    }
}

impl Site {
    fn of(address: &str) -> Option<Self> {
        Some(Self {
            name: site::site_of(address)?,
            host: site::host_of(address)?,
        })
    }

    /// The site a call with `input` opens first, unless it is on a PC itself.
    pub(super) fn opened_by(input: &str) -> Option<Self> {
        let wish = Wish::of(input);
        wish.site.filter(|_| !wish.on_a_pc)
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
                Some(Site {
                    name: String::from(ON_A_PC),
                    host: String::from(ON_A_PC),
                })
            } else {
                address.and_then(Site::of)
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
