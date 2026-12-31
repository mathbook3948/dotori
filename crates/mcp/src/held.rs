//! What a routine's check holds from the vault for one run. The script never gets a secret's
//! value: it gets a placeholder text, such as `[secret:3f9a01c2:0]`, that it can put anywhere a
//! string goes. dotori puts the value back only in a request to one of the hosts the secret is
//! bound to. An answer from such a host that carries a value from the vault stops the run, so no
//! answer can tell the script whether a guess was right. A value taken from an answer is shown
//! as its placeholder in the answers of its host.

use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use dotori_core::lock::locked;
use dotori_secret::Secret;

const OPEN: &str = "[secret:";
const MASK: &str = "[secret]";
const SHORTEST_INSIDE: usize = 6;
pub(crate) const MAX_HOLDS: usize = 256;
pub(crate) const MAX_HOLD_BYTES: usize = 64 * 1024;
pub(crate) const MAX_TOTAL_HELD_BYTES: usize = 256 * 1024;
pub(crate) const MAX_BASE64_INPUT_BYTES: usize = 48 * 1024;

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

/// Where a held value came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// The vault, as the owner gave it.
    Vault,
    /// An answer, such as a token or a cookie a server sent.
    Answer,
}

struct Hold {
    name: String,
    value: String,
    hosts: Vec<String>,
    from: Source,
}

/// The values one run of a check holds, each behind its placeholder.
pub(crate) struct Held {
    nonce: String,
    holds: Mutex<Vec<Hold>>,
    tainted: Mutex<Option<String>>,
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
            tainted: Mutex::new(None),
        })
    }

    pub(crate) fn tainted(&self) -> Option<String> {
        locked(&self.tainted).clone()
    }

    fn taint(&self, reason: String) -> String {
        let mut slot = locked(&self.tainted);
        if slot.is_none() {
            *slot = Some(reason.clone());
        }
        slot.clone().unwrap_or(reason)
    }

    /// Holds `value`, sent only to `hosts`, and gives a placeholder of its own, so two holds of
    /// the same value never show the script that they are the same.
    pub(crate) fn hold(
        &self,
        name: &str,
        value: &str,
        hosts: &[String],
        from: Source,
    ) -> Result<String, String> {
        if value.len() > MAX_HOLD_BYTES {
            return Err(format!("held value is larger than {MAX_HOLD_BYTES} bytes"));
        }
        let mut holds = self.holds();
        if holds.len() >= MAX_HOLDS {
            return Err(format!("a run holds at most {MAX_HOLDS} secret values"));
        }
        let total: usize = holds.iter().map(|hold| hold.value.len()).sum();
        if total.saturating_add(value.len()) > MAX_TOTAL_HELD_BYTES {
            return Err(format!(
                "held secret values exceed {MAX_TOTAL_HELD_BYTES} bytes in one run"
            ));
        }
        holds.push(Hold {
            name: name.to_owned(),
            value: value.to_owned(),
            hosts: hosts.to_vec(),
            from,
        });
        Ok(self.placeholder(holds.len() - 1))
    }

    /// Whether the script opened something from the vault that is bound to `host`.
    pub(crate) fn opened_for(&self, host: &str) -> bool {
        self.holds().iter().any(|hold| {
            hold.from == Source::Vault
                && hold
                    .hosts
                    .iter()
                    .any(|bound| bound.eq_ignore_ascii_case(host))
        })
    }

    pub(crate) fn holds_placeholder_str(&self, text: &str) -> bool {
        self.next(text).is_some()
    }

    /// Whether a text anywhere in `value`, a key included, holds a placeholder of this run.
    pub(crate) fn holds_placeholder(&self, value: &serde_json::Value) -> bool {
        use serde_json::Value;
        match value {
            Value::String(text) => self.next(text).is_some(),
            Value::Array(items) => items.iter().any(|item| self.holds_placeholder(item)),
            Value::Object(fields) => fields
                .iter()
                .any(|(key, item)| self.next(key).is_some() || self.holds_placeholder(item)),
            _ => false,
        }
    }

    /// `text` with each placeholder replaced by its value, refused when a value may not go to
    /// `host` or when expansion would exceed `max_len` bytes.
    pub(crate) fn fill(&self, text: &str, host: &str, max_len: usize) -> Result<Filled, String> {
        let holds = self.holds();
        let mut filled = String::with_capacity(text.len().min(max_len));
        let push = |out: &mut String, piece: &str| -> Result<(), String> {
            if out.len().saturating_add(piece.len()) > max_len {
                return Err(format!("expanded text is larger than {max_len} bytes"));
            }
            out.push_str(piece);
            Ok(())
        };
        let mut secret = false;
        let mut rest = text;
        while let Some((before, n, after)) = self.next(rest) {
            push(&mut filled, before)?;
            let Some(hold) = holds.get(n) else {
                push(&mut filled, &rest[before.len()..rest.len() - after.len()])?;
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
            push(&mut filled, &hold.value)?;
            secret = true;
            rest = after;
        }
        push(&mut filled, rest)?;
        Ok(Filled {
            text: filled,
            secret,
        })
    }

    /// Rejects raw bytes from `host` if they carry any vault value bound to `host` (raw or
    /// encoded), latching `tainted` so JavaScript cannot catch and ignore the breach.
    pub(crate) fn screen_bytes(&self, bytes: &[u8], host: &str) -> Result<(), String> {
        let holds = self.holds();
        for hold in holds.iter() {
            if hold.from != Source::Vault
                || hold.value.is_empty()
                || !hold
                    .hosts
                    .iter()
                    .any(|bound| bound.eq_ignore_ascii_case(host))
            {
                continue;
            }
            if forms(&hold.value)
                .iter()
                .any(|form| contains_bytes(bytes, form.as_bytes()))
            {
                return Err(self.taint(format!(
                    "the answer from {host} carries `{}` from the vault, so the run stopped \
                     without reading it",
                    hold.name
                )));
            }
        }
        Ok(())
    }

    /// What the script may read of `text`, which came from `host`: refused when it carries a
    /// value from the vault bound to `host`, as it is or encoded, and with each value an answer
    /// from `host` gave shown as its placeholder. Values bound to other hosts are not looked for,
    /// so an answer from anywhere else tells nothing about them.
    pub(crate) fn screen(&self, text: &str, host: &str) -> Result<String, String> {
        let holds = self.holds();
        let mut order = Vec::new();
        for (n, hold) in holds.iter().enumerate() {
            if hold.value.is_empty()
                || !hold
                    .hosts
                    .iter()
                    .any(|bound| bound.eq_ignore_ascii_case(host))
            {
                continue;
            }
            match hold.from {
                Source::Vault if forms(&hold.value).iter().any(|form| text.contains(form)) => {
                    return Err(self.taint(format!(
                        "the answer from {host} carries `{}` from the vault, so the run stopped \
                         without reading it",
                        hold.name
                    )));
                }
                Source::Vault => {}
                Source::Answer => order.push(n),
            }
        }
        order.sort_by_key(|n| std::cmp::Reverse(holds[*n].value.len()));
        let mut shown = text.to_owned();
        for n in order {
            if shown.contains(&holds[n].value) {
                shown = shown.replace(&holds[n].value, &self.placeholder(n));
            }
        }
        Ok(shown)
    }

    pub(crate) fn max_vault_form_len(&self, host: &str) -> usize {
        self.holds()
            .iter()
            .filter(|hold| {
                hold.from == Source::Vault
                    && !hold.value.is_empty()
                    && hold
                        .hosts
                        .iter()
                        .any(|bound| bound.eq_ignore_ascii_case(host))
            })
            .flat_map(|hold| forms(&hold.value))
            .map(|form| form.len())
            .max()
            .unwrap_or(0)
    }

    pub(crate) fn contains_any_vault(&self, text: &str) -> Option<String> {
        let holds = self.holds();
        for hold in holds.iter() {
            if hold.from != Source::Vault || hold.value.is_empty() {
                continue;
            }
            if forms(&hold.value).iter().any(|form| text.contains(form)) {
                return Some(hold.name.clone());
            }
        }
        None
    }

    /// `text` with every held value taken out, for an error dotori itself wrote about a request
    /// that carried them.
    pub(crate) fn masked(&self, text: &str) -> String {
        let holds = self.holds();
        let mut masked = text.to_owned();
        for hold in holds.iter().filter(|hold| !hold.value.is_empty()) {
            for form in forms(&hold.value) {
                masked = masked.replace(&form, MASK);
            }
        }
        masked
    }

    /// `text` in base64. When it holds placeholders, the encoding is held too, sent only to the
    /// hosts every value in it may go to.
    pub(crate) fn base64(&self, text: &str) -> Result<String, String> {
        let mut names = Vec::new();
        let mut hosts: Option<Vec<String>> = None;
        let mut from = Source::Answer;
        {
            let holds = self.holds();
            let mut rest = text;
            while let Some((_, n, after)) = self.next(rest) {
                if let Some(hold) = holds.get(n) {
                    names.push(hold.name.clone());
                    if hold.from == Source::Vault {
                        from = Source::Vault;
                    }
                    hosts = Some(match hosts {
                        None => hold.hosts.clone(),
                        Some(hosts) => hosts
                            .into_iter()
                            .filter(|host| {
                                hold.hosts
                                    .iter()
                                    .any(|allowed| allowed.eq_ignore_ascii_case(host))
                            })
                            .collect(),
                    });
                }
                rest = after;
            }
        }
        let Some(hosts) = hosts else {
            if text.len() > MAX_BASE64_INPUT_BYTES {
                return Err(format!(
                    "base64 input is larger than {MAX_BASE64_INPUT_BYTES} bytes"
                ));
            }
            return Ok(STANDARD.encode(text));
        };
        if hosts.is_empty() {
            return Err(format!(
                "{} go to no host in common, so they cannot be encoded together",
                names.join(" and ")
            ));
        }
        let plain = self.fill(text, &hosts[0], MAX_BASE64_INPUT_BYTES)?;
        names.dedup();
        self.hold(&names.join("+"), &STANDARD.encode(plain.text), &hosts, from)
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
        locked(&self.holds)
    }
}

/// `text` with `value` taken out wherever it stands as it is, or as it reads in JSON, an address
/// or base64, also inside a longer text that was encoded, as a login header is.
pub fn without(text: &str, value: &str) -> String {
    let mut forms = forms(value);
    forms.extend(inside_base64(value));
    forms.sort_by_key(|form| std::cmp::Reverse(form.len()));
    let mut masked = text.to_owned();
    for form in forms.iter().filter(|form| !form.is_empty()) {
        if masked.contains(form.as_str()) {
            masked = masked.replace(form, MASK);
        }
    }
    masked
}

/// `text`, which starts somewhere in the middle of a longer one, without the end of `value` when
/// the cut fell inside it.
pub fn without_cut(text: &str, value: &str) -> String {
    let left = forms(value)
        .iter()
        .flat_map(|form| {
            form.char_indices()
                .skip(1)
                .find(|(at, _)| text.starts_with(&form[*at..]))
                .map(|(at, _)| form.len() - at)
        })
        .max();
    match left {
        Some(left) => format!("{MASK}{}", &text[left..]),
        None => text.to_owned(),
    }
}

fn inside_base64(value: &str) -> Vec<String> {
    (0..3_usize)
        .flat_map(|before| {
            let mut bytes = vec![0_u8; before];
            bytes.extend_from_slice(value.as_bytes());
            let whole = STANDARD.encode(&bytes);
            let start = (before * 8).div_ceil(6);
            let end = bytes.len() * 8 / 6;
            let plain = whole.get(start..end).unwrap_or_default().to_owned();
            let for_addresses = plain.replace('+', "-").replace('/', "_");
            [plain, for_addresses]
        })
        .filter(|form| form.len() >= SHORTEST_INSIDE)
        .collect()
}

fn forms(value: &str) -> Vec<String> {
    let json = serde_json::to_string(value).unwrap_or_default();
    let json = json
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or(value)
        .to_owned();
    let escaped: String = value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect();
    let lower = escaped.to_ascii_lowercase();
    let mut forms = vec![
        value.to_owned(),
        json,
        escaped,
        lower,
        STANDARD.encode(value),
    ];
    forms.sort();
    forms.dedup();
    forms
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

#[cfg(test)]
#[path = "held.test.rs"]
mod tests;
