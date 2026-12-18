use dotori_native::desktop::Frame;
use dotori_native::desktop::MOST_PIXELS;
use dotori_native::desktop::Pixels;
use x11rb::connection::Connection;
use x11rb::protocol::composite;
use x11rb::protocol::composite::ConnectionExt as _;
use x11rb::protocol::xproto::AtomEnum;
use x11rb::protocol::xproto::ConnectionExt as _;
use x11rb::protocol::xproto::ImageFormat;
use x11rb::protocol::xproto::ImageOrder;
use x11rb::protocol::xproto::KeyButMask;
use x11rb::protocol::xproto::MapState;
use x11rb::protocol::xproto::Window as Xid;
use x11rb::rust_connection::RustConnection;

use crate::protocol::Failure;

const DEPTH: usize = 3;
const KEY_LOOKS: u32 = 10;
const KEY_LOOK_EVERY: std::time::Duration = std::time::Duration::from_millis(15);
const NEAR: i32 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Client {
    pub(crate) id: Xid,
    pub(crate) title: String,
    pub(crate) rect: (i32, i32, i32, i32),
}

pub(crate) fn capture(
    pid: u32,
    title: &str,
    extents: Option<(i32, i32, i32, i32)>,
) -> Result<Pixels, Failure> {
    let (connection, screen) = RustConnection::connect(None)
        .map_err(|error| Failure::Other(format!("the X display cannot be reached: {error}")))?;
    if !composited(&connection, screen).map_err(x_failed)? {
        return Err(Failure::NoCapture);
    }
    let root = connection.setup().roots[screen].root;
    let found = clients(&connection, root, pid).map_err(x_failed)?;
    let window = choose(found, title, extents)?;
    grab(&connection, window)
}

/// Whether a key or a mouse button is held down on the X display at any of a few looks over a
/// short while, as when the owner is typing or dragging. A display that cannot be reached tells
/// nothing.
pub(crate) fn held() -> bool {
    let Ok((connection, screen)) = RustConnection::connect(None) else {
        return false;
    };
    let root = connection.setup().roots[screen].root;
    (0..KEY_LOOKS).any(|look| {
        if look > 0 {
            std::thread::sleep(KEY_LOOK_EVERY);
        }
        let keys = connection
            .query_keymap()
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|keymap| keymap.keys.iter().any(|keys| *keys != 0));
        let buttons = connection
            .query_pointer(root)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|pointer| {
                pointer
                    .mask
                    .intersects(KeyButMask::BUTTON1 | KeyButMask::BUTTON2 | KeyButMask::BUTTON3)
            });
        keys || buttons
    })
}

pub(crate) fn choose(
    found: Vec<Client>,
    title: &str,
    extents: Option<(i32, i32, i32, i32)>,
) -> Result<Xid, Failure> {
    let titled: Vec<Client> = found
        .into_iter()
        .filter(|client| client.title == title)
        .collect();
    let placed: Vec<&Client> = match (titled.as_slice(), extents) {
        ([one], _) => vec![one],
        (many, Some(extents)) => many
            .iter()
            .filter(|client| near(client.rect, extents))
            .collect(),
        (many, None) => many.iter().collect(),
    };
    match placed.as_slice() {
        [one] => Ok(one.id),
        [] => Err(Failure::Other(String::from(
            "the window cannot be found on the X display to take its picture",
        ))),
        _ => Err(Failure::Other(String::from(
            "more than one window of the app looks the same on the X display, so none is \
             captured",
        ))),
    }
}

fn near(one: (i32, i32, i32, i32), other: (i32, i32, i32, i32)) -> bool {
    (one.0 - other.0).abs() <= NEAR
        && (one.1 - other.1).abs() <= NEAR
        && (one.2 - other.2).abs() <= NEAR
        && (one.3 - other.3).abs() <= NEAR
}

pub(crate) fn composited(
    connection: &RustConnection,
    screen: usize,
) -> Result<bool, Box<dyn std::error::Error>> {
    let name = format!("_NET_WM_CM_S{screen}");
    let selection = connection
        .intern_atom(false, name.as_bytes())?
        .reply()?
        .atom;
    let owner = connection.get_selection_owner(selection)?.reply()?.owner;
    Ok(owner != x11rb::NONE)
}

fn x_failed(error: impl std::fmt::Display) -> Failure {
    Failure::Other(format!("the X display failed: {error}"))
}

fn clients(
    connection: &RustConnection,
    root: Xid,
    pid: u32,
) -> Result<Vec<Client>, Box<dyn std::error::Error>> {
    let pid_atom = connection.intern_atom(false, b"_NET_WM_PID")?.reply()?.atom;
    let name_atom = connection
        .intern_atom(false, b"_NET_WM_NAME")?
        .reply()?
        .atom;
    let utf8 = connection.intern_atom(false, b"UTF8_STRING")?.reply()?.atom;
    let mut found = Vec::new();
    let mut level = vec![root];
    for _ in 0..DEPTH {
        let mut next = Vec::new();
        for parent in level {
            let Ok(tree) = connection.query_tree(parent)?.reply() else {
                continue;
            };
            for window in tree.children {
                next.push(window);
                let owner = connection
                    .get_property(false, window, pid_atom, AtomEnum::CARDINAL, 0, 1)?
                    .reply()
                    .ok()
                    .and_then(|property| property.value32()?.next());
                if owner != Some(pid) {
                    continue;
                }
                let title = connection
                    .get_property(false, window, name_atom, utf8, 0, 1024)?
                    .reply()
                    .ok()
                    .filter(|property| !property.value.is_empty())
                    .or_else(|| {
                        connection
                            .get_property(
                                false,
                                window,
                                AtomEnum::WM_NAME,
                                AtomEnum::STRING,
                                0,
                                1024,
                            )
                            .ok()?
                            .reply()
                            .ok()
                    })
                    .map(|property| String::from_utf8_lossy(&property.value).into_owned())
                    .unwrap_or_default();
                let geometry = connection.get_geometry(window)?.reply()?;
                let at = connection
                    .translate_coordinates(window, root, 0, 0)?
                    .reply()?;
                found.push(Client {
                    id: window,
                    title,
                    rect: (
                        i32::from(at.dst_x),
                        i32::from(at.dst_y),
                        i32::from(geometry.width),
                        i32::from(geometry.height),
                    ),
                });
            }
        }
        level = next;
    }
    Ok(found)
}

fn grab(connection: &RustConnection, window: Xid) -> Result<Pixels, Failure> {
    let attributes = connection
        .get_window_attributes(window)
        .map_err(x_failed)?
        .reply()
        .map_err(|_| Failure::Gone)?;
    if attributes.map_state != MapState::VIEWABLE {
        return Err(Failure::Other(String::from(
            "the window shows nothing now, as when it is minimized",
        )));
    }
    let geometry = connection
        .get_geometry(window)
        .map_err(x_failed)?
        .reply()
        .map_err(|_| Failure::Gone)?;
    let (width, height) = (u32::from(geometry.width), u32::from(geometry.height));
    if u64::from(width) * u64::from(height) > MOST_PIXELS {
        return Err(Failure::Other(format!(
            "the window is {width}x{height} pixels, too large to take a picture of"
        )));
    }
    connection
        .composite_query_version(0, 2)
        .map_err(|_| Failure::NoCapture)?
        .reply()
        .map_err(|_| Failure::NoCapture)?;
    connection
        .composite_redirect_window(window, composite::Redirect::AUTOMATIC)
        .map_err(x_failed)?;
    let pixmap = connection.generate_id().map_err(x_failed)?;
    let named = connection
        .composite_name_window_pixmap(window, pixmap)
        .map_err(x_failed)?
        .check();
    let image = named.map_err(x_failed).and_then(|()| {
        connection
            .get_image(
                ImageFormat::Z_PIXMAP,
                pixmap,
                0,
                0,
                geometry.width,
                geometry.height,
                u32::MAX,
            )
            .map_err(x_failed)?
            .reply()
            .map_err(x_failed)
    });
    let _ = connection.free_pixmap(pixmap);
    let _ = connection.composite_unredirect_window(window, composite::Redirect::AUTOMATIC);
    let _ = connection.flush();
    let image = image?;
    let setup = connection.setup();
    let bits = setup
        .pixmap_formats
        .iter()
        .find(|format| format.depth == image.depth)
        .map(|format| format.bits_per_pixel);
    let pixels = width as usize * height as usize;
    if bits != Some(32)
        || setup.image_byte_order != ImageOrder::LSB_FIRST
        || image.data.len() < pixels * 4
    {
        return Err(Failure::Other(String::from(
            "the X display keeps this window's pixels in a form dotori does not read",
        )));
    }
    let mut rgba = image.data;
    rgba.truncate(pixels * 4);
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = u8::MAX;
    }
    Ok(Pixels {
        width,
        height,
        rgba,
        frame: Frame::default(),
    })
}

#[cfg(test)]
#[path = "x11.test.rs"]
mod tests;
