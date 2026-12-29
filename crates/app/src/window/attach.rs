//! Files the owner sends with a message: the ones waiting in the composer, and the ones on a
//! message already sent.

use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::AnyElement;
use gpui::App;
use gpui::ClickEvent;
use gpui::Div;
use gpui::ElementId;
use gpui::ImageFormat;
use gpui::ImageSource;
use gpui::ObjectFit;
use gpui::RenderImage;
use gpui::SharedString;
use gpui::Stateful;
use gpui::Window;
use gpui::div;
use gpui::img;
use gpui::prelude::*;
use gpui::svg;
use image::ImageDecoder;

use crate::file_relay::name_in;
use crate::window::focus::TabStopExt;
use crate::window::icons::CLOSE_ICON;
use crate::window::icons::FILE_ICON;
use crate::window::line::line;
use crate::window::parts::tip;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::ATTACHMENT;
use crate::window::tokens::ATTACHMENT_FILE;
use crate::window::tokens::ATTACHMENT_SENT;
use crate::window::tokens::ATTACHMENT_SENT_WIDE;
use crate::words::words;
use gpui::px;

const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];
const MOST_ON_DISK: u64 = 50 * 1024 * 1024;
const DECODE_MEMORY: u64 = 512 * 1024 * 1024;
const WHOLE_MOST: u32 = 4096;
const TAKE_OFF: f32 = 20.;
const TAKE_OFF_ICON: f32 = 12.;
const TAKE_OFF_INSET: f32 = 4.;
const FILE_MARK: f32 = 18.;

/// What taking a waiting file off does.
pub(crate) type TakeOff = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// How a file shows: as the picture itself, small, once it is ready, as a file named by its
/// name, as one on its way from another PC, or as a file that is no longer where it was.
#[derive(Clone, Debug)]
pub(crate) enum Shown {
    Picture(Option<Arc<RenderImage>>),
    File,
    Coming,
    Gone,
}

/// How large a picture shows in the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Size {
    /// A small square, for a file the owner picked and knows.
    Small,
    /// Large enough to see what is on it, for a file the assistant sends.
    Large,
}

/// What the window has of a picture's thumbnail.
#[derive(Clone, Debug)]
pub(crate) enum Thumb {
    Loading,
    Ready(Arc<RenderImage>),
    Unreadable,
}

/// The thumbnails the window has, by the path of the picture.
#[derive(Debug, Default)]
pub(crate) struct Thumbs {
    small: HashMap<PathBuf, Thumb>,
    large: HashMap<PathBuf, Thumb>,
}

impl Thumbs {
    pub(crate) fn of(&self, size: Size) -> &HashMap<PathBuf, Thumb> {
        match size {
            Size::Small => &self.small,
            Size::Large => &self.large,
        }
    }

    pub(crate) fn of_mut(&mut self, size: Size) -> &mut HashMap<PathBuf, Thumb> {
        match size {
            Size::Small => &mut self.small,
            Size::Large => &mut self.large,
        }
    }
}

impl Thumb {
    pub(crate) fn shown(thumb: Option<&Self>) -> Shown {
        match thumb {
            None | Some(Self::Loading) => Shown::Picture(None),
            Some(Self::Ready(picture)) => Shown::Picture(Some(Arc::clone(picture))),
            Some(Self::Unreadable) => Shown::File,
        }
    }
}

/// Whether the file at `path` is shown as a picture. It is told by its name here, since the
/// window only draws it; the daemon reads the file to tell the model.
pub(crate) fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            PICTURES
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

fn decoded(path: &Path) -> Option<image::DynamicImage> {
    if std::fs::metadata(path).ok()?.len() > MOST_ON_DISK {
        return None;
    }
    let mut decoder = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(DECODE_MEMORY);
    limits.reserve(decoder.total_bytes()).ok()?;
    decoder.set_limits(limits).ok()?;
    let held = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(held);
    Some(picture)
}

fn drawn(picture: image::DynamicImage) -> Arc<RenderImage> {
    let mut pixels = picture.into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
}

/// The picture at `path` as it shows at `size`, whose sides [`sides`] gives, scaled so it stays
/// sharp on any display. What does not fit is cut off evenly. It reads and decodes the file, so it runs off the drawing thread.
pub(crate) fn thumbnail(path: &Path, size: Size) -> Option<Arc<RenderImage>> {
    let picture = decoded(path)?;
    if picture.width() == 0 || picture.height() == 0 {
        return None;
    }
    let (width, height) = sides(picture.width() as f32 / picture.height() as f32, size);
    let sharp = match size {
        Size::Small => 3.,
        Size::Large => 2.,
    };
    let ratio = width / height;
    let wide = (picture.height() as f32 * ratio).round() as u32;
    let tall = (picture.width() as f32 / ratio).round() as u32;
    let (wide, tall) = (
        wide.clamp(1, picture.width()),
        tall.clamp(1, picture.height()),
    );
    let whole = picture.crop_imm(
        (picture.width() - wide) / 2,
        (picture.height() - tall) / 2,
        wide,
        tall,
    );
    Some(drawn(whole.resize_exact(
        (width * sharp) as u32,
        (height * sharp) as u32,
        image::imageops::FilterType::Triangle,
    )))
}

fn sides(ratio: f32, size: Size) -> (f32, f32) {
    match size {
        Size::Small => (ATTACHMENT, ATTACHMENT),
        Size::Large => (
            (ATTACHMENT_SENT * ratio).clamp(ATTACHMENT, ATTACHMENT_SENT_WIDE),
            ATTACHMENT_SENT,
        ),
    }
}

fn frame(thumb: Option<&RenderImage>, size: Size) -> (f32, f32) {
    let ratio = thumb.map_or(1., |thumb| {
        let pixels = thumb.size(0);
        pixels.width.0 as f32 / pixels.height.0 as f32
    });
    sides(ratio, size)
}

/// The whole picture at `path`, for looking at it large, no side longer than [`WHOLE_MOST`]
/// pixels. It reads and decodes the file, so it runs off the drawing thread.
pub(crate) fn whole(path: &Path) -> Option<Arc<RenderImage>> {
    let picture = decoded(path)?;
    if picture.width() == 0 || picture.height() == 0 {
        return None;
    }
    let picture = if picture.width().max(picture.height()) > WHOLE_MOST {
        picture.resize(
            WHOLE_MOST,
            WHOLE_MOST,
            image::imageops::FilterType::Triangle,
        )
    } else {
        picture
    };
    Some(drawn(picture))
}

/// The extension a pasted picture is saved under.
pub(crate) fn extension(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Webp => "webp",
        ImageFormat::Gif => "gif",
        ImageFormat::Svg => "svg",
        ImageFormat::Bmp => "bmp",
        ImageFormat::Tiff => "tiff",
        ImageFormat::Ico => "ico",
        ImageFormat::Pnm => "pnm",
    }
}

/// The paths among `paths` the owner can send: absolute paths to files. It reads the disk, so
/// it runs off the drawing thread.
pub(crate) fn sendable(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths
        .into_iter()
        .filter(|path| path.is_absolute() && path.is_file())
        .collect()
}

/// One file as a chip: the picture itself, or a card with the file's mark, name and kind. With
/// `take_off`, a button to take it off shows at its corner while the pointer rests on it.
pub(crate) fn chip(
    id: ElementId,
    path: &Path,
    shown: Shown,
    size: Size,
    theme: &Theme,
    take_off: Option<TakeOff>,
) -> Stateful<Div> {
    let group = SharedString::from(format!("chip-{id}"));
    let body: AnyElement = match shown {
        Shown::Picture(thumb) => {
            let (width, height) = frame(thumb.as_deref(), size);
            div()
                .w(px(width))
                .h(px(height))
                .rounded_md()
                .map(|frame| match size {
                    Size::Small => frame.bg(theme.bubble),
                    Size::Large => frame.raised(theme),
                })
                .children(thumb.map(|thumb| {
                    img(ImageSource::Render(thumb))
                        .size_full()
                        .rounded_md()
                        .object_fit(ObjectFit::Fill)
                }))
                .into_any_element()
        }
        Shown::File | Shown::Coming | Shown::Gone => {
            file_card(path, shown, theme, take_off.is_some()).into_any_element()
        }
    };
    let selector = id.to_string();
    div()
        .id(id)
        .debug_selector(move || selector.clone())
        .group(group.clone())
        .relative()
        .flex_none()
        .child(body)
        .when_some(take_off, |chip, take_off| {
            chip.child(
                div()
                    .id("take-off")
                    .debug_selector(|| String::from("take-off"))
                    .absolute()
                    .top(px(TAKE_OFF_INSET))
                    .right(px(TAKE_OFF_INSET))
                    .size(px(TAKE_OFF))
                    .rounded_full()
                    .cursor_pointer()
                    .tooltip(tip(vec![SharedString::new_static(words().chat.take_off)]))
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(theme.text)
                            .opacity(0.)
                            .group_hover(group, |mark| mark.opacity(1.))
                            .child(
                                svg()
                                    .path(CLOSE_ICON)
                                    .size(px(TAKE_OFF_ICON))
                                    .text_color(theme.canvas),
                            ),
                    )
                    .in_tab_order(theme)
                    .on_click(move |event, window, cx| {
                        cx.stop_propagation();
                        take_off(event, window, cx)
                    }),
            )
        })
}

fn file_card(path: &Path, shown: Shown, theme: &Theme, room_to_take_off: bool) -> Div {
    let name = name_in(&path.to_string_lossy()).to_owned();
    let kind = match shown {
        Shown::Gone => SharedString::new_static(words().chat.file_gone),
        Shown::Coming => SharedString::new_static(words().chat.file_coming),
        _ => SharedString::from(
            path.extension()
                .map(|extension| extension.to_string_lossy().to_uppercase())
                .unwrap_or_default(),
        ),
    };
    div()
        .flex()
        .items_center()
        .gap_2p5()
        .h(px(ATTACHMENT))
        .w(px(ATTACHMENT_FILE))
        .pl_3()
        .pr(px(if room_to_take_off {
            TAKE_OFF + 2. * TAKE_OFF_INSET
        } else {
            12.
        }))
        .rounded_md()
        .bg(theme.bubble)
        .child(
            svg()
                .flex_none()
                .path(FILE_ICON)
                .size(px(FILE_MARK))
                .text_color(theme.muted),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .flex_1()
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(theme.text)
                        .child(line(name)),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(theme.muted)
                        .child(line(kind)),
                ),
        )
}

#[cfg(test)]
#[path = "attach.test.rs"]
mod tests;
