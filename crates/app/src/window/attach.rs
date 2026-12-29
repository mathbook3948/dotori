//! Files the owner sends with a message: the ones waiting in the composer, and the ones on a
//! message already sent.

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

use crate::window::focus::TabStopExt;
use crate::window::icons::CLOSE_ICON;
use crate::window::icons::FILE_ICON;
use crate::window::line::line;
use crate::window::parts::tip;
use crate::window::theme::Theme;
use crate::window::tokens::ATTACHMENT;
use crate::window::tokens::ATTACHMENT_FILE;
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
/// name, or as a file that is no longer where it was.
#[derive(Clone, Debug)]
pub(crate) enum Shown {
    Picture(Option<Arc<RenderImage>>),
    File,
    Gone,
}

/// What the window has of a picture's thumbnail.
#[derive(Clone, Debug)]
pub(crate) enum Thumb {
    Loading,
    Ready(Arc<RenderImage>),
    Unreadable,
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

/// The middle square of the picture at `path`, scaled to its chip at three pixels a point so it
/// stays sharp on any display. It reads and decodes the file, so it runs off the drawing thread.
pub(crate) fn thumbnail(path: &Path) -> Option<Arc<RenderImage>> {
    let picture = decoded(path)?;
    let side = picture.width().min(picture.height());
    let square = picture.crop_imm(
        (picture.width() - side) / 2,
        (picture.height() - side) / 2,
        side,
        side,
    );
    let pixels = (ATTACHMENT * 3.) as u32;
    Some(drawn(square.resize_exact(
        pixels,
        pixels,
        image::imageops::FilterType::Triangle,
    )))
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
    theme: &Theme,
    take_off: Option<TakeOff>,
) -> Stateful<Div> {
    let group = SharedString::from(format!("chip-{id}"));
    let body: AnyElement = match shown {
        Shown::Picture(thumb) => div()
            .size(px(ATTACHMENT))
            .rounded_md()
            .bg(theme.bubble)
            .children(thumb.map(|thumb| {
                img(ImageSource::Render(thumb))
                    .size_full()
                    .rounded_md()
                    .object_fit(ObjectFit::Fill)
            }))
            .into_any_element(),
        Shown::File | Shown::Gone => {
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
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let kind = match shown {
        Shown::Gone => SharedString::new_static(words().chat.file_gone),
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
