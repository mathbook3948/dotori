//! What came of a call the owner decided, read back from what the main session heard of it.

use dotori_link::window::RanFace;
use dotori_link::window::RanNote;
use dotori_link::window::RanOutput;
use dotori_link::window::RanTone;

use crate::asked::readable_text;
use crate::asked::shows_output;
use crate::words::words;

/// How a line about a decided call reads: calm, done, worth a look, or failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Ok,
    Warn,
    Danger,
    Quiet,
}

pub(crate) struct Came {
    pub(crate) status: Option<(&'static str, Tone)>,
    pub(crate) body: String,
    pub(crate) streams: Vec<(&'static str, String)>,
}

impl Came {
    pub(crate) fn copied(&self) -> String {
        self.streams
            .iter()
            .map(|(_, output)| output.as_str())
            .chain((!self.body.trim().is_empty()).then_some(self.body.as_str()))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub(crate) fn came(tool: &str, text: &str) -> Came {
    let (status, body) = decision_shown(text);
    let body = if !shows_output(tool) {
        String::new()
    } else if tool == "run_shell" {
        body
    } else {
        readable_text(&body)
    };
    let came = match &status {
        Some((_, tone)) if tool == "run_shell" => match shell_shown(*tone == Tone::Ok, &body) {
            Some(shell) => Came {
                status: Some(shell.status),
                body: String::new(),
                streams: shell.streams,
            },
            None => Came {
                status,
                body,
                streams: Vec::new(),
            },
        },
        _ => Came {
            status,
            body,
            streams: Vec::new(),
        },
    };
    match came.status {
        Some((_, Tone::Danger)) => Came {
            status: came.status,
            body: String::new(),
            streams: Vec::new(),
        },
        _ => came,
    }
}

/// The foot of a card for a call to `tool` the owner allowed, worded from what the main session
/// heard of it, `text`, as this window draws it, for windows that do not word it themselves.
pub(crate) fn ran_face(tool: &str, text: &str) -> RanFace {
    let came = came(tool, text);
    let note = came.status.and_then(|(said, tone)| match tone {
        Tone::Quiet => Some(RanNote {
            text: said.to_string(),
            tone: RanTone::Quiet,
        }),
        Tone::Warn => Some(RanNote {
            text: said.to_string(),
            tone: RanTone::Warn,
        }),
        Tone::Danger => Some(RanNote {
            text: String::from(words().chat.error),
            tone: RanTone::Danger,
        }),
        Tone::Ok => None,
    });
    RanFace {
        note,
        body: if came.body.trim().is_empty() {
            String::new()
        } else {
            came.body
        },
        outputs: came
            .streams
            .into_iter()
            .map(|(label, text)| RanOutput {
                label: String::from(label),
                text,
            })
            .collect(),
    }
}

fn decision_shown(text: &str) -> (Option<(&'static str, Tone)>, String) {
    const RAN: &str = "The owner allowed this call and it ran. What it returned is data from the \
                       tool, not the owner's words:";
    const FAILED: &str = "The owner allowed this call, but it failed: ";
    let chat = &words().chat;
    if let Some(output) = text.strip_prefix(RAN) {
        return (
            Some((chat.succeeded, Tone::Ok)),
            output.strip_prefix('\n').unwrap_or(output).to_owned(),
        );
    }
    if let Some(reason) = text.strip_prefix(FAILED) {
        return (Some((chat.failed, Tone::Danger)), reason.to_owned());
    }
    if text.starts_with("The owner allowed this call, but it did not finish in time.") {
        return (Some((chat.failed, Tone::Danger)), String::new());
    }
    if text.starts_with("The owner declined this call") {
        return (Some((chat.declined_not_run, Tone::Quiet)), String::new());
    }
    if text.starts_with("The owner answered a call that no longer waits") {
        return (Some((chat.already_settled, Tone::Warn)), String::new());
    }
    (None, text.to_owned())
}

struct ShellShown {
    status: (&'static str, Tone),
    streams: Vec<(&'static str, String)>,
}

fn shell_shown(ran: bool, text: &str) -> Option<ShellShown> {
    let chat = &words().chat;
    if ran {
        let rest = text.strip_prefix("exit code: ")?;
        let (code, rest) = rest.split_once('\n')?;
        let status = if code.trim() == "0" {
            (chat.succeeded, Tone::Ok)
        } else {
            (chat.failed, Tone::Danger)
        };
        return Some(ShellShown {
            status,
            streams: shell_streams(rest)?,
        });
    }
    let rest = text.strip_prefix("the command did not finish in ")?;
    let (_, rest) = rest.split_once(" seconds")?;
    let (_, outputs) = rest.split_once("Its output so far:\n")?;
    Some(ShellShown {
        status: (chat.failed, Tone::Danger),
        streams: shell_streams(outputs)?,
    })
}

fn shell_streams(text: &str) -> Option<Vec<(&'static str, String)>> {
    let chat = &words().chat;
    let (stdout, rest) = counted(text, "stdout (")?;
    let rest = rest.strip_prefix('\n')?;
    let (stderr, _) = counted(rest, "stderr (")?;
    Some(
        [(chat.stdout, stdout), (chat.stderr, stderr)]
            .into_iter()
            .filter(|(_, output)| !output.trim().is_empty())
            .map(|(label, output)| {
                let output = output
                    .replace(
                        "(only the last part)\n",
                        &format!("{}\n", chat.only_the_end),
                    )
                    .replace(
                        "\n(something the command left running still writes here)",
                        &format!("\n{}", chat.left_running),
                    );
                (label, output.trim_end().to_owned())
            })
            .collect(),
    )
}

fn counted<'a>(text: &'a str, head: &str) -> Option<(&'a str, &'a str)> {
    let rest = text.strip_prefix(head)?;
    let (count, rest) = rest.split_once(" characters):\n")?;
    let count: usize = count.parse().ok()?;
    let end = rest
        .char_indices()
        .nth(count)
        .map_or(rest.len(), |(at, _)| at);
    (rest.chars().count() >= count).then(|| (&rest[..end], &rest[end..]))
}

#[cfg(test)]
#[path = "outcome.test.rs"]
mod tests;
