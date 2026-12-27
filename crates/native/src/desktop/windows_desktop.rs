use std::os::windows::ffi::OsStrExt as _;
use std::path::PathBuf;
use std::sync::Once;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Foundation::ERROR_TIMEOUT;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Foundation::POINT;
use windows::Win32::Foundation::RECT;
use windows::Win32::Foundation::RPC_E_CALL_REJECTED;
use windows::Win32::Foundation::RPC_E_SERVERCALL_RETRYLATER;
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
use windows::Win32::Graphics::Gdi::SelectObject;
use windows::Win32::Security::GetSidSubAuthority;
use windows::Win32::Security::GetSidSubAuthorityCount;
use windows::Win32::Security::GetTokenInformation;
use windows::Win32::Security::TOKEN_MANDATORY_LABEL;
use windows::Win32::Security::TOKEN_QUERY;
use windows::Win32::Security::TokenIntegrityLevel;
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
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::System::Threading::OpenProcess;
use windows::Win32::System::Threading::OpenProcessToken;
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
use windows::Win32::UI::Accessibility::UIA_CustomControlTypeId;
use windows::Win32::UI::Accessibility::UIA_DataItemControlTypeId;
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
use windows::Win32::UI::Accessibility::UIA_ListItemControlTypeId;
use windows::Win32::UI::Accessibility::UIA_NamePropertyId;
use windows::Win32::UI::Accessibility::UIA_PaneControlTypeId;
use windows::Win32::UI::Accessibility::UIA_ScrollItemPatternId;
use windows::Win32::UI::Accessibility::UIA_SelectionItemIsSelectedPropertyId;
use windows::Win32::UI::Accessibility::UIA_SelectionItemPatternId;
use windows::Win32::UI::Accessibility::UIA_TextPatternId;
use windows::Win32::UI::Accessibility::UIA_TogglePatternId;
use windows::Win32::UI::Accessibility::UIA_ToggleToggleStatePropertyId;
use windows::Win32::UI::Accessibility::UIA_TreeItemControlTypeId;
use windows::Win32::UI::Accessibility::UIA_ValuePatternId;
use windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
use windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::Input::KeyboardAndMouse::INPUT;
use windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0;
use windows::Win32::UI::Input::KeyboardAndMouse::INPUT_KEYBOARD;
use windows::Win32::UI::Input::KeyboardAndMouse::INPUT_MOUSE;
use windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS;
use windows::Win32::UI::Input::KeyboardAndMouse::KEYBDINPUT;
use windows::Win32::UI::Input::KeyboardAndMouse::KEYEVENTF_EXTENDEDKEY;
use windows::Win32::UI::Input::KeyboardAndMouse::KEYEVENTF_KEYUP;
use windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS;
use windows::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_ABSOLUTE;
use windows::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_LEFTDOWN;
use windows::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_LEFTUP;
use windows::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_MOVE;
use windows::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_VIRTUALDESK;
use windows::Win32::UI::Input::KeyboardAndMouse::MOUSEINPUT;
use windows::Win32::UI::Input::KeyboardAndMouse::SendInput;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;
use windows::Win32::UI::WindowsAndMessaging::BringWindowToTop;
use windows::Win32::UI::WindowsAndMessaging::EnumWindows;
use windows::Win32::UI::WindowsAndMessaging::GA_ROOT;
use windows::Win32::UI::WindowsAndMessaging::GW_OWNER;
use windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE;
use windows::Win32::UI::WindowsAndMessaging::GetAncestor;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics;
use windows::Win32::UI::WindowsAndMessaging::GetWindow;
use windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
use windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST;
use windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST;
use windows::Win32::UI::WindowsAndMessaging::IsHungAppWindow;
use windows::Win32::UI::WindowsAndMessaging::IsIconic;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;
use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
use windows::Win32::UI::WindowsAndMessaging::SM_CXVIRTUALSCREEN;
use windows::Win32::UI::WindowsAndMessaging::SM_CYVIRTUALSCREEN;
use windows::Win32::UI::WindowsAndMessaging::SM_XVIRTUALSCREEN;
use windows::Win32::UI::WindowsAndMessaging::SM_YVIRTUALSCREEN;
use windows::Win32::UI::WindowsAndMessaging::SW_RESTORE;
use windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE;
use windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE;
use windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE;
use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
use windows::Win32::UI::WindowsAndMessaging::SetWindowPos;
use windows::Win32::UI::WindowsAndMessaging::ShowWindow;
use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW;
use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST;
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
use super::Frame;
use super::Key;
use super::Kind;
use super::Pixels;
use super::Text;
use super::Unread;

const CALL_TIMEOUT_MS: u32 = 2000;
const SHOWN_DEPTH: usize = 64;
const COVERED: &str =
    "another window or another part of its window covers it, so it cannot be clicked";
const MSAA_PROXY: &str = "MSAA Proxy";
const ABSOLUTE_SPAN: i64 = 65_535;
const KEY_LOOKS: usize = 20;
const KEY_LOOK_EVERY: std::time::Duration = std::time::Duration::from_millis(25);
const RAISE_LOOKS: usize = 10;
const RAISE_LOOK_EVERY: std::time::Duration = std::time::Duration::from_millis(25);
const PW_RENDERFULLCONTENT: u32 = 2;
const TITLE: usize = 512;

fn failed(error: windows::core::Error) -> Unread {
    Unread::Failed(error.message())
}

fn timed_out(error: &windows::core::Error) -> bool {
    error.code().0.cast_unsigned() == UIA_E_TIMEOUT || error.code() == ERROR_TIMEOUT.to_hresult()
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

fn press(element: &IUIAutomationElement) -> Result<bool, Unread> {
    // ast-grep-ignore
    // SAFETY: `element` is a live element, and each pattern asked of it is used only here.
    unsafe {
        if let Some(pattern) = answered(
            element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId),
        )? {
            return pattern.Invoke().map(|()| true).map_err(acting);
        }
        if let Some(pattern) = answered(
            element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId),
        )? {
            return pattern.Toggle().map(|()| true).map_err(acting);
        }
        if let Some(pattern) = answered(
            element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                UIA_SelectionItemPatternId,
            ),
        )? {
            return pattern.Select().map(|()| true).map_err(acting);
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
            .map(|()| true)
            .map_err(acting);
        }
    }
    Ok(false)
}

fn default_action(element: &IUIAutomationElement) -> Result<bool, Unread> {
    // ast-grep-ignore
    // SAFETY: `element` is a live element, and the pattern asked of it is used only here.
    unsafe {
        match answered(
            element.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                UIA_LegacyIAccessiblePatternId,
            ),
        )? {
            Some(pattern) => pattern.DoDefaultAction().map(|()| true).map_err(acting),
            None => Ok(false),
        }
    }
}

fn served_by_app_object(element: &IUIAutomationElement) -> bool {
    // ast-grep-ignore
    // SAFETY: `element` is a live element, and the description it gives is a string it hands over.
    unsafe { element.CurrentProviderDescription() }
        .is_ok_and(|described| described.to_string().contains(MSAA_PROXY))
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
        let _ =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    });
}

const KEYS: std::ops::RangeInclusive<i32> = 0x01..=0xFE;
const GAMEPAD: std::ops::RangeInclusive<i32> = 0xC3..=0xDA;
const CANCEL: i32 = 0x03;

pub(super) fn held() -> bool {
    KEYS.filter(|key| *key != CANCEL && !GAMEPAD.contains(key))
        .any(|key| {
            // ast-grep-ignore
            // SAFETY: GetAsyncKeyState takes any key code and only reads whether it is down.
            let state = unsafe { GetAsyncKeyState(key) };
            state < 0
        })
}

const HIGH_INTEGRITY: u32 = 0x3000;

pub(super) fn runs_above(pid: u32) -> bool {
    match (integrity(Some(pid)), integrity(None)) {
        (Some(theirs), Some(ours)) => theirs > ours,
        (None, Some(ours)) => ours < HIGH_INTEGRITY,
        _ => false,
    }
}

fn integrity(pid: Option<u32>) -> Option<u32> {
    let process = match pid {
        // ast-grep-ignore
        // SAFETY: OpenProcess takes any id and gives a handle only to query, closed below.
        Some(pid) => unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?,
        // ast-grep-ignore
        // SAFETY: GetCurrentProcess names this process and needs no closing.
        None => unsafe { GetCurrentProcess() },
    };
    let mut token = HANDLE::default();
    // ast-grep-ignore
    // SAFETY: `process` is a live handle with the right to query, and `token` takes the handle made.
    let opened = unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) };
    if pid.is_some() {
        // ast-grep-ignore
        // SAFETY: `process` is the handle OpenProcess gave above, closed once here.
        let _ = unsafe { CloseHandle(process) };
    }
    opened.ok()?;
    let mut length = 0u32;
    // ast-grep-ignore
    // SAFETY: with no buffer the call only says how many bytes the label takes.
    let _ = unsafe { GetTokenInformation(token, TokenIntegrityLevel, None, 0, &raw mut length) };
    let mut buffer = vec![0u64; (length as usize).div_ceil(8)];
    // ast-grep-ignore
    // SAFETY: `buffer` holds at least `length` bytes, aligned for the label the call writes.
    let read = unsafe {
        GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            length,
            &raw mut length,
        )
    };
    let level = read.ok().and_then(|()| {
        // ast-grep-ignore
        // SAFETY: the call above wrote a TOKEN_MANDATORY_LABEL at the start of `buffer`.
        let sid = unsafe { (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid };
        // ast-grep-ignore
        // SAFETY: `sid` points into `buffer`, which lives until the end of this function.
        let count = unsafe { *GetSidSubAuthorityCount(sid) };
        let last = u32::from(count).checked_sub(1)?;
        // ast-grep-ignore
        // SAFETY: `last` is below the count of sub-authorities the SID holds.
        Some(unsafe { *GetSidSubAuthority(sid, last) })
    });
    // ast-grep-ignore
    // SAFETY: `token` is the handle OpenProcessToken gave above, closed once here.
    let _ = unsafe { CloseHandle(token) };
    level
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
        frame: framed(rect),
    })
}

fn framed(rect: RECT) -> Frame {
    Frame {
        x: rect.left,
        y: rect.top,
        width: u32::try_from(rect.right.saturating_sub(rect.left)).unwrap_or(0),
        height: u32::try_from(rect.bottom.saturating_sub(rect.top)).unwrap_or(0),
    }
}

fn shown(id: &str) -> Result<HWND, Unread> {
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
        return Err(Unread::NoAction(String::from(
            "the window is minimized, so nothing of it shows to click",
        )));
    }
    Ok(window)
}

pub(super) fn frame(id: &str) -> Result<Frame, Unread> {
    let window = shown(id)?;
    let mut rect = RECT::default();
    // ast-grep-ignore
    // SAFETY: `rect` is a live RECT the call fills.
    unsafe { GetWindowRect(window, &raw mut rect) }.map_err(failed)?;
    Ok(framed(rect))
}

pub(super) fn click_on(id: &str, x: i32, y: i32, times: usize) -> Result<(), Unread> {
    let window = shown(id)?;
    let point = POINT { x, y };
    raise_for_point(window, point);
    click_at(window, point, times)
}

fn settles(looks: usize, every: std::time::Duration, done: impl Fn() -> bool) -> bool {
    for _ in 0..looks {
        if done() {
            return true;
        }
        std::thread::sleep(every);
    }
    done()
}

fn shows_at(window: HWND, point: POINT) -> bool {
    // ast-grep-ignore
    // SAFETY: WindowFromPoint takes a plain POINT, and GetAncestor takes the handle it gave.
    unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) == window }
}

fn in_window(window: HWND, point: POINT) -> bool {
    let mut rect = RECT::default();
    // ast-grep-ignore
    // SAFETY: `rect` is a live RECT the call fills.
    unsafe { GetWindowRect(window, &raw mut rect) }.is_ok()
        && point.x >= rect.left
        && point.x < rect.right
        && point.y >= rect.top
        && point.y < rect.bottom
}

fn restore(window: HWND) {
    // ast-grep-ignore
    // SAFETY: IsIconic takes a live window handle and only answers.
    if !unsafe { IsIconic(window) }.as_bool() {
        return;
    }
    // ast-grep-ignore
    // SAFETY: ShowWindow takes a live window handle and a plain command.
    let _ = unsafe { ShowWindow(window, SW_RESTORE) };
    let _ = settles(RAISE_LOOKS, RAISE_LOOK_EVERY, || {
        // ast-grep-ignore
        // SAFETY: IsIconic takes a live window handle and only answers.
        !unsafe { IsIconic(window) }.as_bool()
    });
}

fn bring_foreground(window: HWND) -> bool {
    restore(window);
    // ast-grep-ignore
    // SAFETY: SetForegroundWindow and BringWindowToTop take a live window handle and return a status.
    unsafe {
        let front = SetForegroundWindow(window).as_bool();
        let _ = BringWindowToTop(window);
        front
    }
}

fn lift_above(window: HWND) {
    // ast-grep-ignore
    // SAFETY: every call takes `window` and plain flags, never resizing, moving or activating it.
    unsafe {
        if IsHungAppWindow(window).as_bool() {
            return;
        }
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        if style & (WS_EX_TOPMOST.0 as isize) != 0 {
            return;
        }
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        if SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags).is_ok() {
            let _ = SetWindowPos(window, Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
        }
    }
}

fn raise_for_point(window: HWND, point: POINT) {
    if shows_at(window, point) || !in_window(window, point) {
        return;
    }
    let asked = bring_foreground(window);
    if asked && settles(RAISE_LOOKS, RAISE_LOOK_EVERY, || shows_at(window, point)) {
        return;
    }
    if shows_at(window, point) {
        return;
    }
    lift_above(window);
    let _ = settles(RAISE_LOOKS, RAISE_LOOK_EVERY, || shows_at(window, point));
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

fn click_at(root: HWND, point: POINT, times: usize) -> Result<(), Unread> {
    if !shows_at(root, point) {
        return Err(Unread::NoAction(String::from(COVERED)));
    }
    // ast-grep-ignore
    // SAFETY: every call below takes plain values, and the inputs live through SendInput.
    unsafe {
        let screen = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        );
        let mut clicks = vec![pointer(point, screen, MOUSEEVENTF_MOVE)];
        for _ in 0..times {
            clicks.push(pointer(point, screen, MOUSEEVENTF_LEFTDOWN));
            clicks.push(pointer(point, screen, MOUSEEVENTF_LEFTUP));
        }
        let sent = send(&clicks);
        if sent == clicks.len() {
            Ok(())
        } else {
            Err(Unread::Failed(format!(
                "Windows took {sent} of {} pointer events",
                clicks.len()
            )))
        }
    }
}

fn virtual_key(key: Key) -> (VIRTUAL_KEY, bool) {
    let (code, extended) = match key {
        Key::Enter => (0x0D, false),
        Key::Tab => (0x09, false),
        Key::Escape => (0x1B, false),
        Key::Backspace => (0x08, false),
        Key::Delete => (0x2E, true),
        Key::Space => (0x20, false),
        Key::Up => (0x26, true),
        Key::Down => (0x28, true),
        Key::Left => (0x25, true),
        Key::Right => (0x27, true),
        Key::Home => (0x24, true),
        Key::End => (0x23, true),
        Key::PageUp => (0x21, true),
        Key::PageDown => (0x22, true),
    };
    (VIRTUAL_KEY(code), extended)
}

fn keystroke(code: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: code,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(inputs: &[INPUT]) -> usize {
    let size = i32::try_from(size_of::<INPUT>()).unwrap_or(i32::MAX);
    // ast-grep-ignore
    // SAFETY: `inputs` is a live slice of mouse or key inputs, each of the size given.
    unsafe { SendInput(inputs, size) as usize }
}

fn pointer(at: POINT, screen: (i32, i32, i32, i32), button: MOUSE_EVENT_FLAGS) -> INPUT {
    let (left, top, width, height) = screen;
    let along = |offset: i32, span: i32| {
        let span = i64::from(span.max(2)) - 1;
        i32::try_from((i64::from(offset) * ABSOLUTE_SPAN + span / 2) / span).unwrap_or(0)
    };
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: along(at.x - left, width),
                dy: along(at.y - top, height),
                mouseData: 0,
                dwFlags: button | MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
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
                .GetCachedPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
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

    pub(super) fn act(&self, element: &IUIAutomationElement, act: Act<'_>) -> Result<(), Unread> {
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
                Act::PressKey(key) => self.press_key(element, key),
                Act::SetText(text) => {
                    let value = answered(
                        element
                            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId),
                    )?
                    .ok_or_else(|| Unread::NoAction(String::from("the element takes no text")))?;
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
                Act::Press => {
                    if !served_by_app_object(element) {
                        return if press(element)? {
                            Ok(())
                        } else {
                            self.click(element, 1)
                        };
                    }
                    match self.click(element, 1) {
                        Err(Unread::NoAction(why)) => {
                            if press(element)? || default_action(element)? {
                                Ok(())
                            } else {
                                Err(Unread::NoAction(why))
                            }
                        }
                        clicked => clicked,
                    }
                }
                Act::DoubleClick => self.click(element, 2),
            }
        }
    }

    fn press_key(&self, element: &IUIAutomationElement, key: Key) -> Result<(), Unread> {
        // ast-grep-ignore
        // SAFETY: `element` is a live element of this reader, used only here.
        let clickable = unsafe { element.CurrentControlType() }.is_ok_and(|kind| {
            [
                UIA_EditControlTypeId,
                UIA_DocumentControlTypeId,
                UIA_ListItemControlTypeId,
                UIA_TreeItemControlTypeId,
                UIA_DataItemControlTypeId,
                UIA_CustomControlTypeId,
                UIA_PaneControlTypeId,
            ]
            .contains(&kind)
        });
        if !self.types_here() {
            if bring_foreground(self.window) {
                let _ = settles(RAISE_LOOKS, RAISE_LOOK_EVERY, || self.types_here());
            }
            if !self.types_here() && clickable {
                self.click(element, 1)?;
            }
        }
        if !settles(KEY_LOOKS, KEY_LOOK_EVERY, || self.types_here()) {
            return Err(Unread::NoAction(String::from(
                "the keyboard could not be moved to this window, as Windows keeps the window \
                 behind another, so no key was pressed",
            )));
        }
        // ast-grep-ignore
        // SAFETY: as above.
        let _ = unsafe { element.SetFocus() };
        if !settles(KEY_LOOKS, KEY_LOOK_EVERY, || {
            self.types_here() && self.keyed(element)
        }) {
            return Err(Unread::NoAction(String::from(
                "the keyboard stayed on another element of the window, so no key was pressed",
            )));
        }
        let (code, extended) = virtual_key(key);
        let flags = if extended {
            KEYEVENTF_EXTENDEDKEY
        } else {
            KEYBD_EVENT_FLAGS(0)
        };
        let strokes = [
            keystroke(code, flags),
            keystroke(code, flags | KEYEVENTF_KEYUP),
        ];
        let sent = send(&strokes);
        if sent == strokes.len() {
            Ok(())
        } else {
            Err(Unread::Failed(format!(
                "Windows took {sent} of {} key events",
                strokes.len()
            )))
        }
    }

    fn keyed(&self, element: &IUIAutomationElement) -> bool {
        // ast-grep-ignore
        // SAFETY: `element` is a live element of this reader, and the focused element is used only here.
        unsafe {
            self.automation
                .GetFocusedElement()
                .and_then(|focused| self.automation.CompareElements(element, &focused))
                .is_ok_and(|same| same.as_bool())
        }
    }

    fn types_here(&self) -> bool {
        // ast-grep-ignore
        // SAFETY: GetForegroundWindow takes nothing, and GetAncestor takes the handle it gave.
        unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) == self.window }
    }

    fn click(&self, element: &IUIAutomationElement, times: usize) -> Result<(), Unread> {
        click_at(self.window, self.shown_at(element)?, times)
    }

    fn shown_at(&self, element: &IUIAutomationElement) -> Result<POINT, Unread> {
        restore(self.window);
        // ast-grep-ignore
        // SAFETY: `self.window` is the window this reader opened, and every element and walker below is live and used only here.
        unsafe {
            let rect = element.CurrentBoundingRectangle().map_err(acting)?;
            if rect.right <= rect.left || rect.bottom <= rect.top {
                return Err(Unread::NoAction(String::from(
                    "the element does not show on screen, so it cannot be clicked",
                )));
            }
            let point = POINT {
                x: rect.left + (rect.right - rect.left) / 2,
                y: rect.top + (rect.bottom - rect.top) / 2,
            };
            raise_for_point(self.window, point);
            if !shows_at(self.window, point) {
                return Err(Unread::NoAction(String::from(COVERED)));
            }
            let walker = self.automation.RawViewWalker().map_err(failed)?;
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

fn value(element: &IUIAutomationElement, kind: i32, keep: Ends) -> Result<Option<Text>, Unread> {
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
                end.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -tail)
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

#[cfg(test)]
#[path = "windows_desktop.test.rs"]
mod tests;
