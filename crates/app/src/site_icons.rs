//! Each linked site's or connector's own icon, read from the site itself, or from where a
//! connector said its icon is, and kept small in the cache, so the windows show a thing the way
//! the owner knows it. No icon service in between learns which sites are linked: dotori asks only
//! the site itself.
//!
//! An icon is kept as a PNG named for the site's host, or for the address a connector named. A
//! source that gave no icon leaves an empty file, so it is asked again only after a week.

use std::future::Future;
use std::io::Cursor;
use std::path::Path;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;
use std::time::SystemTime;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dotori_mcp::fetch::Got;
use dotori_mcp::fetch::PublicGet;
use image::DynamicImage;
use image::ImageFormat;
use image::ImageReader;
use image::Limits;
use image::RgbaImage;
use image::imageops::FilterType;
use tokio::task::JoinSet;
use tokio::task::LocalSet;
use tokio::time;

/// The side of a kept icon, in pixels.
pub(crate) const SIDE: u32 = 64;
const ICON_FORMATS: [ImageFormat; 6] = [
    ImageFormat::Png,
    ImageFormat::Ico,
    ImageFormat::Jpeg,
    ImageFormat::Gif,
    ImageFormat::WebP,
    ImageFormat::Bmp,
];
const ASK_AGAIN: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const TIMEOUT: Duration = Duration::from_secs(10);
const SITE_LONGEST: Duration = Duration::from_secs(20);
const PAGE_LONGEST: usize = 512 * 1024;
const ICON_LONGEST: usize = 256 * 1024;
const SIDE_LONGEST: u32 = 1024;
const LINKS_TRIED: usize = 3;

/// Reads one file from the web. The windows read through [`PublicGet`], tests through a stand-in.
pub(crate) trait Read {
    fn read(&self, url: &str, longest: usize) -> impl Future<Output = Result<Got, String>>;
}

impl Read for PublicGet {
    fn read(&self, url: &str, longest: usize) -> impl Future<Output = Result<Got, String>> {
        self.get(url, longest)
    }
}

/// Where an icon comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Source {
    /// The site at an origin such as `https://example.com`, asked for the icons it names.
    Site(String),
    /// A picture at an `https` address or inline as `data:image`, such as the icon an MCP
    /// server named.
    Picture(String),
}

/// The icon kept for `source`, when it gave one.
pub(crate) fn shown(folder: &Path, source: &Source) -> Option<PathBuf> {
    let path = path(folder, source)?;
    let kept = std::fs::metadata(&path).ok()?;
    (kept.is_file() && kept.len() > 0).then_some(path)
}

/// What is kept for a source before it is asked again: its icon, word that it gave none, or
/// nothing yet, so a look still has to ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kept {
    Icon(PathBuf),
    Nothing,
    Due,
}

/// What is kept for `source` now, without asking anything.
pub(crate) fn kept(folder: &Path, source: &Source) -> Kept {
    if let Some(icon) = shown(folder, source) {
        Kept::Icon(icon)
    } else if is_due(folder, source, SystemTime::now()) {
        Kept::Due
    } else {
        Kept::Nothing
    }
}

/// Reads the icon of each of `sources` that has none kept yet, or gave none over a week ago,
/// all at once and each for at most `SITE_LONGEST`, and keeps what it finds. Says whether any
/// icon was newly kept. Blocks while it reads.
///
/// An icon `sources` name counts as used now. One that no source has named for `ASK_AGAIN`
/// goes, so a server that names a new address each time leaves no lasting trail, and a list
/// that is briefly empty loses nothing.
pub(crate) fn refresh(folder: &Path, sources: &[Source]) -> bool {
    let now = SystemTime::now();
    forget_unused(folder, sources, now);
    let due: Vec<&Source> = sources
        .iter()
        .filter(|source| is_due(folder, source, now))
        .collect();
    if due.is_empty() {
        return false;
    }
    let Ok(reader) = PublicGet::new(TIMEOUT) else {
        return false;
    };
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return false;
    };
    let reader = Rc::new(reader);
    let found = LocalSet::new().block_on(&runtime, async move {
        let mut asking = JoinSet::new();
        for source in due {
            let (reader, source) = (Rc::clone(&reader), source.clone());
            asking.spawn_local(async move {
                let png = time::timeout(SITE_LONGEST, fetched(&*reader, &source))
                    .await
                    .ok()
                    .flatten();
                (source, png)
            });
        }
        asking.join_all().await
    });
    let mut changed = false;
    for (source, png) in found {
        let Some(path) = path(folder, &source) else {
            continue;
        };
        changed |= png.is_some();
        let _ = keep(folder, &path, png.as_deref().unwrap_or_default());
    }
    changed
}

fn forget_unused(folder: &Path, sources: &[Source], now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let named: Vec<PathBuf> = sources
        .iter()
        .filter_map(|source| path(folder, source))
        .collect();
    for entry in entries.flatten() {
        let Ok(kept) = entry.metadata() else {
            continue;
        };
        if !kept.is_file() {
            continue;
        }
        let file = entry.path();
        if named.contains(&file) {
            if kept.len() > 0
                && let Ok(opened) = std::fs::File::options().write(true).open(&file)
            {
                let _ = opened.set_modified(now);
            }
            continue;
        }
        let unused = kept.modified().is_ok_and(|modified| {
            now.duration_since(modified)
                .is_ok_and(|age| age >= ASK_AGAIN)
        });
        if unused {
            let _ = std::fs::remove_file(file);
        }
    }
}

fn is_due(folder: &Path, source: &Source, now: SystemTime) -> bool {
    let Some(path) = path(folder, source) else {
        return false;
    };
    match std::fs::metadata(&path) {
        Err(_) => true,
        Ok(kept) if kept.len() > 0 => false,
        Ok(kept) => kept.modified().map_or(true, |modified| {
            now.duration_since(modified)
                .is_ok_and(|age| age >= ASK_AGAIN)
        }),
    }
}

/// The file `source`'s icon is kept in.
pub(crate) fn path(folder: &Path, source: &Source) -> Option<PathBuf> {
    let origin = match source {
        Source::Site(origin) => origin,
        Source::Picture(address) => {
            let named = address
                .bytes()
                .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
                    (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
                });
            return Some(folder.join(format!("picture-{named:016x}.png")));
        }
    };
    let (_, host) = origin.split_once("://")?;
    let host = host.trim_end_matches('/');
    if host.is_empty() || host.contains(['/', '?', '#', '@']) {
        return None;
    }
    let name: String = host
        .chars()
        .map(|letter| match letter {
            'a'..='z' | '0'..='9' | '.' | '-' => letter,
            'A'..='Z' => letter.to_ascii_lowercase(),
            _ => '_',
        })
        .collect();
    (!name.starts_with('.')).then(|| folder.join(format!("{name}.png")))
}

fn keep(folder: &Path, path: &Path, png: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let mut draft = path.as_os_str().to_owned();
    draft.push(".new");
    let fail = |error: std::io::Error| format!("{}: {error}", path.display());
    std::fs::write(&draft, png).map_err(fail)?;
    std::fs::rename(&draft, path).map_err(fail)
}

async fn fetched(reader: &impl Read, source: &Source) -> Option<Vec<u8>> {
    match source {
        Source::Site(origin) => find(reader, origin).await,
        Source::Picture(address) => picture(reader, address).await,
    }
}

/// The picture at `address`, an `https` address or an inline `data:image`, as a PNG `SIDE`
/// pixels a side with its shape kept.
pub(crate) async fn picture(reader: &impl Read, address: &str) -> Option<Vec<u8>> {
    let icon = match address.strip_prefix("data:") {
        Some(data) if data.starts_with("image/") => inline(data)?,
        Some(_) => return None,
        None if address.starts_with("https://") => {
            reader.read(address, ICON_LONGEST).await.ok()?.body
        }
        None => return None,
    };
    shrink(&icon)
}

/// The icon of the site at `origin`, as a PNG `SIDE` pixels a side with its shape kept. It asks
/// the site's home page, after any redirect, for the icons it names, scalable ones and then the
/// largest first, and then `/favicon.ico`. It never asks the domain above the site: without the
/// list of public suffixes, that could be `co.uk` or `github.io`.
pub(crate) async fn find(reader: &impl Read, origin: &str) -> Option<Vec<u8>> {
    let origin = origin.trim_end_matches('/');
    if let Ok(page) = reader.read(&format!("{origin}/"), PAGE_LONGEST).await
        && page.kind.contains("html")
    {
        for link in links(&page.url, &String::from_utf8_lossy(&page.body))
            .into_iter()
            .take(LINKS_TRIED)
        {
            let icon = match link.strip_prefix("data:") {
                Some(data) => inline(data),
                None => reader
                    .read(&link, ICON_LONGEST)
                    .await
                    .ok()
                    .map(|got| got.body),
            };
            if let Some(png) = icon.as_deref().and_then(shrink) {
                return Some(png);
            }
        }
    }
    let icon = reader
        .read(&format!("{origin}/favicon.ico"), ICON_LONGEST)
        .await
        .ok()?;
    shrink(&icon.body)
}

fn links(page: &str, html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut found: Vec<(u32, String)> = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find("<link") {
        let start = from + at + "<link".len();
        let end = lower[start..]
            .find('>')
            .map_or(lower.len(), |end| start + end);
        let attributes = attributes(&html[start..end]);
        from = end;
        let value = |name: &str| {
            attributes
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        let rel = value("rel").unwrap_or_default().to_ascii_lowercase();
        let rels: Vec<&str> = rel.split_ascii_whitespace().collect();
        if !rels
            .iter()
            .any(|rel| *rel == "icon" || *rel == "apple-touch-icon")
        {
            continue;
        }
        let Some(href) = value("href").map(str::trim).filter(|href| !href.is_empty()) else {
            continue;
        };
        let scalable = value("type").is_some_and(|kind| kind.contains("svg"))
            || href.to_ascii_lowercase().ends_with(".svg")
            || value("sizes").is_some_and(|sizes| sizes.eq_ignore_ascii_case("any"));
        let side = if scalable {
            u32::MAX
        } else if rels.contains(&"apple-touch-icon") && value("sizes").is_none() {
            180
        } else {
            value("sizes")
                .unwrap_or_default()
                .split_ascii_whitespace()
                .filter_map(|size| size.to_ascii_lowercase().split_once('x')?.0.parse().ok())
                .max()
                .unwrap_or(16)
        };
        if let Some(address) = absolute(page, &unescape(href)) {
            found.push((side, address));
        }
    }
    found.sort_by_key(|(side, _)| std::cmp::Reverse(*side));
    found.into_iter().map(|(_, address)| address).collect()
}

fn attributes(tag: &str) -> Vec<(String, String)> {
    let mut attributes = Vec::new();
    let mut rest = tag.trim_start_matches('/');
    loop {
        rest = rest.trim_start_matches(|letter: char| letter.is_whitespace() || letter == '/');
        let name_end = rest
            .find(|letter: char| letter.is_whitespace() || letter == '=' || letter == '/')
            .unwrap_or(rest.len());
        if name_end == 0 {
            return attributes;
        }
        let name = rest[..name_end].to_ascii_lowercase();
        rest = rest[name_end..].trim_start();
        let Some(after) = rest.strip_prefix('=') else {
            attributes.push((name, String::new()));
            continue;
        };
        rest = after.trim_start();
        let value;
        if let Some(quote) = rest
            .chars()
            .next()
            .filter(|letter| *letter == '"' || *letter == '\'')
        {
            let inner = &rest[1..];
            let close = inner.find(quote).unwrap_or(inner.len());
            value = &inner[..close];
            rest = inner.get(close + 1..).unwrap_or_default();
        } else {
            let close = rest.find(char::is_whitespace).unwrap_or(rest.len());
            value = &rest[..close];
            rest = &rest[close..];
        }
        attributes.push((name, value.to_owned()));
    }
}

fn unescape(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&#38;", "&")
        .replace("&quot;", "\"")
        .replace("&#x2F;", "/")
        .replace("&#47;", "/")
}

fn absolute(page: &str, href: &str) -> Option<String> {
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("data:") {
        return Some(href.to_owned());
    }
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(href.to_owned());
    }
    let (scheme, rest) = page.split_once("://")?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    if let Some(remote) = href.strip_prefix("//") {
        return Some(format!("{scheme}://{remote}"));
    }
    if lower
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .contains(':')
    {
        return None;
    }
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let origin = format!("{scheme}://{}", &rest[..host_end]);
    if href.starts_with('/') {
        return Some(format!("{origin}{href}"));
    }
    let path = rest[host_end..]
        .split(['?', '#'])
        .next()
        .unwrap_or_default();
    let folder = path.rfind('/').map_or("/", |end| &path[..=end]);
    Some(format!("{origin}{folder}{href}"))
}

fn inline(data: &str) -> Option<Vec<u8>> {
    let (head, body) = data.split_once(',')?;
    if head.ends_with(";base64") {
        STANDARD.decode(body.trim()).ok()
    } else {
        Some(percent_decoded(body))
    }
}

fn percent_decoded(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%'
            && let Some(byte) = text
                .get(at + 1..at + 3)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    out
}

fn shrink(icon: &[u8]) -> Option<Vec<u8>> {
    let image = if looks_like_svg(icon) {
        drawn(icon)?
    } else {
        decoded(icon)?
    };
    if image.width() == 0 || image.height() == 0 {
        return None;
    }
    let small = image.resize(SIDE, SIDE, FilterType::Lanczos3).to_rgba8();
    let mut square = RgbaImage::new(SIDE, SIDE);
    image::imageops::overlay(
        &mut square,
        &small,
        i64::from((SIDE - small.width()) / 2),
        i64::from((SIDE - small.height()) / 2),
    );
    if square.pixels().all(|pixel| pixel.0[3] == 0) {
        return None;
    }
    let mut png = Vec::new();
    DynamicImage::ImageRgba8(square)
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .ok()?;
    Some(png)
}

fn decoded(icon: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(icon))
        .with_guessed_format()
        .ok()?;
    if !reader
        .format()
        .is_some_and(|format| ICON_FORMATS.contains(&format))
    {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(SIDE_LONGEST);
    limits.max_image_height = Some(SIDE_LONGEST);
    reader.limits(limits);
    reader.decode().ok()
}

fn looks_like_svg(icon: &[u8]) -> bool {
    let start = String::from_utf8_lossy(&icon[..icon.len().min(512)]).to_ascii_lowercase();
    let start = start.trim_start_matches('\u{feff}').trim_start();
    start.starts_with("<svg") || (start.starts_with("<?xml") && start.contains("<svg"))
}

fn drawn(svg: &[u8]) -> Option<DynamicImage> {
    let options = resvg::usvg::Options {
        image_href_resolver: resvg::usvg::ImageHrefResolver {
            resolve_data: resvg::usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _| None),
        },
        ..resvg::usvg::Options::default()
    };
    let tree = resvg::usvg::Tree::from_data(svg, &options).ok()?;
    let size = tree.size();
    let scale = SIDE as f32 / size.width().max(size.height());
    if !scale.is_finite() || scale <= 0. {
        return None;
    }
    let mut pixmap = resvg::tiny_skia::Pixmap::new(SIDE, SIDE)?;
    let dx = (SIDE as f32 - size.width() * scale) / 2.;
    let dy = (SIDE as f32 - size.height() * scale) / 2.;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(dx, dy),
        &mut pixmap.as_mut(),
    );
    let mut image = RgbaImage::new(SIDE, SIDE);
    for (pixel, drawn) in image.pixels_mut().zip(pixmap.pixels()) {
        let color = drawn.demultiply();
        pixel.0 = [color.red(), color.green(), color.blue(), color.alpha()];
    }
    Some(DynamicImage::ImageRgba8(image))
}

#[cfg(test)]
#[path = "site_icons.test.rs"]
mod tests;
