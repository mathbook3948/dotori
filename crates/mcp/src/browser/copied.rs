//! Clears the logins an older dotori copied here from another PC's browser. Each PC's browser has
//! had its own logins since, and a copy goes stale and can end the login it was made from.
//!
//! That dotori listed in the profile, in `dotori-bound`, the sites whose logins the browser holds
//! bound to this PC's hardware. Those were made here, so they stay.

use std::path::Path;

use serde_json::Value;
use serde_json::json;

use crate::cdp::Cdp;

const BOUND: &str = "dotori-bound";
const LEFT_BEHIND: [&str; 2] = [BOUND, "dotori-stayed"];

/// Whether the logins in this PC's browser are a copy from another PC, and that they no longer
/// are.
pub trait Copied: Send + Sync + std::fmt::Debug {
    fn are_copies(&self) -> bool;

    fn cleared(&self) -> Result<(), String>;
}

/// Clears the cookies of the browser on `profile` when `copied` says they are another PC's, before
/// any page opens.
pub(super) async fn clear(cdp: &Cdp, copied: &dyn Copied, profile: &Path) -> Result<(), String> {
    if copied.are_copies() {
        clear_all_but(cdp, &bound_in(profile)).await?;
        copied.cleared()?;
    }
    for name in LEFT_BEHIND {
        let _ = std::fs::remove_file(profile.join(name));
    }
    Ok(())
}

async fn clear_all_but(cdp: &Cdp, bound: &[String]) -> Result<(), String> {
    if bound.is_empty() {
        return cdp
            .send("Storage.clearCookies", json!({}), None)
            .await
            .map(drop);
    }
    let held = cdp.send("Storage.getCookies", json!({}), None).await?;
    let gone = held
        .get("cookies")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|cookie| !bound.iter().any(|site| under(cookie, site)))
        .map(expired);
    for cookie in gone {
        if let Err(error) = cdp
            .send("Storage.setCookies", json!({ "cookies": [cookie] }), None)
            .await
        {
            eprintln!("dotori: a cookie copied from another PC stays: {error}");
        }
    }
    Ok(())
}

fn bound_in(profile: &Path) -> Vec<String> {
    std::fs::read_to_string(profile.join(BOUND))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(site, _)| site.to_owned())
        .collect()
}

fn under(cookie: &Value, site: &str) -> bool {
    let domain = cookie
        .get("domain")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim_start_matches('.');
    domain
        .strip_suffix(site)
        .is_some_and(|under| under.is_empty() || under.ends_with('.'))
}

fn expired(cookie: &Value) -> Value {
    const NAMED_BY: [&str; 8] = [
        "name",
        "domain",
        "path",
        "secure",
        "httpOnly",
        "sameSite",
        "sourceScheme",
        "partitionKey",
    ];
    let mut expired = json!({ "value": "", "expires": 1 });
    for key in NAMED_BY {
        if let Some(value) = cookie.get(key) {
            expired[key] = value.clone();
        }
    }
    expired
}
