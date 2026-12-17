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
/// through the keyboard. Only a double-click goes another way, where the app has no open action
/// for the element that stands for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act<'a> {
    /// Press it as a click would.
    Press,
    /// Open it as a double-click would, at the element's middle. On Windows the clicks go as
    /// messages to the window there alone, which moves no pointer and reaches no other app; an
    /// item's default action may only select it. On macOS `AXOpen` opens it where the element
    /// has it, and otherwise the app and window come to the front and the mouse clicks twice,
    /// once nothing else shows there, and goes back where it was.
    DoubleClick,
    /// Put this text in it in place of what it holds.
    SetText(&'a str),
    /// Move the keyboard to it.
    Focus,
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

/// A picture of a window: four bytes a pixel, in red, green, blue and alpha order, row by row
/// from the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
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
mod windows_desktop {
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::PathBuf;
    use std::sync::Once;

    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Foundation::RPC_E_CALL_REJECTED;
    use windows::Win32::Foundation::RPC_E_SERVERCALL_RETRYLATER;
    use windows::Win32::Foundation::WPARAM;
    use windows::Win32::Graphics::Dwm::DWMWA_CLOAKED;
    use windows::Win32::Graphics::Dwm::DwmGetWindowAttribute;
    use windows::Win32::Graphics::Gdi::BI_RGB;
    use windows::Win32::Graphics::Gdi::BITMAPINFO;
    use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
    use windows::Win32::Graphics::Gdi::CreateCompatibleBitmap;
    use windows::Win32::Graphics::Gdi::CreateCompatibleDC;
    use windows::Win32::Graphics::Gdi::DIB_RGB_COLORS;
    use windows::Win32::Graphics::Gdi::DeleteDC;
    use windows::Win32::Graphics::Gdi::DeleteObject;
    use windows::Win32::Graphics::Gdi::GetDC;
    use windows::Win32::Graphics::Gdi::GetDIBits;
    use windows::Win32::Graphics::Gdi::ReleaseDC;
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::Graphics::Gdi::SelectObject;
    use windows::Win32::Storage::FileSystem::GetFileVersionInfoSizeW;
    use windows::Win32::Storage::FileSystem::GetFileVersionInfoW;
    use windows::Win32::Storage::FileSystem::VerQueryValueW;
    use windows::Win32::Storage::Xps::PRINT_WINDOW_FLAGS;
    use windows::Win32::Storage::Xps::PrintWindow;
    use windows::Win32::System::Com::CLSCTX_INPROC_SERVER;
    use windows::Win32::System::Com::COINIT_MULTITHREADED;
    use windows::Win32::System::Com::CoCreateInstance;
    use windows::Win32::System::Com::CoInitializeEx;
    use windows::Win32::System::Com::CoUninitialize;
    use windows::Win32::System::Threading::OpenProcess;
    use windows::Win32::System::Threading::PROCESS_NAME_WIN32;
    use windows::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION;
    use windows::Win32::System::Threading::QueryFullProcessImageNameW;
    use windows::Win32::UI::Accessibility::CUIAutomation8;
    use windows::Win32::UI::Accessibility::ExpandCollapseState_Collapsed;
    use windows::Win32::UI::Accessibility::ExpandCollapseState_Expanded;
    use windows::Win32::UI::Accessibility::ExpandCollapseState_PartiallyExpanded;
    use windows::Win32::UI::Accessibility::IUIAutomation;
    use windows::Win32::UI::Accessibility::IUIAutomation2;
    use windows::Win32::UI::Accessibility::IUIAutomationCacheRequest;
    use windows::Win32::UI::Accessibility::IUIAutomationElement;
    use windows::Win32::UI::Accessibility::IUIAutomationExpandCollapsePattern;
    use windows::Win32::UI::Accessibility::IUIAutomationInvokePattern;
    use windows::Win32::UI::Accessibility::IUIAutomationLegacyIAccessiblePattern;
    use windows::Win32::UI::Accessibility::IUIAutomationScrollItemPattern;
    use windows::Win32::UI::Accessibility::IUIAutomationSelectionItemPattern;
    use windows::Win32::UI::Accessibility::IUIAutomationTextPattern;
    use windows::Win32::UI::Accessibility::IUIAutomationTogglePattern;
    use windows::Win32::UI::Accessibility::IUIAutomationTreeWalker;
    use windows::Win32::UI::Accessibility::IUIAutomationValuePattern;
    use windows::Win32::UI::Accessibility::TextPatternRangeEndpoint_End;
    use windows::Win32::UI::Accessibility::TextPatternRangeEndpoint_Start;
    use windows::Win32::UI::Accessibility::TextUnit_Character;
    use windows::Win32::UI::Accessibility::ToggleState_Off;
    use windows::Win32::UI::Accessibility::ToggleState_On;
    use windows::Win32::UI::Accessibility::UIA_ControlTypePropertyId;
    use windows::Win32::UI::Accessibility::UIA_DocumentControlTypeId;
    use windows::Win32::UI::Accessibility::UIA_E_TIMEOUT;
    use windows::Win32::UI::Accessibility::UIA_EditControlTypeId;
    use windows::Win32::UI::Accessibility::UIA_ExpandCollapseExpandCollapseStatePropertyId;
    use windows::Win32::UI::Accessibility::UIA_ExpandCollapsePatternId;
    use windows::Win32::UI::Accessibility::UIA_HasKeyboardFocusPropertyId;
    use windows::Win32::UI::Accessibility::UIA_InvokePatternId;
    use windows::Win32::UI::Accessibility::UIA_IsEnabledPropertyId;
    use windows::Win32::UI::Accessibility::UIA_IsPasswordPropertyId;
    use windows::Win32::UI::Accessibility::UIA_LegacyIAccessiblePatternId;
    use windows::Win32::UI::Accessibility::UIA_NamePropertyId;
    use windows::Win32::UI::Accessibility::UIA_ScrollItemPatternId;
    use windows::Win32::UI::Accessibility::UIA_SelectionItemIsSelectedPropertyId;
    use windows::Win32::UI::Accessibility::UIA_SelectionItemPatternId;
    use windows::Win32::UI::Accessibility::UIA_TextPatternId;
    use windows::Win32::UI::Accessibility::UIA_TogglePatternId;
    use windows::Win32::UI::Accessibility::UIA_ToggleToggleStatePropertyId;
    use windows::Win32::UI::Accessibility::UIA_ValuePatternId;
    use windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
    use windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext;
    use windows::Win32::UI::WindowsAndMessaging::CS_DBLCLKS;
    use windows::Win32::UI::WindowsAndMessaging::CWP_SKIPDISABLED;
    use windows::Win32::UI::WindowsAndMessaging::CWP_SKIPINVISIBLE;
    use windows::Win32::UI::WindowsAndMessaging::CWP_SKIPTRANSPARENT;
    use windows::Win32::UI::WindowsAndMessaging::ChildWindowFromPointEx;
    use windows::Win32::UI::WindowsAndMessaging::EnumWindows;
    use windows::Win32::UI::WindowsAndMessaging::GA_ROOT;
    use windows::Win32::UI::WindowsAndMessaging::GCL_STYLE;
    use windows::Win32::UI::WindowsAndMessaging::GW_OWNER;
    use windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE;
    use windows::Win32::UI::WindowsAndMessaging::GetAncestor;
    use windows::Win32::UI::WindowsAndMessaging::GetClassLongPtrW;
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    use windows::Win32::UI::WindowsAndMessaging::GetWindow;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    use windows::Win32::UI::WindowsAndMessaging::IsHungAppWindow;
    use windows::Win32::UI::WindowsAndMessaging::IsIconic;
    use windows::Win32::UI::WindowsAndMessaging::IsWindow;
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
    use windows::Win32::UI::WindowsAndMessaging::SW_RESTORE;
    use windows::Win32::UI::WindowsAndMessaging::ShowWindow;
    use windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK;
    use windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN;
    use windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP;
    use windows::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE;
    use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW;
    use windows::Win32::UI::WindowsAndMessaging::WindowFromPoint;
    use windows::core::BOOL;
    use windows::core::BSTR;
    use windows::core::Interface;
    use windows::core::PCWSTR;
    use windows::core::PWSTR;

    use super::Act;
    use super::ElementInfo;
    use super::Ends;
    use super::FoundWindow;
    use super::Kind;
    use super::Pixels;
    use super::Text;
    use super::Unread;

    const CALL_TIMEOUT_MS: u32 = 2000;
    const SHOWN_DEPTH: usize = 64;
    const COVERED: &str = "another part of its window covers it, so it cannot be double-clicked";
    const LEFT_BUTTON: usize = 0x0001;
    const PW_RENDERFULLCONTENT: u32 = 2;
    const TITLE: usize = 512;

    fn failed(error: windows::core::Error) -> Unread {
        Unread::Failed(error.message())
    }

    fn timed_out(error: &windows::core::Error) -> bool {
        error.code().0.cast_unsigned() == UIA_E_TIMEOUT
    }

    fn unopened(window: HWND, error: &windows::core::Error) -> Unread {
        let code = error.code();
        // ast-grep-ignore
        // SAFETY: IsWindow takes any value and only answers whether it names a live window.
        let exists = unsafe { IsWindow(Some(window)) }.as_bool();
        // ast-grep-ignore
        // SAFETY: IsHungAppWindow takes any handle and only answers.
        let hung = exists && unsafe { IsHungAppWindow(window) }.as_bool();
        let turned_away = code == RPC_E_CALL_REJECTED || code == RPC_E_SERVERCALL_RETRYLATER;
        if !exists {
            Unread::Gone
        } else if timed_out(error) || turned_away || hung {
            Unread::Busy
        } else {
            Unread::Failed(format!("{} ({:#010x})", error.message(), code.0))
        }
    }

    fn acting(error: windows::core::Error) -> Unread {
        if timed_out(&error) {
            Unread::Unanswered
        } else {
            failed(error)
        }
    }

    fn press(element: &IUIAutomationElement) -> Result<(), Unread> {
        // ast-grep-ignore
        // SAFETY: `element` is a live element, and each pattern asked of it is used only here.
        unsafe {
            if let Some(pattern) = answered(
                element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId),
            )? {
                return pattern.Invoke().map_err(acting);
            }
            if let Some(pattern) = answered(
                element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId),
            )? {
                return pattern.Toggle().map_err(acting);
            }
            if let Some(pattern) = answered(
                element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                ),
            )? {
                return pattern.Select().map_err(acting);
            }
            if let Some(pattern) = answered(
                element.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                    UIA_ExpandCollapsePatternId,
                ),
            )? {
                let open = pattern.CurrentExpandCollapseState().is_ok_and(|state| {
                    state == ExpandCollapseState_Expanded
                        || state == ExpandCollapseState_PartiallyExpanded
                });
                return if open {
                    pattern.Collapse()
                } else {
                    pattern.Expand()
                }
                .map_err(acting);
            }
            if let Some(pattern) = answered(
                element.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                    UIA_LegacyIAccessiblePatternId,
                ),
            )? {
                return pattern.DoDefaultAction().map_err(acting);
            }
        }
        Err(Unread::NoAction(String::from(
            "the element cannot be pressed",
        )))
    }

    unsafe extern "system" fn collect(window: HWND, found: LPARAM) -> BOOL {
        // ast-grep-ignore
        // SAFETY: `found` is the address of the Vec that `windows` lends EnumWindows for this call.
        let found = unsafe { &mut *(found.0 as *mut Vec<HWND>) };
        found.push(window);
        BOOL(1)
    }

    fn in_real_pixels() {
        static AWARE: Once = Once::new();
        AWARE.call_once(|| {
            // ast-grep-ignore
            // SAFETY: the call takes a predefined context and only changes how this process is told sizes; a second call in a process that set it already fails harmlessly.
            let _ = unsafe {
                SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            };
        });
    }

    pub(super) fn windows() -> Result<Vec<FoundWindow>, Unread> {
        in_real_pixels();
        let mut all: Vec<HWND> = Vec::new();
        // ast-grep-ignore
        // SAFETY: `collect` only pushes onto `all`, which outlives the call.
        unsafe { EnumWindows(Some(collect), LPARAM(&raw mut all as isize)) }.map_err(failed)?;
        // ast-grep-ignore
        // SAFETY: GetForegroundWindow takes nothing and only answers a handle.
        let front = unsafe { GetForegroundWindow() };
        Ok(all
            .into_iter()
            .filter(|window| switchable(*window))
            .filter_map(|window| {
                let title = title(window)?;
                let mut pid = 0u32;
                // ast-grep-ignore
                // SAFETY: `window` is a handle EnumWindows gave, and `pid` is a live u32 to fill.
                unsafe { GetWindowThreadProcessId(window, Some(&raw mut pid)) };
                let executable = executable(pid);
                let app = executable
                    .as_ref()
                    .and_then(|path| {
                        described(path).or_else(|| {
                            path.file_stem()
                                .map(|stem| stem.to_string_lossy().into_owned())
                        })
                    })
                    .unwrap_or_default();
                Some(FoundWindow {
                    id: (window.0 as isize).to_string(),
                    pid,
                    app,
                    title,
                    focused: window == front,
                    executable,
                    bundle: None,
                })
            })
            .collect())
    }

    fn switchable(window: HWND) -> bool {
        // ast-grep-ignore
        // SAFETY: IsWindowVisible takes any handle and only answers.
        if !unsafe { IsWindowVisible(window) }.as_bool() {
            return false;
        }
        // ast-grep-ignore
        // SAFETY: GetWindow takes any handle and only answers its owner, if any.
        if unsafe { GetWindow(window, GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid()) {
            return false;
        }
        // ast-grep-ignore
        // SAFETY: GetWindowLongPtrW takes any handle and only reads its extended style.
        let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) };
        if style & (WS_EX_TOOLWINDOW.0 as isize) != 0 {
            return false;
        }
        let mut cloaked = 0u32;
        // ast-grep-ignore
        // SAFETY: `cloaked` is a live u32 and the size given is its size.
        let asked = unsafe {
            DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            )
        };
        asked.is_err() || cloaked == 0
    }

    fn title(window: HWND) -> Option<String> {
        let mut text = [0u16; TITLE];
        // ast-grep-ignore
        // SAFETY: `text` is a live buffer of TITLE units, which the call fills at most.
        let length = unsafe { GetWindowTextW(window, &mut text) };
        let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
        Some(String::from_utf16_lossy(&text[..length.min(TITLE)]))
    }

    fn described(program: &std::path::Path) -> Option<String> {
        let wide: Vec<u16> = program
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let path = PCWSTR(wide.as_ptr());
        // ast-grep-ignore
        // SAFETY: `path` points at a live, nul-ended wide string.
        let size = unsafe { GetFileVersionInfoSizeW(path, None) };
        if size == 0 {
            return None;
        }
        let mut block = vec![0u8; usize::try_from(size).ok()?];
        // ast-grep-ignore
        // SAFETY: `block` holds `size` bytes, which the call fills at most.
        unsafe { GetFileVersionInfoW(path, None, size, block.as_mut_ptr().cast()) }.ok()?;
        let query = |name: &str| -> Option<(*const u8, u32)> {
            let name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            let mut found: *mut std::ffi::c_void = std::ptr::null_mut();
            let mut length = 0u32;
            // ast-grep-ignore
            // SAFETY: `block` is the version information read above, and the call points `found` into it.
            let ok = unsafe {
                VerQueryValueW(
                    block.as_ptr().cast(),
                    PCWSTR(name.as_ptr()),
                    &raw mut found,
                    &raw mut length,
                )
            };
            (ok.as_bool() && !found.is_null() && length > 0)
                .then_some((found.cast_const().cast(), length))
        };
        let (languages, bytes) = query("\\VarFileInfo\\Translation")?;
        if bytes < 4 {
            return None;
        }
        // ast-grep-ignore
        // SAFETY: the translation table holds at least one pair of 16-bit numbers inside `block`.
        let (language, page) = unsafe {
            (
                languages.cast::<u16>().read_unaligned(),
                languages.cast::<u16>().add(1).read_unaligned(),
            )
        };
        let (text, units) = query(&format!(
            "\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"
        ))?;
        // ast-grep-ignore
        // SAFETY: the description is `units` wide characters inside `block`, which lives here.
        let described =
            unsafe { std::slice::from_raw_parts(text.cast::<u16>(), usize::try_from(units).ok()?) };
        let described = String::from_utf16_lossy(described);
        let described = described.trim_end_matches('\0').trim();
        (!described.is_empty()).then(|| described.to_owned())
    }

    fn executable(pid: u32) -> Option<PathBuf> {
        // ast-grep-ignore
        // SAFETY: OpenProcess takes any id and gives a handle only to query, closed below.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        // ast-grep-ignore
        // SAFETY: `path` holds `length` units, and the call writes at most that many.
        let read = unsafe {
            QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &raw mut length,
            )
        };
        // ast-grep-ignore
        // SAFETY: `process` is the handle OpenProcess gave above, closed once here.
        let _ = unsafe { CloseHandle(process) };
        read.ok()?;
        let length = (length as usize).min(path.len());
        Some(PathBuf::from(String::from_utf16_lossy(&path[..length])))
    }

    pub(super) fn capture(id: &str) -> Result<Pixels, Unread> {
        in_real_pixels();
        let handle: isize = id.parse().map_err(|_| Unread::Gone)?;
        let window = HWND(handle as *mut _);
        // ast-grep-ignore
        // SAFETY: IsWindow takes any value and only answers whether it names a live window.
        if !unsafe { IsWindow(Some(window)) }.as_bool() {
            return Err(Unread::Gone);
        }
        // ast-grep-ignore
        // SAFETY: IsIconic takes any handle and only answers.
        if unsafe { IsIconic(window) }.as_bool() {
            return Err(Unread::Failed(String::from(
                "the window is minimized, so it shows nothing to take a picture of",
            )));
        }
        let mut rect = RECT::default();
        // ast-grep-ignore
        // SAFETY: `rect` is a live RECT the call fills.
        unsafe { GetWindowRect(window, &raw mut rect) }.map_err(failed)?;
        let (width, height) = super::held(
            u64::try_from(rect.right.saturating_sub(rect.left)).unwrap_or(0),
            u64::try_from(rect.bottom.saturating_sub(rect.top)).unwrap_or(0),
        )?;
        let (across, down) = (width as i32, height as i32);
        let mut bgra = vec![0u8; width as usize * height as usize * 4];
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: across,
                biHeight: -down,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // ast-grep-ignore
        // SAFETY: every handle made here is checked, used only here, and released before returning; `bgra` holds `down` rows of `across` pixels of four bytes, which GetDIBits writes at most.
        let (printed, lines) = unsafe {
            let screen = GetDC(None);
            if screen.is_invalid() {
                return Err(Unread::Failed(String::from(
                    "the screen cannot be drawn on",
                )));
            }
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, across, down);
            let mut printed = false;
            let mut lines = 0;
            if !memory.is_invalid() && !bitmap.is_invalid() {
                let old = SelectObject(memory, bitmap.into());
                printed =
                    PrintWindow(window, memory, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool();
                SelectObject(memory, old);
                lines = GetDIBits(
                    memory,
                    bitmap,
                    0,
                    height,
                    Some(bgra.as_mut_ptr().cast()),
                    &raw mut info,
                    DIB_RGB_COLORS,
                );
            }
            if !bitmap.is_invalid() {
                let _ = DeleteObject(bitmap.into());
            }
            if !memory.is_invalid() {
                let _ = DeleteDC(memory);
            }
            ReleaseDC(None, screen);
            (printed, lines)
        };
        if !printed || lines != down {
            return Err(Unread::Failed(String::from(
                "the window did not draw itself for its picture",
            )));
        }
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            pixel[3] = u8::MAX;
        }
        Ok(Pixels {
            width,
            height,
            rgba: bgra,
        })
    }

    #[derive(Debug)]
    struct Com(bool);

    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                // ast-grep-ignore
                // SAFETY: this thread's CoInitializeEx succeeded, and every COM object it made is released first.
                unsafe { CoUninitialize() };
            }
        }
    }

    fn double_click_at(root: HWND, point: POINT) -> Result<(), Unread> {
        // ast-grep-ignore
        // SAFETY: `root` is the live window this reader opened, every handle below is one Windows gave for a window inside it, and each POINT is a live value the call fills.
        unsafe {
            let mut target = root;
            for _ in 0..SHOWN_DEPTH {
                let mut inside = point;
                if !ScreenToClient(target, &raw mut inside).as_bool() {
                    break;
                }
                let child = ChildWindowFromPointEx(
                    target,
                    inside,
                    CWP_SKIPINVISIBLE | CWP_SKIPDISABLED | CWP_SKIPTRANSPARENT,
                );
                if child.is_invalid() || child == target {
                    break;
                }
                target = child;
            }
            let mut inside = point;
            if !ScreenToClient(target, &raw mut inside).as_bool() {
                return Err(Unread::Gone);
            }
            let at = LPARAM(
                ((isize::from(inside.y as i16) & 0xFFFF) << 16)
                    | (isize::from(inside.x as i16) & 0xFFFF),
            );
            let second = if GetClassLongPtrW(target, GCL_STYLE) & CS_DBLCLKS.0 as usize != 0 {
                WM_LBUTTONDBLCLK
            } else {
                WM_LBUTTONDOWN
            };
            for (message, buttons) in [
                (WM_MOUSEMOVE, 0),
                (WM_LBUTTONDOWN, LEFT_BUTTON),
                (WM_LBUTTONUP, 0),
                (second, LEFT_BUTTON),
                (WM_LBUTTONUP, 0),
            ] {
                PostMessageW(Some(target), message, WPARAM(buttons), at).map_err(failed)?;
            }
        }
        Ok(())
    }

    #[derive(Debug)]
    pub(super) struct Reader {
        automation: IUIAutomation,
        window: HWND,
        cache: IUIAutomationCacheRequest,
        walker: IUIAutomationTreeWalker,
        _com: Com,
    }

    impl Reader {
        pub(super) fn open(id: &str) -> Result<(Self, IUIAutomationElement), Unread> {
            in_real_pixels();
            let handle: isize = id.parse().map_err(|_| Unread::Gone)?;
            let window = HWND(handle as *mut _);
            // ast-grep-ignore
            // SAFETY: IsWindow takes any value and only answers whether it names a live window.
            if !unsafe { IsWindow(Some(window)) }.as_bool() {
                return Err(Unread::Gone);
            }
            // ast-grep-ignore
            // SAFETY: COM starts once on this thread, and Com ends it when the reader drops.
            let com = Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok());
            // ast-grep-ignore
            // SAFETY: CUIAutomation8 is the UI Automation class, made in this process.
            let automation: IUIAutomation =
                unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }
                    .map_err(failed)?;
            if let Ok(timed) = automation.cast::<IUIAutomation2>() {
                // ast-grep-ignore
                // SAFETY: the timeouts are plain numbers of milliseconds.
                let _ = unsafe { timed.SetConnectionTimeout(CALL_TIMEOUT_MS) };
                // ast-grep-ignore
                // SAFETY: the timeouts are plain numbers of milliseconds.
                let _ = unsafe { timed.SetTransactionTimeout(CALL_TIMEOUT_MS) };
            }
            // ast-grep-ignore
            // SAFETY: every call below takes live objects made here and plain ids.
            let (cache, walker, root) = unsafe {
                let cache = automation.CreateCacheRequest().map_err(failed)?;
                for property in [
                    UIA_ControlTypePropertyId,
                    UIA_NamePropertyId,
                    UIA_IsEnabledPropertyId,
                    UIA_HasKeyboardFocusPropertyId,
                    UIA_IsPasswordPropertyId,
                    UIA_ToggleToggleStatePropertyId,
                    UIA_ExpandCollapseExpandCollapseStatePropertyId,
                    UIA_SelectionItemIsSelectedPropertyId,
                ] {
                    cache.AddProperty(property).map_err(failed)?;
                }
                for pattern in [
                    UIA_ValuePatternId,
                    UIA_TextPatternId,
                    UIA_TogglePatternId,
                    UIA_ExpandCollapsePatternId,
                    UIA_SelectionItemPatternId,
                ] {
                    cache.AddPattern(pattern).map_err(failed)?;
                }
                let walker = automation.ControlViewWalker().map_err(failed)?;
                let root = automation
                    .ElementFromHandleBuildCache(window, &cache)
                    .map_err(|error| unopened(window, &error))?;
                (cache, walker, root)
            };
            Ok((
                Self {
                    automation,
                    window,
                    cache,
                    walker,
                    _com: com,
                },
                root,
            ))
        }

        pub(super) fn info(
            &self,
            element: &IUIAutomationElement,
            keep: Ends,
        ) -> Result<ElementInfo, Unread> {
            // ast-grep-ignore
            // SAFETY: `element` is a live element built with this reader's cache, read from its cache.
            unsafe {
                let kind = element.CachedControlType().map_err(|_| Unread::Gone)?.0;
                let name = element.CachedName().map_err(|_| Unread::Gone)?.to_string();
                let secret = element
                    .CachedIsPassword()
                    .map_or(true, |secret| secret.as_bool());
                let value = if secret {
                    None
                } else {
                    value(element, kind, keep)?
                };
                let checked = element
                    .GetCachedPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                    .and_then(|pattern| pattern.CachedToggleState())
                    .ok()
                    .and_then(|state| {
                        if state == ToggleState_On {
                            Some(true)
                        } else if state == ToggleState_Off {
                            Some(false)
                        } else {
                            None
                        }
                    });
                let expanded = element
                    .GetCachedPatternAs::<IUIAutomationExpandCollapsePattern>(
                        UIA_ExpandCollapsePatternId,
                    )
                    .and_then(|pattern| pattern.CachedExpandCollapseState())
                    .ok()
                    .and_then(|state| {
                        if state == ExpandCollapseState_Expanded
                            || state == ExpandCollapseState_PartiallyExpanded
                        {
                            Some(true)
                        } else if state == ExpandCollapseState_Collapsed {
                            Some(false)
                        } else {
                            None
                        }
                    });
                let selected = element
                    .GetCachedPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )
                    .and_then(|pattern| pattern.CachedIsSelected())
                    .is_ok_and(|selected| selected.as_bool());
                Ok(ElementInfo {
                    kind: Kind::Uia(kind),
                    name,
                    value,
                    focused: element
                        .CachedHasKeyboardFocus()
                        .is_ok_and(|focused| focused.as_bool()),
                    enabled: element
                        .CachedIsEnabled()
                        .is_ok_and(|enabled| enabled.as_bool()),
                    selected,
                    checked,
                    expanded,
                    secret,
                })
            }
        }

        pub(super) fn act(
            &self,
            element: &IUIAutomationElement,
            act: Act<'_>,
        ) -> Result<(), Unread> {
            // ast-grep-ignore
            // SAFETY: `element` is a live element of this reader, and each pattern asked of it is used only here.
            unsafe {
                if let Ok(item) = element
                    .GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)
                {
                    let _ = item.ScrollIntoView();
                }
                match act {
                    Act::Focus => element.SetFocus().map_err(acting),
                    Act::SetText(text) => {
                        let value =
                            answered(element.GetCurrentPatternAs::<IUIAutomationValuePattern>(
                                UIA_ValuePatternId,
                            ))?
                            .ok_or_else(|| {
                                Unread::NoAction(String::from("the element takes no text"))
                            })?;
                        if value
                            .CurrentIsReadOnly()
                            .is_ok_and(|read_only| read_only.as_bool())
                        {
                            return Err(Unread::NoAction(String::from(
                                "the element's text cannot be changed",
                            )));
                        }
                        value.SetValue(&BSTR::from(text)).map_err(acting)
                    }
                    Act::Press => press(element),
                    Act::DoubleClick => self.double_click(element),
                }
            }
        }

        fn double_click(&self, element: &IUIAutomationElement) -> Result<(), Unread> {
            double_click_at(self.window, self.shown_at(element)?)
        }

        fn shown_at(&self, element: &IUIAutomationElement) -> Result<POINT, Unread> {
            // ast-grep-ignore
            // SAFETY: `self.window` is the window this reader opened, and every element and walker below is live and used only here.
            unsafe {
                if IsIconic(self.window).as_bool() {
                    let _ = ShowWindow(self.window, SW_RESTORE);
                }
                let rect = element.CurrentBoundingRectangle().map_err(acting)?;
                if rect.right <= rect.left || rect.bottom <= rect.top {
                    return Err(Unread::NoAction(String::from(
                        "the element does not show on screen, so it cannot be double-clicked",
                    )));
                }
                let point = POINT {
                    x: rect.left + (rect.right - rect.left) / 2,
                    y: rect.top + (rect.bottom - rect.top) / 2,
                };
                let walker = self.automation.RawViewWalker().map_err(failed)?;
                if GetAncestor(WindowFromPoint(point), GA_ROOT) != self.window {
                    return self.inside_ancestors(&walker, element, point);
                }
                let mut shown = self.automation.ElementFromPoint(point).ok();
                for _ in 0..SHOWN_DEPTH {
                    let Some(at) = shown else {
                        break;
                    };
                    if self
                        .automation
                        .CompareElements(element, &at)
                        .map_err(failed)?
                        .as_bool()
                    {
                        return Ok(point);
                    }
                    shown = walker.GetParentElement(&at).ok();
                }
            }
            Err(Unread::NoAction(String::from(COVERED)))
        }

        fn inside_ancestors(
            &self,
            walker: &IUIAutomationTreeWalker,
            element: &IUIAutomationElement,
            point: POINT,
        ) -> Result<POINT, Unread> {
            // ast-grep-ignore
            // SAFETY: `element`, each ancestor and the walker are live and used only here.
            unsafe {
                if element.CurrentIsOffscreen().map_err(acting)?.as_bool() {
                    return Err(Unread::NoAction(String::from(COVERED)));
                }
                let mut at = walker.GetParentElement(element).ok();
                for _ in 0..SHOWN_DEPTH {
                    let Some(ancestor) = at else {
                        break;
                    };
                    let rect = ancestor.CurrentBoundingRectangle().map_err(acting)?;
                    let sized = rect.right > rect.left && rect.bottom > rect.top;
                    let inside = point.x >= rect.left
                        && point.x < rect.right
                        && point.y >= rect.top
                        && point.y < rect.bottom;
                    if sized && !inside {
                        return Err(Unread::NoAction(String::from(COVERED)));
                    }
                    if ancestor.CurrentNativeWindowHandle().map_err(acting)? == self.window {
                        return Ok(point);
                    }
                    at = walker.GetParentElement(&ancestor).ok();
                }
            }
            Err(Unread::NoAction(String::from(COVERED)))
        }

        pub(super) fn children(
            &self,
            element: &IUIAutomationElement,
            most: usize,
        ) -> Result<Vec<IUIAutomationElement>, Unread> {
            let mut found = Vec::new();
            if most == 0 {
                return Ok(found);
            }
            // ast-grep-ignore
            // SAFETY: `element` and each child are live elements, and the walker and cache are this reader's own.
            unsafe {
                let mut next = answered(
                    self.walker
                        .GetFirstChildElementBuildCache(element, &self.cache),
                )?;
                while let Some(child) = next {
                    next = if found.len() + 1 < most {
                        answered(
                            self.walker
                                .GetNextSiblingElementBuildCache(&child, &self.cache),
                        )?
                    } else {
                        None
                    };
                    found.push(child);
                }
            }
            Ok(found)
        }
    }

    fn answered<T>(asked: windows::core::Result<T>) -> Result<Option<T>, Unread> {
        match asked {
            Ok(found) => Ok(Some(found)),
            Err(error) if timed_out(&error) => Err(Unread::Busy),
            Err(_) => Ok(None),
        }
    }

    fn value(
        element: &IUIAutomationElement,
        kind: i32,
        keep: Ends,
    ) -> Result<Option<Text>, Unread> {
        if (kind == UIA_DocumentControlTypeId.0 || kind == UIA_EditControlTypeId.0)
            && let Some(text) = document(element, keep)?
        {
            return Ok(Some(text));
        }
        // ast-grep-ignore
        // SAFETY: `element` is a live element built with a cache that holds its value pattern.
        let value = answered(unsafe {
            element
                .GetCachedPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .and_then(|pattern| pattern.CurrentValue())
        })?;
        Ok(value
            .map(|value| value.to_string())
            .filter(|value| !value.is_empty())
            .map(|value| keep.of(&value)))
    }

    fn document(element: &IUIAutomationElement, keep: Ends) -> Result<Option<Text>, Unread> {
        let both = keep.head + keep.tail;
        let (Ok(asked), Ok(tail)) = (i32::try_from(both + 1), i32::try_from(keep.tail)) else {
            return Ok(None);
        };
        // ast-grep-ignore
        // SAFETY: `element` is a live element built with a cache that holds its text pattern, and each range is one it gave.
        unsafe {
            let Some(range) = answered(
                element
                    .GetCachedPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                    .and_then(|pattern| pattern.DocumentRange()),
            )?
            else {
                return Ok(None);
            };
            let Some(start) = answered(range.GetText(asked))? else {
                return Ok(None);
            };
            if start.is_empty() {
                return Ok(None);
            }
            if start.len() <= both {
                return Ok(Some(Text::Whole(start.to_string())));
            }
            let Some(end) = answered(range.Clone())? else {
                return Ok(None);
            };
            let tail = answered(
                end.MoveEndpointByRange(
                    TextPatternRangeEndpoint_Start,
                    &range,
                    TextPatternRangeEndpoint_End,
                )
                .and_then(|()| {
                    end.MoveEndpointByUnit(
                        TextPatternRangeEndpoint_Start,
                        TextUnit_Character,
                        -tail,
                    )
                })
                .and_then(|_| end.GetText(tail)),
            )?
            .map(|tail| tail.to_string())
            .unwrap_or_default();
            Ok(Some(Text::Ends {
                head: start.to_string().chars().take(keep.head).collect(),
                cut: None,
                tail,
            }))
        }
    }
}

#[cfg(target_os = "macos")]
mod macos_desktop {
    use std::path::PathBuf;
    use std::ptr::NonNull;
    use std::sync::mpsc;
    use std::sync::mpsc::Sender;
    use std::time::Duration;

    use block2::RcBlock;
    use objc2::AllocAnyThread as _;
    use objc2::rc::Retained;

    use objc2_app_kit::NSApplicationActivationPolicy;
    use objc2_app_kit::NSRunningApplication;
    use objc2_app_kit::NSWorkspace;
    use objc2_application_services::AXError;
    use objc2_application_services::AXIsProcessTrusted;
    use objc2_application_services::AXIsProcessTrustedWithOptions;
    use objc2_application_services::AXUIElement;
    use objc2_application_services::AXValue;
    use objc2_application_services::AXValueType;
    use objc2_application_services::kAXTrustedCheckOptionPrompt;
    use objc2_core_foundation::CFArray;
    use objc2_core_foundation::CFBoolean;
    use objc2_core_foundation::CFDictionary;
    use objc2_core_foundation::CFIndex;
    use objc2_core_foundation::CFNumber;
    use objc2_core_foundation::CFRange;
    use objc2_core_foundation::CFRetained;
    use objc2_core_foundation::CFString;
    use objc2_core_foundation::CFType;
    use objc2_core_foundation::CGPoint;
    use objc2_core_foundation::CGRect;
    use objc2_core_foundation::CGSize;
    use objc2_core_graphics::CGBitmapContextCreate;
    use objc2_core_graphics::CGColorSpace;
    use objc2_core_graphics::CGContext;
    use objc2_core_graphics::CGEvent;
    use objc2_core_graphics::CGEventField;
    use objc2_core_graphics::CGEventTapLocation;
    use objc2_core_graphics::CGEventType;
    use objc2_core_graphics::CGImage;
    use objc2_core_graphics::CGImageAlphaInfo;
    use objc2_core_graphics::CGMouseButton;
    use objc2_core_graphics::CGPreflightScreenCaptureAccess;
    use objc2_core_graphics::CGRequestScreenCaptureAccess;
    use objc2_core_graphics::CGWarpMouseCursorPosition;
    use objc2_foundation::NSError;
    use objc2_screen_capture_kit::SCContentFilter;
    use objc2_screen_capture_kit::SCScreenshotManager;
    use objc2_screen_capture_kit::SCShareableContent;
    use objc2_screen_capture_kit::SCStreamConfiguration;
    use objc2_screen_capture_kit::SCWindow;

    use super::Act;
    use super::ElementInfo;
    use super::Ends;
    use super::FoundWindow;
    use super::Kind;
    use super::Pixels;
    use super::Text;
    use super::Unread;

    const CALL_TIMEOUT_SECONDS: f32 = 1.0;
    const CAPTURE_WAIT: Duration = Duration::from_secs(10);
    const SECURE_FIELD: &str = "AXSecureTextField";
    const MENU_ITEMS: [&str; 2] = ["AXMenuItem", "AXMenuBarItem"];
    const SHOWN_DEPTH: usize = 64;
    const RAISED: Duration = Duration::from_millis(250);
    const COVERED: &str = "another window or element covers it on screen, so it cannot be \
                           double-clicked; the owner can bring its window to the front";

    unsafe extern "C-unwind" {
        fn _AXUIElementGetWindow(element: &AXUIElement, window: *mut u32) -> AXError;
    }

    type Ax = CFRetained<AXUIElement>;

    fn trusted(ask: bool) -> bool {
        if !ask {
            // ast-grep-ignore
            // SAFETY: AXIsProcessTrusted takes nothing and only answers.
            return unsafe { AXIsProcessTrusted() };
        }
        // ast-grep-ignore
        // SAFETY: kAXTrustedCheckOptionPrompt is a constant string HIServices sets up before any code runs.
        let prompt: &CFString = unsafe { kAXTrustedCheckOptionPrompt };
        let options =
            CFDictionary::<CFString, CFBoolean>::from_slices(&[prompt], &[CFBoolean::new(true)]);
        // ast-grep-ignore
        // SAFETY: `options` is a live dictionary of the one key the call reads.
        unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) }
    }

    fn attribute(element: &AXUIElement, name: &str) -> Result<Option<CFRetained<CFType>>, Unread> {
        let name = CFString::from_str(name);
        let mut value: *const CFType = std::ptr::null();
        // ast-grep-ignore
        // SAFETY: `value` is a live pointer the call fills with a value it retained for us, or leaves null.
        let error = unsafe { element.copy_attribute_value(&name, NonNull::from(&mut value)) };
        match error {
            // ast-grep-ignore
            // SAFETY: on success the value is a CF object whose one retain is ours.
            AXError::Success => {
                Ok(NonNull::new(value.cast_mut())
                    .map(|value| unsafe { CFRetained::from_raw(value) }))
            }
            AXError::CannotComplete => Err(Unread::Busy),
            AXError::InvalidUIElement => Err(Unread::Gone),
            _ => Ok(None),
        }
    }

    fn ranged(
        element: &AXUIElement,
        location: usize,
        length: usize,
    ) -> Result<Option<String>, Unread> {
        let (Ok(location), Ok(length)) = (CFIndex::try_from(location), CFIndex::try_from(length))
        else {
            return Ok(None);
        };
        let range = CFRange { location, length };
        // ast-grep-ignore
        // SAFETY: the pointer is to a live CFRange, the type the call is told it reads.
        let Some(range) =
            (unsafe { AXValue::new(AXValueType::CFRange, NonNull::from(&range).cast()) })
        else {
            return Ok(None);
        };
        let name = CFString::from_str("AXStringForRange");
        let mut value: *const CFType = std::ptr::null();
        // ast-grep-ignore
        // SAFETY: `value` is a live pointer the call fills with a value it retained for us, or leaves null.
        let error = unsafe {
            element.copy_parameterized_attribute_value(&name, &range, NonNull::from(&mut value))
        };
        match error {
            AXError::Success => {}
            AXError::CannotComplete => return Err(Unread::Busy),
            AXError::InvalidUIElement => return Err(Unread::Gone),
            _ => return Ok(None),
        }
        // ast-grep-ignore
        // SAFETY: on success the value is a CF object whose one retain is ours.
        Ok(NonNull::new(value.cast_mut())
            .map(|value| unsafe { CFRetained::from_raw(value) })
            .and_then(|value| value.downcast::<CFString>().ok())
            .map(|text| text.to_string()))
    }

    fn text(element: &AXUIElement, name: &str) -> Result<Option<String>, Unread> {
        Ok(attribute(element, name)?
            .and_then(|value| value.downcast::<CFString>().ok())
            .map(|text| text.to_string()))
    }

    fn flag(element: &AXUIElement, name: &str) -> Result<Option<bool>, Unread> {
        Ok(attribute(element, name)?
            .and_then(|value| value.downcast::<CFBoolean>().ok())
            .map(|flag| flag.as_bool()))
    }

    fn elements(element: &AXUIElement, name: &str) -> Result<Vec<Ax>, Unread> {
        Ok(attribute(element, name)?
            .and_then(|value| value.downcast::<CFArray>().ok())
            .map(listed)
            .unwrap_or_default())
    }

    fn running(pid: i32) -> bool {
        NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
            .is_some_and(|app| !app.isTerminated())
    }

    fn children(element: &AXUIElement, most: usize) -> Result<Vec<Ax>, Unread> {
        if most == 0 {
            return Ok(Vec::new());
        }
        let name = CFString::from_str("AXChildren");
        let mut array: *const CFArray = std::ptr::null();
        // ast-grep-ignore
        // SAFETY: `array` is a live pointer the call fills with an array it retained for us, or leaves null.
        let error = unsafe {
            element.copy_attribute_values(
                &name,
                0,
                CFIndex::try_from(most).unwrap_or(CFIndex::MAX),
                NonNull::from(&mut array),
            )
        };
        match error {
            AXError::Success => {}
            AXError::CannotComplete => return Err(Unread::Busy),
            _ => return Ok(Vec::new()),
        }
        // ast-grep-ignore
        // SAFETY: on success the array is a CF object whose one retain is ours.
        Ok(NonNull::new(array.cast_mut())
            .map(|array| listed(unsafe { CFRetained::from_raw(array) }))
            .unwrap_or_default())
    }

    fn listed(array: CFRetained<CFArray>) -> Vec<Ax> {
        // ast-grep-ignore
        // SAFETY: the arrays the Accessibility API gives hold only CF objects.
        let array = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(array) };
        array
            .iter()
            .filter_map(|item| item.downcast::<AXUIElement>().ok())
            .collect()
    }

    fn number(window: &AXUIElement) -> Option<u32> {
        let mut number = 0u32;
        // ast-grep-ignore
        // SAFETY: `window` is a live element and `number` a live u32 the call fills.
        let error = unsafe { _AXUIElementGetWindow(window, &raw mut number) };
        (error == AXError::Success).then_some(number)
    }

    fn app_element(pid: i32) -> Ax {
        // ast-grep-ignore
        // SAFETY: any process id makes an element; one with no app answers no attribute.
        unsafe { AXUIElement::new_application(pid) }
    }

    fn hold_every_call() {
        // ast-grep-ignore
        // SAFETY: AXUIElementCreateSystemWide takes nothing and gives a new element.
        let everything = unsafe { AXUIElement::new_system_wide() };
        // ast-grep-ignore
        // SAFETY: `everything` is a live element and the timeout a plain number of seconds.
        let _ = unsafe { everything.set_messaging_timeout(CALL_TIMEOUT_SECONDS) };
    }

    pub(super) fn windows() -> Result<Vec<FoundWindow>, Unread> {
        if !trusted(true) {
            return Err(Unread::NotAllowed);
        }
        hold_every_call();
        let mut found = Vec::new();
        for app in NSWorkspace::sharedWorkspace()
            .runningApplications()
            .to_vec()
        {
            if app.activationPolicy() == NSApplicationActivationPolicy::Prohibited {
                continue;
            }
            let pid = app.processIdentifier();
            let Ok(id) = u32::try_from(pid) else {
                continue;
            };
            let name = app
                .localizedName()
                .map(|name| name.to_string())
                .unwrap_or_default();
            let bundle = app.bundleIdentifier().map(|bundle| bundle.to_string());
            let executable = app
                .executableURL()
                .and_then(|url| url.path())
                .map(|path| PathBuf::from(path.to_string()));
            let active = app.isActive();
            let element = app_element(pid);
            for window in elements(&element, "AXWindows").unwrap_or_default() {
                let Some(number) = number(&window) else {
                    continue;
                };
                found.push(FoundWindow {
                    id: format!("{id}:{number}"),
                    pid: id,
                    app: name.clone(),
                    title: text(&window, "AXTitle").ok().flatten().unwrap_or_default(),
                    focused: active && flag(&window, "AXMain").ok().flatten().unwrap_or(false),
                    executable: executable.clone(),
                    bundle: bundle.clone(),
                });
            }
        }
        Ok(found)
    }

    pub(super) fn capture(id: &str) -> Result<Pixels, Unread> {
        let (_, number) = id.split_once(':').ok_or(Unread::Gone)?;
        let number: u32 = number.parse().map_err(|_| Unread::Gone)?;
        if !objc2::available!(macos = 14.0) {
            return Err(Unread::NoCapture);
        }
        if !CGPreflightScreenCaptureAccess() {
            CGRequestScreenCaptureAccess();
            return Err(Unread::ScreenNotAllowed);
        }
        let (sender, answer) = mpsc::channel();
        let listed = RcBlock::new(
            move |content: *mut SCShareableContent, error: *mut NSError| {
                // ast-grep-ignore
                // SAFETY: ScreenCaptureKit hands either a live content object or null, alive for this call.
                let Some(content) = (unsafe { content.as_ref() }) else {
                    let _ = sender.send(Err(failed_with("macOS did not list its windows", error)));
                    return;
                };
                match numbered(content, number) {
                    Some(window) => shoot(&window, sender.clone()),
                    None => {
                        let _ = sender.send(Err(Unread::Gone));
                    }
                }
            },
        );
        // ast-grep-ignore
        // SAFETY: the block is a live completion handler that ScreenCaptureKit copies before returning.
        unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&listed) };
        answer.recv_timeout(CAPTURE_WAIT).unwrap_or_else(|_| {
            Err(Unread::Failed(String::from(
                "macOS did not hand over the window's picture in time",
            )))
        })
    }

    fn numbered(content: &SCShareableContent, number: u32) -> Option<Retained<SCWindow>> {
        // ast-grep-ignore
        // SAFETY: the content object is alive, and its window list is an array of SCWindow.
        let windows = unsafe { content.windows() };
        (0..windows.count())
            .map(|index| windows.objectAtIndex(index))
            // ast-grep-ignore
            // SAFETY: each window of the list is a live SCWindow.
            .find(|window| unsafe { window.windowID() } == number)
    }

    fn shoot(window: &SCWindow, sender: Sender<Result<Pixels, Unread>>) {
        // ast-grep-ignore
        // SAFETY: the filter is made from a freshly allocated object and a live window.
        let filter = unsafe {
            SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), window)
        };
        // ast-grep-ignore
        // SAFETY: the filter is alive; contentRect is a plain property, there from macOS 14, checked before.
        let size = unsafe { filter.contentRect() }.size;
        let held = super::held(
            size.width.round().max(0.0) as u64,
            size.height.round().max(0.0) as u64,
        );
        let (width, height) = match held {
            Ok(held) => held,
            Err(why) => {
                let _ = sender.send(Err(why));
                return;
            }
        };
        // ast-grep-ignore
        // SAFETY: a new configuration is set up here before it is handed over, and nothing else holds it.
        let configuration = unsafe {
            let configuration = SCStreamConfiguration::new();
            configuration.setWidth(width as usize);
            configuration.setHeight(height as usize);
            configuration.setShowsCursor(false);
            configuration.setIgnoreShadowsSingleWindow(true);
            configuration
        };
        let taken = RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
            // ast-grep-ignore
            // SAFETY: ScreenCaptureKit hands either a live image or null, alive for this call.
            let picture = match unsafe { image.as_ref() } {
                Some(image) => drawn(image),
                None => Err(failed_with(
                    "macOS did not take the window's picture",
                    error,
                )),
            };
            let _ = sender.send(picture);
        });
        // ast-grep-ignore
        // SAFETY: the filter, configuration and block are alive, and ScreenCaptureKit copies the block before returning.
        unsafe {
            SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                &filter,
                &configuration,
                Some(&taken),
            );
        }
    }

    fn failed_with(what: &str, error: *mut NSError) -> Unread {
        // ast-grep-ignore
        // SAFETY: ScreenCaptureKit hands either a live error or null, alive for the call that reads it.
        match unsafe { error.as_ref() } {
            Some(error) => Unread::Failed(format!("{what}: {}", error.localizedDescription())),
            None => Unread::Failed(String::from(what)),
        }
    }

    fn drawn(image: &CGImage) -> Result<Pixels, Unread> {
        let (width, height) = super::held(
            CGImage::width(Some(image)) as u64,
            CGImage::height(Some(image)) as u64,
        )?;
        let (across, down) = (width as usize, height as usize);
        let mut rgba = vec![0u8; across * down * 4];
        let space = CGColorSpace::new_device_rgb()
            .ok_or_else(|| Unread::Failed(String::from("no RGB color space")))?;
        // ast-grep-ignore
        // SAFETY: `rgba` holds `down` rows of `across` four-byte pixels and outlives the context, which is dropped below before `rgba` is read.
        let context = unsafe {
            CGBitmapContextCreate(
                rgba.as_mut_ptr().cast(),
                across,
                down,
                8,
                across * 4,
                Some(&space),
                CGImageAlphaInfo::PremultipliedLast.0,
            )
        }
        .ok_or_else(|| Unread::Failed(String::from("no bitmap to draw the window into")))?;
        CGContext::draw_image(
            Some(&context),
            CGRect::new(CGPoint::ZERO, CGSize::new(across as f64, down as f64)),
            Some(image),
        );
        drop(context);
        Ok(Pixels {
            width,
            height,
            rgba,
        })
    }

    #[derive(Debug)]
    pub(super) struct Reader;

    impl Reader {
        pub(super) fn open(id: &str) -> Result<(Self, Ax), Unread> {
            if !trusted(false) {
                return Err(Unread::NotAllowed);
            }
            let (pid, number) = id.split_once(':').ok_or(Unread::Gone)?;
            let pid: i32 = pid.parse().map_err(|_| Unread::Gone)?;
            let number: u32 = number.parse().map_err(|_| Unread::Gone)?;
            hold_every_call();
            let app = app_element(pid);
            let manual = CFString::from_str("AXManualAccessibility");
            // ast-grep-ignore
            // SAFETY: `app` is a live element, and the value a CF boolean, as the attribute takes.
            let _ = unsafe { app.set_attribute_value(&manual, CFBoolean::new(true)) };
            let windows = elements(&app, "AXWindows").map_err(|unread| {
                if unread == Unread::Busy && !running(pid) {
                    Unread::Gone
                } else {
                    unread
                }
            })?;
            windows
                .into_iter()
                .find(|window| self::number(window) == Some(number))
                .map(|window| (Self, window))
                .ok_or(Unread::Gone)
        }

        pub(super) fn info(
            &self,
            element: &AXUIElement,
            keep: Ends,
        ) -> Result<ElementInfo, Unread> {
            let role = text(element, "AXRole")?.ok_or(Unread::Gone)?;
            let subrole = text(element, "AXSubrole")?;
            let secret = subrole.as_deref() == Some(SECURE_FIELD);
            let name = match text(element, "AXTitle")?.filter(|title| !title.is_empty()) {
                Some(title) => title,
                None => text(element, "AXDescription")?.unwrap_or_default(),
            };
            let checked = if !secret && matches!(role.as_str(), "AXCheckBox" | "AXRadioButton") {
                attribute(element, "AXValue")?
                    .and_then(|value| value.downcast::<CFNumber>().ok())
                    .and_then(|value| value.as_i64())
                    .and_then(|value| match value {
                        0 => Some(false),
                        1 => Some(true),
                        _ => None,
                    })
            } else {
                None
            };
            let value = if secret || checked.is_some() {
                None
            } else {
                value(element, keep)?
            };
            let expanded = match flag(element, "AXExpanded")? {
                Some(expanded) => Some(expanded),
                None => flag(element, "AXDisclosing")?,
            };
            Ok(ElementInfo {
                kind: Kind::Ax { role, subrole },
                name,
                value,
                focused: flag(element, "AXFocused")?.unwrap_or(false),
                enabled: flag(element, "AXEnabled")?.unwrap_or(true),
                selected: flag(element, "AXSelected")?.unwrap_or(false),
                checked,
                expanded,
                secret,
            })
        }

        pub(super) fn children(
            &self,
            element: &AXUIElement,
            most: usize,
        ) -> Result<Vec<Ax>, Unread> {
            children(element, most)
        }

        pub(super) fn act(&self, element: &AXUIElement, act: Act<'_>) -> Result<(), Unread> {
            let _ = perform(element, "AXScrollToVisible");
            match act {
                Act::Press => {
                    let menu_item = text(element, "AXRole")
                        .ok()
                        .flatten()
                        .is_some_and(|role| MENU_ITEMS.contains(&role.as_str()));
                    let presses: &[&str] = if menu_item {
                        &["AXPress", "AXPick"]
                    } else {
                        &["AXPress"]
                    };
                    for action in presses {
                        match perform(element, action) {
                            AXError::Success => return Ok(()),
                            AXError::ActionUnsupported => {}
                            AXError::CannotComplete => return Err(Unread::Unanswered),
                            error => return Err(refused("press", error)),
                        }
                    }
                    Err(Unread::NoAction(String::from(
                        "the element cannot be pressed",
                    )))
                }
                Act::SetText(text) => {
                    if !settable(element, "AXValue") {
                        return Err(Unread::NoAction(String::from(
                            "the element's text cannot be changed",
                        )));
                    }
                    set(element, "AXValue", &CFString::from_str(text))
                        .map_err(|error| refused("set the text of", error))
                }
                Act::Focus => set(element, "AXFocused", CFBoolean::new(true))
                    .map_err(|error| refused("focus", error)),
                Act::DoubleClick => match perform(element, "AXOpen") {
                    AXError::Success => Ok(()),
                    AXError::CannotComplete => Err(Unread::Unanswered),
                    _ => click_twice(shown_at(element)?),
                },
            }
        }
    }

    fn shown_at(element: &AXUIElement) -> Result<CGPoint, Unread> {
        let mut pid: i32 = 0;
        // ast-grep-ignore
        // SAFETY: `pid` is a live number the call fills.
        if unsafe { element.pid(NonNull::from(&mut pid)) } != AXError::Success {
            return Err(Unread::Gone);
        }
        let _ = set(&app_element(pid), "AXFrontmost", CFBoolean::new(true));
        if let Some(window) =
            attribute(element, "AXWindow")?.and_then(|window| window.downcast::<AXUIElement>().ok())
        {
            let _ = set(&window, "AXMain", CFBoolean::new(true));
            let _ = perform(&window, "AXRaise");
        }
        std::thread::sleep(RAISED);
        let (Some(origin), Some(size)) = (
            ax_value::<CGPoint>(element, "AXPosition", AXValueType::CGPoint)?,
            ax_value::<CGSize>(element, "AXSize", AXValueType::CGSize)?,
        ) else {
            return Err(Unread::NoAction(String::from(
                "the element does not tell where it shows, so it cannot be double-clicked",
            )));
        };
        if size.width < 1.0 || size.height < 1.0 {
            return Err(Unread::NoAction(String::from(
                "the element does not show on screen, so it cannot be double-clicked",
            )));
        }
        let point = CGPoint {
            x: origin.x + size.width / 2.0,
            y: origin.y + size.height / 2.0,
        };
        // ast-grep-ignore
        // SAFETY: the system-wide element is made here and lives through the call below.
        let system = unsafe { AXUIElement::new_system_wide() };
        let mut found: *const AXUIElement = std::ptr::null();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "screen points fit a float, as the call takes them"
        )]
        // ast-grep-ignore
        // SAFETY: `found` is a live pointer the call fills with an element it retained for us, or leaves null.
        let error = unsafe {
            system.copy_element_at_position(
                point.x as f32,
                point.y as f32,
                NonNull::from(&mut found),
            )
        };
        if error == AXError::CannotComplete {
            return Err(Unread::Busy);
        }
        // ast-grep-ignore
        // SAFETY: on success the element is one whose one retain is ours.
        let mut shown = NonNull::new(found.cast_mut())
            .filter(|_| error == AXError::Success)
            .map(|found| unsafe { CFRetained::from_raw(found) });
        for _ in 0..SHOWN_DEPTH {
            let Some(at) = shown else {
                break;
            };
            if *at == *element {
                return Ok(point);
            }
            shown = attribute(&at, "AXParent")?
                .and_then(|parent| parent.downcast::<AXUIElement>().ok());
        }
        Err(Unread::NoAction(String::from(COVERED)))
    }

    fn ax_value<T: Default>(
        element: &AXUIElement,
        name: &str,
        kind: AXValueType,
    ) -> Result<Option<T>, Unread> {
        let Some(value) =
            attribute(element, name)?.and_then(|value| value.downcast::<AXValue>().ok())
        else {
            return Ok(None);
        };
        let mut read = T::default();
        // ast-grep-ignore
        // SAFETY: `read` is a live value of the type `kind` names, which the call fills.
        let filled = unsafe { value.value(kind, NonNull::from(&mut read).cast()) };
        Ok(filled.then_some(read))
    }

    fn click_twice(point: CGPoint) -> Result<(), Unread> {
        let before = CGEvent::new(None).map(|event| CGEvent::location(Some(&event)));
        for click in [1, 2] {
            for kind in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
                let event = CGEvent::new_mouse_event(None, kind, point, CGMouseButton::Left)
                    .ok_or_else(|| Unread::Failed(String::from("macOS made no click")))?;
                CGEvent::set_integer_value_field(
                    Some(&event),
                    CGEventField::MouseEventClickState,
                    click,
                );
                CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
            }
        }
        if let Some(before) = before {
            let _ = CGWarpMouseCursorPosition(before);
        }
        Ok(())
    }

    fn perform(element: &AXUIElement, action: &str) -> AXError {
        let action = CFString::from_str(action);
        // ast-grep-ignore
        // SAFETY: `element` is a live element and `action` a live string naming an action.
        unsafe { element.perform_action(&action) }
    }

    fn settable(element: &AXUIElement, name: &str) -> bool {
        let name = CFString::from_str(name);
        let mut settable: u8 = 0;
        // ast-grep-ignore
        // SAFETY: `settable` is a live byte the call fills.
        let error = unsafe { element.is_attribute_settable(&name, NonNull::from(&mut settable)) };
        error == AXError::Success && settable != 0
    }

    fn set(element: &AXUIElement, name: &str, value: &CFType) -> Result<(), AXError> {
        let name = CFString::from_str(name);
        // ast-grep-ignore
        // SAFETY: `element` is a live element, and `value` a live CF object of the kind the attribute takes.
        match unsafe { element.set_attribute_value(&name, value) } {
            AXError::Success => Ok(()),
            error => Err(error),
        }
    }

    fn refused(what: &str, error: AXError) -> Unread {
        match error {
            AXError::AttributeUnsupported
            | AXError::ActionUnsupported
            | AXError::IllegalArgument => {
                Unread::NoAction(format!("the app does not let dotori {what} this element"))
            }
            AXError::InvalidUIElement => Unread::Failed(String::from(
                "the element went away before dotori could act on it",
            )),
            AXError::CannotComplete => Unread::Unanswered,
            error => Unread::Failed(format!(
                "macOS refused to {what} this element ({})",
                error.0
            )),
        }
    }

    fn value(element: &AXUIElement, keep: Ends) -> Result<Option<Text>, Unread> {
        let count = attribute(element, "AXNumberOfCharacters")?
            .and_then(|count| count.downcast::<CFNumber>().ok())
            .and_then(|count| count.as_i64())
            .and_then(|count| usize::try_from(count).ok());
        if let Some(count) = count
            && count > keep.head + keep.tail
        {
            let Some(head) = ranged(element, 0, keep.head)? else {
                return Ok(None);
            };
            return Ok(Some(Text::Ends {
                head,
                cut: Some(count - keep.head - keep.tail),
                tail: ranged(element, count - keep.tail, keep.tail)?.unwrap_or_default(),
            }));
        }
        Ok(text(element, "AXValue")?
            .filter(|value| !value.is_empty())
            .map(|value| keep.of(&value)))
    }
}
