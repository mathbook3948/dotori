//! Reads the bytes of a page as the text they stand for, in the encoding the page names.

use encoding_rs::EUC_KR;
use encoding_rs::Encoding;
use encoding_rs::GBK;
use encoding_rs::UTF_8;

const NAMED_WITHIN: usize = 4096;

/// The text of `body`, which came with the content type `kind`.
pub(crate) fn text(kind: &str, body: &[u8]) -> String {
    let named = header(kind).or_else(|| markup(kind).then(|| inside(body)).flatten());
    let encoding = match named {
        Some(named) if named.is_ascii_compatible() && std::str::from_utf8(body).is_ok() => UTF_8,
        Some(named) => named,
        None => UTF_8,
    };
    encoding.decode(body).0.into_owned()
}

fn markup(kind: &str) -> bool {
    kind.is_empty() || kind.contains("html") || kind.contains("xml")
}

fn header(kind: &str) -> Option<&'static Encoding> {
    kind.split(';')
        .skip(1)
        .filter_map(|part| part.split_once('='))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("charset"))
        .and_then(|(_, label)| encoding_called(label.trim().trim_matches(['"', '\''])))
}

fn inside(body: &[u8]) -> Option<&'static Encoding> {
    let head = String::from_utf8_lossy(&body[..body.len().min(NAMED_WITHIN)]).to_ascii_lowercase();
    let declared = head
        .trim_start()
        .strip_prefix("<?xml")
        .and_then(|rest| rest.split("?>").next())
        .and_then(|rest| labels(rest, "encoding").next());
    let found = declared.or_else(|| {
        head.split("<meta")
            .skip(1)
            .filter_map(|tag| tag.split('>').next())
            .find_map(|tag| labels(tag, "charset").next())
    })?;
    Some(found).filter(|found| found.is_ascii_compatible() || *found == encoding_rs::ISO_2022_JP)
}

fn labels<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = &'static Encoding> + 'a {
    text.split(name).skip(1).filter_map(|rest| {
        let rest = rest.trim_start().strip_prefix('=')?.trim_start();
        let rest = rest.trim_start_matches(['"', '\'']);
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || "-_:.".contains(c)))
            .unwrap_or(rest.len());
        encoding_called(&rest[..end])
    })
}

fn encoding_called(label: &str) -> Option<&'static Encoding> {
    Encoding::for_label(label.as_bytes()).or_else(|| match label.to_ascii_lowercase().as_str() {
        "ms949" | "cp949" | "x-windows-949" | "uhc" => Some(EUC_KR),
        "ms936" | "cp936" => Some(GBK),
        _ => None,
    })
}

#[cfg(test)]
#[path = "charset.test.rs"]
mod tests;
