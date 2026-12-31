use std::borrow::Cow;

use dotori_core::message::Attachment;
use dotori_core::message::Content;
use dotori_core::message::Missed;
use dotori_core::sub_session::ResultFile;
use dotori_core::sub_session::ResultFiles;

use super::CLIPPED_AT;
use crate::attachment::result_file;

const NOT_SHOWN: &str =
    "The owner has not seen these files. Send the ones the owner should get in the files of say.";

pub(super) fn clip(text: &str) -> Cow<'_, str> {
    clip_to(text, CLIPPED_AT)
}

pub(super) fn clip_to(text: &str, limit: usize) -> Cow<'_, str> {
    match text.char_indices().nth(limit) {
        Some((end, _)) => Cow::Owned(format!("{}…", &text[..end])),
        None => Cow::Borrowed(text),
    }
}

pub(super) fn tagged(tag: &str, attributes: &[(&str, &str)], body: &str) -> String {
    element(tag, attributes, &escape(body))
}

pub(super) fn element(tag: &str, attributes: &[(&str, &str)], inner: &str) -> String {
    format!("{}\n{inner}\n</{tag}>", opening(tag, attributes))
}

fn opening(tag: &str, attributes: &[(&str, &str)]) -> String {
    let mut text = format!("<{tag}");
    for (name, value) in attributes {
        text.push_str(&format!(" {name}=\"{}\"", escape(value)));
    }
    text.push('>');
    text
}

pub(super) fn body(content: &Content) -> String {
    let mut body = escape(content.as_str());
    for attachment in content.attachments() {
        body.push('\n');
        body.push_str(&file(attachment));
    }
    for missed in content.missed() {
        body.push('\n');
        body.push_str(&not_received(missed));
    }
    body
}

/// What a sub-session run answered, with the files it left as part of its result.
pub(super) fn result(text: &str, run: &str, files: &ResultFiles, pc: Option<&str>) -> String {
    let mut body = escape(text);
    let mut come = false;
    for kept in &files.kept {
        body.push('\n');
        match result_tag(run, kept, pc, None) {
            Some((_, tag)) => {
                come = true;
                body.push_str(&tag);
            }
            None => body.push_str(&not_received(&Missed {
                name: kept.name.clone(),
                size: Some(kept.size),
                reason: String::from("this PC keeps no folder for received files"),
            })),
        }
    }
    for missed in &files.missed {
        body.push('\n');
        body.push_str(&not_received(missed));
    }
    if come {
        body.push('\n');
        body.push_str(NOT_SHOWN);
    }
    body
}

/// Where the file `kept` that the run `run` left is on this PC, and the tag that names it, with
/// the `job` that made it when it stands apart from that job's result.
pub(super) fn result_tag(
    run: &str,
    kept: &ResultFile,
    pc: Option<&str>,
    job: Option<&str>,
) -> Option<(String, String)> {
    let path = result_file(run, &kept.name)?.to_string_lossy().into_owned();
    let size = kept.size.to_string();
    let mut attributes = vec![("path", path.as_str()), ("bytes", size.as_str())];
    attributes.extend(pc.map(|pc| ("pc", pc)));
    attributes.extend(job.map(|job| ("from_job", job)));
    let mut tag = opening("file", &attributes);
    tag.insert(tag.len() - 1, '/');
    Some((path, tag))
}

fn not_received(missed: &Missed) -> String {
    let size = missed.size.map(|size| size.to_string());
    let mut attributes = vec![("name", missed.name.as_str())];
    if let Some(size) = &size {
        attributes.push(("bytes", size));
    }
    attributes.push(("reason", &missed.reason));
    let mut tag = opening("file_not_received", &attributes);
    tag.insert(tag.len() - 1, '/');
    tag
}

pub(super) fn file(attachment: &Attachment) -> String {
    let size = attachment.size.to_string();
    let mut attributes = vec![("path", attachment.path.as_str()), ("bytes", size.as_str())];
    if let Some(format) = attachment.image {
        attributes.push(("type", format.media_type()));
    }
    if let Some(pc) = &attachment.pc {
        attributes.push(("pc", pc));
    }
    let mut text = opening("file", &attributes);
    text.insert(text.len() - 1, '/');
    text
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
