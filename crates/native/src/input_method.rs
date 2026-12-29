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
        // ast-grep-ignore
        // SAFETY: the calls take no pointers and fail harmlessly for a window that is gone or has no input method, and the context is given back.
        unsafe {
            let context = ImmGetContext(self.0);
            if !context.is_invalid() {
                let _ = ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_CANCEL, 0);
                let _ = ImmReleaseContext(self.0, context);
            }
        }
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
