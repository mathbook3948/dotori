//! Answers programs that ask for a password on their own, such as ssh, git and sudo. They start the
//! program an environment variable names with their question as its one argument, and read the
//! answer from its output. A command that got one secret from the vault names dotori there.

use std::env;
use std::net::IpAddr;

/// The variable that names the variable whose value answers.
pub(crate) const ANSWERS: &str = "DOTORI_ASKPASS";
/// The variable that holds the id of the account the secret signs in to.
pub(crate) const ID: &str = "DOTORI_ASKPASS_ID";
/// The variable that holds the hosts the secret is for, split by commas. A question that names a
/// host is answered only for one of these, and one that names none only for a secret without hosts.
pub(crate) const HOSTS: &str = "DOTORI_ASKPASS_HOSTS";

/// What to print for the question this process was started with, or `None` when it was started for
/// something else. A question the secret does not answer, as whether to trust a new server or for
/// the password of a host it is not for, gets an error, so the program that asks stops.
pub fn answer() -> Option<Result<String, String>> {
    let variable = env::var(ANSWERS).ok()?;
    let mut asked = env::args().skip(1);
    let question = asked.next()?;
    if asked.next().is_some() || !(question.contains(' ') || question.trim_end().ends_with(':')) {
        return None;
    }
    let confirms = env::var_os("SSH_ASKPASS_PROMPT").is_some() || question.contains("(yes/no");
    let hosts = env::var(HOSTS).unwrap_or_default();
    Some(if confirms {
        Err(format!("nobody is here to answer: {question}"))
    } else {
        fits(&question, &hosts)
            .and_then(|()| answered(&question, env::var(variable).ok(), env::var(ID).ok()))
    })
}

fn answered(question: &str, value: Option<String>, id: Option<String>) -> Result<String, String> {
    if question.trim_start().starts_with("Username") {
        return id.ok_or_else(|| String::from("the secret has no id for the user name"));
    }
    value.ok_or_else(|| String::from("the secret is not set"))
}

fn fits(question: &str, hosts: &str) -> Result<(), String> {
    let hosts: Vec<&str> = hosts.split(',').filter(|host| !host.is_empty()).collect();
    match (host_of(question), hosts.as_slice()) {
        (None, []) => Ok(()),
        (Some(asks), hosts) if hosts.iter().any(|host| same_host(host, &asks)) => Ok(()),
        (Some(asks), []) => Err(format!("the secret is for no host, and {asks} asks for it")),
        (Some(asks), hosts) => Err(format!(
            "the secret is for {}, and {asks} asks for it",
            hosts.join(", ")
        )),
        (None, hosts) => Err(format!(
            "the secret is for {}, and the question names no host: {question}",
            hosts.join(", ")
        )),
    }
}

fn host_of(question: &str) -> Option<String> {
    let question = question.trim();
    let after_user = |text: &str| text.rsplit_once('@').map(|(_, host)| host.to_owned());
    if let Some(from) = question.strip_prefix('(') {
        return after_user(from.split_once(')')?.0);
    }
    if let Some(from) = question.strip_suffix("'s password:") {
        return after_user(from);
    }
    let address = question.split_once("://")?.1;
    let place = address.split(['/', '\'']).next()?;
    let place = place.rsplit_once('@').map_or(place, |(_, place)| place);
    let host = match place.strip_prefix('[') {
        Some(inner) => inner.split_once(']')?.0,
        None => place.split(':').next()?,
    };
    Some(host.to_owned())
}

fn same_host(one: &str, other: &str) -> bool {
    match (one.parse::<IpAddr>(), other.parse::<IpAddr>()) {
        (Ok(one), Ok(other)) => one == other,
        _ => one.eq_ignore_ascii_case(other.trim_end_matches('.')),
    }
}

#[cfg(test)]
#[path = "askpass.test.rs"]
mod tests;
