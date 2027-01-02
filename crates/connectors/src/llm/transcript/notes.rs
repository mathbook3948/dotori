use std::time::SystemTime;

use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::message::Audience;
use dotori_core::message::OwnerSaid;
use dotori_core::message::Quote;
use dotori_core::message::Speaker;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::tool::Told;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::channel::DECISION;

use super::UNSENT;
use super::markup::body;
use super::markup::clip;
use super::markup::element;
use super::markup::result;
use super::markup::tagged;
use super::next_note;

const LED_TO_IT: &str = "owner_said";
const BEFORE_THAT: &str = "owner_said_before";

const AWAY: &str = "\
The PC that runs this job has been disconnected for several minutes. The job has not ended: it \
waits until that PC is back.";
const AWAY_NEXT: &str = "\
If the owner does not know yet, tell them in one or two short sentences that the job waits on \
that PC, and offer to stop it and hand it to another PC that can do it. Do neither before they \
answer. If they already know, call `end_turn` without a word.";

/// `pc` is what the owner calls this PC, while they have more than one.
pub(super) fn note(entry: &Entry, zone: &TimeZone, pc: Option<&str>) -> String {
    match entry {
        Entry::Heard { message, .. } if message.address.channel.as_str() == DECISION => {
            let tool = message.address.place.as_str();
            let (came, next) = Told::read(message.content.as_str()).into_parts();
            let decided = tagged("decided_call", &[("tool", tool)], &came);
            match next {
                Some(next) => format!("{decided}\n{}", next_note(tool, None, &next)),
                None => decided,
            }
        }
        Entry::Heard { thread, message } => {
            let role = message.sender.role.name();
            let thread = thread.get().to_string();
            let time = message.at.and_then(|at| local_time(at, zone));
            let mut attributes = vec![("thread", thread.as_str())];
            if let Some(time) = &time {
                attributes.push(("time", time));
            }
            attributes.extend([
                ("channel", message.address.channel.as_str()),
                ("place", message.address.place.as_str()),
            ]);
            if let Some(pc) = &message.pc {
                attributes.push(("pc", pc));
            }
            attributes.extend([("from", message.sender.name.as_str()), ("role", role)]);
            let readers = message.audience.as_ref().map(Audience::readers);
            if let Some(readers) = &readers {
                attributes.push(("readers", readers));
            }
            if let Some(host) = &message.host {
                attributes.push(("host", host));
            }
            let mut inner = body(&message.content);
            if let Some(quote) = message.content.quote() {
                inner = format!("{}\n{inner}", replying_to(quote, zone));
            }
            for (back, said) in message.content.owner_said().iter().rev().enumerate() {
                let tag = if back == 0 { LED_TO_IT } else { BEFORE_THAT };
                inner = format!("{}\n{inner}", owner_said(tag, said, zone));
            }
            element("message", &attributes, &inner)
        }
        Entry::SubSessionReturned {
            spec,
            outcome,
            session,
            files,
            ran: _,
        } => {
            let (status, text) = sub_session_result(outcome);
            let resets = resets(outcome, zone);
            let mut attributes = vec![("title", spec.title.as_str()), ("status", status)];
            if let Some(resets) = &resets {
                attributes.push(("resets", resets));
            }
            let job = spec.card_id();
            if session.is_some() && !job.is_empty() {
                attributes.push(("job", job));
            }
            element(
                "sub_session",
                &attributes,
                &result(text, &spec.id, files, pc),
            )
        }
        Entry::SubSessionAway { spec, pc } => {
            format!(
                "{}\n{}",
                away(spec, pc),
                next_note("sub_session_away", None, AWAY_NEXT)
            )
        }
        Entry::Refused(Action::Say {
            thread, content, ..
        }) => element(
            "not_sent",
            &[
                ("thread", &thread.get().to_string()),
                ("reason", "no such thread"),
            ],
            &body(content),
        ),
        Entry::Refused(Action::Delegate(spec)) => {
            tagged("not_started", &[("title", &spec.title)], &spec.brief)
        }
        Entry::Refused(Action::UseTool(call)) => {
            tagged("not_run", &[("tool", &call.name)], &call.input)
        }
        Entry::DeliveryFailed {
            thread,
            text,
            detail,
        } => tagged(
            "not_delivered",
            &[("thread", &thread.get().to_string()), ("reason", detail)],
            text,
        ),
        Entry::ModelFailed { detail, .. } => tagged("model_failed", &[], detail),
        Entry::ChannelEnded { channel, detail } => tagged(
            "channel_ended",
            &[("channel", channel.as_str())],
            detail.as_deref().unwrap_or("It stopped without an error."),
        ),
        Entry::Unsent { text } => format!("{UNSENT}\n{}", tagged("unsent", &[], &clip(text))),
        Entry::Acted { .. }
        | Entry::ToolReturned { .. }
        | Entry::Summarized { .. }
        | Entry::Card(_)
        | Entry::Recalled { .. } => String::new(),
    }
}

pub(super) fn away(spec: &SubSessionSpec, pc: &str) -> String {
    let mut attributes = vec![("title", spec.title.as_str()), ("pc", pc)];
    let job = spec.card_id();
    if !job.is_empty() {
        attributes.push(("job", job));
    }
    tagged("sub_session_away", &attributes, AWAY)
}

fn owner_said(tag: &str, said: &OwnerSaid, zone: &TimeZone) -> String {
    let time = said.at.and_then(|at| local_time(at, zone));
    let attributes: Vec<(&str, &str)> = time.iter().map(|time| ("time", time.as_str())).collect();
    tagged(tag, &attributes, &said.text)
}

fn replying_to(quote: &Quote, zone: &TimeZone) -> String {
    let from = match quote.by() {
        Speaker::Owner => "owner",
        Speaker::Assistant => "you",
    };
    let time = quote.at().and_then(|at| local_time(at, zone));
    let mut attributes = vec![("from", from)];
    if let Some(time) = &time {
        attributes.push(("time", time));
    }
    if let Some(address) = quote.address() {
        attributes.extend([
            ("channel", address.channel.as_str()),
            ("place", address.place.as_str()),
        ]);
    }
    tagged("replying_to", &attributes, quote.text())
}

pub(super) fn sub_session_result(outcome: &SubSessionOutcome) -> (&'static str, &str) {
    match outcome {
        SubSessionOutcome::Finished(text) => ("finished", text),
        SubSessionOutcome::Failed(text) => ("failed", text),
        SubSessionOutcome::Stopped(text) => ("stopped", text),
        SubSessionOutcome::NoModel(text) => ("no_model", text),
        SubSessionOutcome::Limited { why, .. } => ("usage_limit", why),
    }
}

pub(super) fn resets(outcome: &SubSessionOutcome, zone: &TimeZone) -> Option<String> {
    match outcome {
        SubSessionOutcome::Limited { resets, .. } => Timestamp::from_millisecond((*resets)?)
            .ok()
            .map(|at| local(at, zone)),
        _ => None,
    }
}

fn local_time(at: SystemTime, zone: &TimeZone) -> Option<String> {
    Some(local(Timestamp::try_from(at).ok()?, zone))
}

fn local(at: Timestamp, zone: &TimeZone) -> String {
    at.to_zoned_datetime(zone.clone())
        .strftime("%Y-%m-%d %a %H:%M %:z")
        .to_string()
}
