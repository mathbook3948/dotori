//! What a routine's check holds from the vault for one run. The script never gets a secret's
//! value: it gets a placeholder text, such as `[secret:3f9a01c2:0]`, that it can put anywhere a
//! string goes. dotori puts the value back only in a request to one of the hosts the secret is
//! bound to, and takes any held value out of what comes back before the script reads it.

use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use dotori_secret::Secret;

const OPEN: &str = "[secret:";
const SHORTEST_HIDDEN: usize = 4;

/// What the vault gives a check for a name: the account's id when it is a login, the value, and
/// the hosts the value may be sent to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub id: Option<String>,
    pub value: Secret<String>,
    pub hosts: Vec<String>,
}

/// Where a check opens `vault(name)`. `id` picks one of several logins kept under the name.
pub trait Secrets: Send + Sync {
    fn open(&self, name: &str, id: Option<&str>) -> Result<Opened, String>;
}

/// A check that may open nothing from the vault.
#[derive(Debug)]
pub struct NoSecrets;

impl Secrets for NoSecrets {
    fn open(&self, name: &str, _id: Option<&str>) -> Result<Opened, String> {
        Err(format!(
            "this check may not open `{name}` from the vault; list it in the routine's `secrets`"
        ))
    }
}

struct Hold {
    name: String,
    value: String,
    hosts: Vec<String>,
}

/// The values one run of a check holds, each behind its placeholder.
pub(crate) struct Held {
    nonce: String,
    holds: Mutex<Vec<Hold>>,
}

/// A text with the held values put back for one host, and whether it held any.
pub(crate) struct Filled {
    pub(crate) text: String,
    pub(crate) secret: bool,
}

impl Held {
    pub(crate) fn new() -> Result<Self, String> {
        let mut nonce = [0_u8; 4];
        getrandom::fill(&mut nonce).map_err(|error| format!("no random source: {error}"))?;
        Ok(Self {
            nonce: nonce.iter().map(|byte| format!("{byte:02x}")).collect(),
            holds: Mutex::new(Vec::new()),
        })
    }

    /// Holds `value`, sent only to `hosts`, and gives its placeholder. The same value held again
    /// keeps its first placeholder.
    pub(crate) fn hold(&self, name: &str, value: &str, hosts: &[String]) -> String {
        let mut holds = self.holds();
        let n = match holds.iter().position(|hold| hold.value == value) {
            Some(n) => n,
            None => {
                holds.push(Hold {
                    name: name.to_owned(),
                    value: value.to_owned(),
                    hosts: hosts.to_vec(),
                });
                holds.len() - 1
            }
        };
        self.placeholder(n)
    }

    /// `text` with each placeholder replaced by its value, refused when a value may not go to
    /// `host`.
    pub(crate) fn fill(&self, text: &str, host: &str) -> Result<Filled, String> {
        let holds = self.holds();
        let mut filled = String::with_capacity(text.len());
        let mut secret = false;
        let mut rest = text;
        while let Some((before, n, after)) = self.next(rest) {
            filled.push_str(before);
            let Some(hold) = holds.get(n) else {
                filled.push_str(&rest[before.len()..rest.len() - after.len()]);
                rest = after;
                continue;
            };
            if !hold
                .hosts
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(host))
            {
                return Err(format!(
                    "`{}` goes only to {}, not to {host}",
                    hold.name,
                    hold.hosts.join(", ")
                ));
            }
            filled.push_str(&hold.value);
            secret = true;
            rest = after;
        }
        filled.push_str(rest);
        Ok(Filled {
            text: filled,
            secret,
        })
    }

    /// `text` with every held value replaced by its placeholder, so what a server sends back
    /// never shows the script a value dotori holds.
    pub(crate) fn hide(&self, text: &str) -> String {
        let holds = self.holds();
        let mut order: Vec<usize> = (0..holds.len())
            .filter(|n| holds[*n].value.len() >= SHORTEST_HIDDEN)
            .collect();
        order.sort_by_key(|n| std::cmp::Reverse(holds[*n].value.len()));
        let mut hidden = text.to_owned();
        for n in order {
            if hidden.contains(&holds[n].value) {
                hidden = hidden.replace(&holds[n].value, &self.placeholder(n));
            }
        }
        hidden
    }

    /// `text` in base64. When it holds placeholders, the encoding is held too, sent only to the
    /// hosts every value in it may go to.
    pub(crate) fn base64(&self, text: &str) -> Result<String, String> {
        let mut names = Vec::new();
        let mut hosts: Option<Vec<String>> = None;
        {
            let holds = self.holds();
            let mut rest = text;
            while let Some((_, n, after)) = self.next(rest) {
                if let Some(hold) = holds.get(n) {
                    names.push(hold.name.clone());
                    hosts = Some(match hosts {
                        None => hold.hosts.clone(),
                        Some(hosts) => hosts
                            .into_iter()
                            .filter(|host| hold.hosts.contains(host))
                            .collect(),
                    });
                }
                rest = after;
            }
        }
        let Some(hosts) = hosts else {
            return Ok(STANDARD.encode(text));
        };
        if hosts.is_empty() {
            return Err(format!(
                "{} go to no host in common, so they cannot be encoded together",
                names.join(" and ")
            ));
        }
        let plain = self.fill(text, &hosts[0])?;
        names.dedup();
        Ok(self.hold(&names.join("+"), &STANDARD.encode(plain.text), &hosts))
    }

    fn placeholder(&self, n: usize) -> String {
        format!("{OPEN}{}:{n}]", self.nonce)
    }

    fn next<'t>(&self, text: &'t str) -> Option<(&'t str, usize, &'t str)> {
        let head = format!("{OPEN}{}:", self.nonce);
        let mut from = 0;
        loop {
            let at = from + text[from..].find(&head)?;
            let digits_at = at + head.len();
            let digits = text[digits_at..]
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
            let end = digits_at + digits;
            if digits > 0 && text[end..].starts_with(']') {
                let n = text[digits_at..end].parse().ok()?;
                return Some((&text[..at], n, &text[end + 1..]));
            }
            from = digits_at;
        }
    }

    fn holds(&self) -> std::sync::MutexGuard<'_, Vec<Hold>> {
        self.holds
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
#[path = "held.test.rs"]
mod tests;
