use std::borrow::Cow;

use dotori_core::message::Attachment;
use dotori_core::message::Content;

use super::CLIPPED_AT;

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
        let size = missed.size.map(|size| size.to_string());
        let mut attributes = vec![("name", missed.name.as_str())];
        if let Some(size) = &size {
            attributes.push(("bytes", size));
        }
        attributes.push(("reason", &missed.reason));
        let mut tag = opening("file_not_received", &attributes);
        tag.insert(tag.len() - 1, '/');
        body.push('\n');
        body.push_str(&tag);
    }
    body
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
