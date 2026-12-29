//! The letter the input method is composing in a window.

use raw_window_handle::RawWindowHandle;

/// Has the input method drop the letter it is composing in `window`, without writing it. It must
/// be called on the thread that runs the window.
pub fn forget_composition(window: RawWindowHandle) -> Result<(), String> {
    Window::of(window)?.forget_composition();
    Ok(())
}

#[cfg(target_os = "windows")]
#[derive(Debug)]
struct Window(windows::Win32::Foundation::HWND);

#[cfg(target_os = "windows")]
impl Window {
    fn of(handle: RawWindowHandle) -> Result<Self, String> {
        let RawWindowHandle::Win32(handle) = handle else {
            return Err(String::from("not a Win32 window"));
        };
        Ok(Self(windows::Win32::Foundation::HWND(
            handle.hwnd.get() as *mut _
        )))
    }

    fn forget_composition(&self) {
        use windows::Win32::UI::Input::Ime::CPS_CANCEL;
        use windows::Win32::UI::Input::Ime::ImmGetContext;
        use windows::Win32::UI::Input::Ime::ImmNotifyIME;
        use windows::Win32::UI::Input::Ime::ImmReleaseContext;
        use windows::Win32::UI::Input::Ime::NI_COMPOSITIONSTR;
        use windows::Win32::UI::Input::Ime::{CPS_COMPLETE, SCS_SETSTR, ImmSetCompositionStringW, GCS_COMPSTR, ImmGetCompositionStringW};
        let how = std::env::var("TRIAL_FORGET").unwrap_or_else(|_| String::from("cancel"));
        unsafe {
            let context = ImmGetContext(self.0);
            eprintln!("LOG forget {how} context {} composing {} bytes", !context.is_invalid(), ImmGetCompositionStringW(context, GCS_COMPSTR, None, 0));
            if how.contains("empty") {
                let empty = [0u16; 1];
                let ok = ImmSetCompositionStringW(context, SCS_SETSTR, Some(empty.as_ptr().cast()), 0, None, 0);
                eprintln!("LOG set empty {ok:?}");
            }
            if how.contains("cancel") { eprintln!("LOG cancel {:?}", ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_CANCEL, 0)); }
            if how.contains("complete") { eprintln!("LOG complete {:?}", ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_COMPLETE, 0)); }
            eprintln!("LOG left {} bytes", ImmGetCompositionStringW(context, GCS_COMPSTR, None, 0));
            let _ = ImmReleaseContext(self.0, context);
        }
    }
}

#[cfg(target_os = "windows")]
pub fn log_messages() {
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::*;
    fn log(how: &str, message: u32, w: usize, l: isize) {
        if matches!(message, 0x10D..=0x10F | 0x281 | 0x288 | 0x201 | 0x202 | 0x100 | 0x102) {
            eprintln!("LOG {how} {message:#x} {w:#x} {l:#x}");
        }
    }
    unsafe extern "system" fn sent(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            let m = &*(l.0 as *const CWPSTRUCT);
            log("sent", m.message, m.wParam.0, m.lParam.0);
            CallNextHookEx(None, code, w, l)
        }
    }
    unsafe extern "system" fn posted(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if w.0 == 1 { let m = &*(l.0 as *const MSG); log("posted", m.message, m.wParam.0, m.lParam.0); }
            CallNextHookEx(None, code, w, l)
        }
    }
    unsafe {
        SetWindowsHookExW(WH_CALLWNDPROC, Some(sent), None, GetCurrentThreadId()).unwrap();
        SetWindowsHookExW(WH_GETMESSAGE, Some(posted), None, GetCurrentThreadId()).unwrap();
    }
}

#[cfg(target_os = "macos")]
#[derive(Debug)]
pub(crate) struct Window(pub(crate) objc2::rc::Retained<objc2_app_kit::NSView>);

#[cfg(target_os = "macos")]
impl Window {
    pub(crate) fn of(handle: RawWindowHandle) -> Result<Self, String> {
        let RawWindowHandle::AppKit(handle) = handle else {
            return Err(String::from("not an AppKit view"));
        };
        if objc2::MainThreadMarker::new().is_none() {
            return Err(String::from("only the main thread may set up the keyboard"));
        }
        // ast-grep-ignore
        // SAFETY: an AppKit window handle points at a live NSView, which this keeps alive.
        let view = unsafe { objc2::rc::Retained::retain(handle.ns_view.as_ptr().cast()) }
            .ok_or_else(|| String::from("the window has no view"))?;
        Ok(Self(view))
    }

    fn forget_composition(&self) {
        if let Some(context) = self.0.inputContext() {
            context.discardMarkedText();
        }
    }
}
