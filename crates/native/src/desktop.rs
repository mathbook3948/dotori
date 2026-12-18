//! Reading other apps' windows through the operating system's accessibility API: UI Automation
//! on Windows and the Accessibility API on macOS. Elsewhere there is nothing to read here.

use std::marker::PhantomData;
use std::path::PathBuf;

/// A window on this PC and the program it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundWindow {
    /// The window handle on Windows, or the process id and window number on macOS.
    pub id: String,
    pub pid: u32,
    pub app: String,
    pub title: String,
    pub focused: bool,
    pub executable: Option<PathBuf>,
    /// The app's bundle id, on macOS.
    pub bundle: Option<String>,
}

/// What an element is, in its operating system's own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A UI Automation control type id.
    Uia(i32),
    /// An Accessibility API role and subrole.
    Ax {
        role: String,
        subrole: Option<String>,
    },
}

/// An element of a window without its children.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElementInfo {
    pub kind: Kind,
    pub name: String,
    /// What it holds, which is never read for a password field.
    pub value: Option<Text>,
    pub focused: bool,
    pub enabled: bool,
    pub selected: bool,
    pub checked: Option<bool>,
    pub expanded: Option<bool>,
    /// Whether it takes a password.
    pub secret: bool,
}

/// How much of a long value a reading takes: its first `head` and its last `tail` characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ends {
    pub head: usize,
    pub tail: usize,
}

impl Ends {
    /// `text`, already read whole, as these ends keep it.
    #[must_use]
    pub fn of(self, text: &str) -> Text {
        let count = text.chars().count();
        if count <= self.head + self.tail {
            return Text::Whole(text.to_owned());
        }
        Text::Ends {
            head: text.chars().take(self.head).collect(),
            cut: Some(count - self.head - self.tail),
            tail: text.chars().skip(count - self.tail).collect(),
        }
    }
}

/// A value as a reading takes it: whole, or only its two ends when it is longer than they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    Whole(String),
    /// The first and last characters, and how many were left out between them when the
    /// operating system tells.
    Ends {
        head: String,
        cut: Option<usize>,
        tail: String,
    },
}

/// Why windows could not be listed or read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    /// The operating system does not let this process read other apps' windows.
    NotAllowed,
    /// No window has the id.
    Gone,
    /// The operating system does not let this process take pictures of other apps' windows; on
    /// macOS, dotori is not allowed under Screen Recording.
    ScreenNotAllowed,
    /// This operating system has no reader here.
    Unsupported,
    /// This operating system can read windows here but not take pictures of them, as macOS
    /// before 14.
    NoCapture,
    /// The element has no way to take the action asked for, and why.
    NoAction(String),
    /// The app was asked to act but did not answer in time, so it may have acted.
    Unanswered,
    /// The app did not answer a reading in time, as when it is busy or still starting.
    Busy,
    /// The operating system failed, and how.
    Failed(String),
}

/// What to do to an element of another app's window, through the accessibility API, and never
/// through the keyboard. A press or double-click the app gives no sure way to do there clicks the
/// element's middle with the real pointer instead, once nothing else shows at that spot. The
/// pointer stays there, as after the owner's own click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act<'a> {
    /// Press it as a click would. On Windows an element served through the MSAA proxy, which
    /// self-drawn controls and many standard ones are, is clicked whenever it shows, since its
    /// app's object may answer an action without doing it; covered or off screen, it is pressed
    /// through its accessibility actions instead.
    Press,
    /// Open it as a double-click would. On macOS `AXOpen` opens it where the element has it, and
    /// otherwise the app and window come to the front before the clicks. On Windows no other
    /// process may bring a window forward, so the clicks do that.
    DoubleClick,
    /// Put this text in it in place of what it holds.
    SetText(&'a str),
    /// Move the keyboard to it.
    Focus,
    /// Move the keyboard to it and press this key once. The key goes only once the element's
    /// window is the one the keyboard types into, and is never sent anywhere else.
    PressKey(Key),
}

/// A key pressed on its own, with no other key held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Space,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

/// The windows on this PC that a person could switch to, in front-to-back order where the
/// operating system gives one. On macOS, when this process is not yet allowed to read them,
/// macOS asks the owner to allow it.
pub fn windows() -> Result<Vec<FoundWindow>, Unread> {
    #[cfg(target_os = "windows")]
    {
        windows_desktop::windows()
    }
    #[cfg(target_os = "macos")]
    {
        macos_desktop::windows()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Err(Unread::Unsupported)
    }
}

#[cfg(target_os = "macos")]
const TYPED_LATELY: f64 = 1.0;

#[cfg(target_os = "windows")]
const WATCHED: (std::time::Duration, u32) = (std::time::Duration::from_millis(15), 10);

/// Whether the owner is using this PC now, so an act could land between their keystrokes or in
/// the middle of a drag: a key or a mouse button is held down at any of a few looks over a short
/// while, or on macOS a key went down within the last second. Elsewhere it cannot tell here.
#[must_use]
pub fn owner_using() -> bool {
    #[cfg(target_os = "windows")]
    {
        let (every, looks) = WATCHED;
        (0..looks).any(|look| {
            if look > 0 {
                std::thread::sleep(every);
            }
            windows_desktop::held()
        })
    }
    #[cfg(target_os = "macos")]
    {
        macos_desktop::seconds_since_key() < TYPED_LATELY || macos_desktop::button_held()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        false
    }
}

/// Whether the process `pid` runs above this one, as an app run as administrator does while dotori
/// does not, so Windows keeps this process from acting on its windows. Elsewhere no window is out
/// of reach this way.
#[must_use]
pub fn runs_above(pid: u32) -> bool {
    #[cfg(target_os = "windows")]
    {
        windows_desktop::runs_above(pid)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = pid;
        false
    }
}

/// A picture of a window: four bytes a pixel, in red, green, blue and alpha order, row by row
/// from the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Where the window sat on screen as the picture was taken.
    pub frame: Frame,
}

/// Where a window sits on screen, in the units a click takes there: pixels on Windows and X11,
/// points on macOS, from the top left of the main display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// The most pixels a picture of a window may hold, so a huge window cannot use up the memory of
/// the process that takes it.
pub const MOST_PIXELS: u64 = 40_000_000;

/// The longest side a picture of a window may have, as long as X11 allows, so scaling a thin
/// picture down cannot need much more memory than the picture itself.
pub const MOST_SIDE: u64 = 65_535;

/// A picture of the window with `id`, as [`windows`] gave it, and of nothing else: the window as
/// it draws itself, without what covers it. On macOS, when this process is not yet allowed to
/// take pictures of other apps' windows, macOS asks the owner to allow it.
pub fn capture(id: &str) -> Result<Pixels, Unread> {
    #[cfg(target_os = "windows")]
    {
        windows_desktop::capture(id)
    }
    #[cfg(target_os = "macos")]
    {
        macos_desktop::capture(id)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = id;
        Err(Unread::Unsupported)
    }
}

/// Where the window with `id`, as [`windows`] gave it, sits on screen now.
pub fn frame(id: &str) -> Result<Frame, Unread> {
    #[cfg(target_os = "windows")]
    {
        windows_desktop::frame(id)
    }
    #[cfg(target_os = "macos")]
    {
        macos_desktop::frame(id)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = id;
        Err(Unread::Unsupported)
    }
}

/// Clicks `times` times with the mouse at the point `x`, `y` on screen, in the units of
/// [`Frame`], only where the window with `id` is what shows at that point. On macOS the window
/// is brought to the front first.
pub fn click_at(id: &str, x: i32, y: i32, times: usize) -> Result<(), Unread> {
    #[cfg(target_os = "windows")]
    {
        windows_desktop::click_on(id, x, y, times)
    }
    #[cfg(target_os = "macos")]
    {
        macos_desktop::click_on(id, x, y, times)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (id, x, y, times);
        Err(Unread::Unsupported)
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn held(width: u64, height: u64) -> Result<(u32, u32), Unread> {
    if width == 0 || height == 0 {
        return Err(Unread::Failed(String::from(
            "the window shows nothing now, as when it is minimized",
        )));
    }
    if width.saturating_mul(height) > MOST_PIXELS || width.max(height) > MOST_SIDE {
        return Err(Unread::Failed(format!(
            "the window is {width}x{height} pixels, too large to take a picture of"
        )));
    }
    Ok((
        u32::try_from(width).unwrap_or(u32::MAX),
        u32::try_from(height).unwrap_or(u32::MAX),
    ))
}

/// An element of a window being read, which cannot outlive the [`Reader`] that found it.
#[derive(Debug)]
pub struct Element<'r>(Handle, PhantomData<&'r Reader>);

#[cfg(target_os = "windows")]
type Handle = windows::Win32::UI::Accessibility::IUIAutomationElement;
#[cfg(target_os = "macos")]
type Handle = objc2_core_foundation::CFRetained<objc2_application_services::AXUIElement>;
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
#[derive(Clone, Debug)]
enum Handle {}

/// One reading of one window, which ends when dropped. It stays on the thread that opened it.
#[derive(Debug)]
pub struct Reader {
    root: Option<Handle>,
    #[cfg_attr(
        not(any(target_os = "windows", target_os = "macos")),
        expect(dead_code, reason = "no reader opens where there is nothing to read")
    )]
    inner: Inner,
}

#[cfg(target_os = "windows")]
type Inner = windows_desktop::Reader;
#[cfg(target_os = "macos")]
type Inner = macos_desktop::Reader;
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
type Inner = ();

impl Reader {
    /// Opens the window with `id`, as [`windows`] gave it, for reading, with each call to the
    /// app that owns it held to a short time so a hung app cannot stall the reading.
    pub fn open(id: &str) -> Result<Self, Unread> {
        #[cfg(target_os = "windows")]
        let opened = windows_desktop::Reader::open(id);
        #[cfg(target_os = "macos")]
        let opened = macos_desktop::Reader::open(id);
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let opened: Result<(Inner, Handle), Unread> = {
            let _ = id;
            Err(Unread::Unsupported)
        };
        opened.map(|(inner, root)| Self {
            root: Some(root),
            inner,
        })
    }

    /// The window itself.
    pub fn root(&self) -> Option<Element<'_>> {
        self.root.clone().map(|root| Element(root, PhantomData))
    }

    /// The element without its children: [`Unread::Gone`] when it is gone, and [`Unread::Busy`]
    /// when its app did not answer in time. Of a long value it takes only what `keep` keeps, and
    /// of a password field no value at all.
    pub fn info(&self, element: &Element<'_>, keep: Ends) -> Result<ElementInfo, Unread> {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            self.inner.info(&element.0, keep)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let _ = keep;
            match element.0 {}
        }
    }

    /// Does `act` to `element`, scrolling it into view first where the app can.
    pub fn act(&self, element: &Element<'_>, act: Act<'_>) -> Result<(), Unread> {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            self.inner.act(&element.0, act)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let _ = act;
            match element.0 {}
        }
    }

    /// The first `most` elements right inside `element`, the rest never asked for, or
    /// [`Unread::Busy`] when its app did not answer in time.
    pub fn children(&self, element: &Element<'_>, most: usize) -> Result<Vec<Element<'_>>, Unread> {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            Ok(self
                .inner
                .children(&element.0, most)?
                .into_iter()
                .map(|child| Element(child, PhantomData))
                .collect())
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let _ = most;
            match element.0 {}
        }
    }
}

#[cfg(target_os = "windows")]
mod windows_desktop;

#[cfg(target_os = "macos")]
mod macos_desktop;
