//! Keyboard input for a password field, as browsers set it up for `<input type="password">`: the
//! input method that composes letters, such as one for Korean, gives way to plain keys, and on
//! macOS other programs cannot read the keys while the field takes them.

use std::cell::RefCell;
use std::collections::HashMap;

use raw_window_handle::RawWindowHandle;

/// Plain keys for a password field in one window, until it is dropped. While a window has more
/// than one, it keeps plain keys until the last goes, so the field the focus left and the field
/// it moved to can hand over in either order.
#[derive(Debug)]
pub struct PasswordTyping {
    window: Option<Window>,
}

thread_local! {
    static HELD: RefCell<HashMap<usize, usize>> = RefCell::new(HashMap::new());
}

impl PasswordTyping {
    /// Plain keys in `window` from now on, where the OS has an input method to set aside: on
    /// Windows and macOS. Elsewhere the guard does nothing. It must be called on the thread that
    /// runs the window.
    pub fn begin(window: RawWindowHandle) -> Result<Self, String> {
        let Some(window) = Window::of(window)? else {
            return Ok(Self { window: None });
        };
        let first = HELD.with_borrow_mut(|held| {
            let count = held.entry(window.key()).or_default();
            *count += 1;
            *count == 1
        });
        if first {
            window.plain_keys(true);
        }
        Ok(Self {
            window: Some(window),
        })
    }
}

impl Drop for PasswordTyping {
    fn drop(&mut self) {
        let Some(window) = &self.window else {
            return;
        };
        let last = HELD.with_borrow_mut(|held| {
            let key = window.key();
            let Some(count) = held.get_mut(&key) else {
                return false;
            };
            *count -= 1;
            if *count > 0 {
                return false;
            }
            held.remove(&key);
            true
        });
        if last {
            window.plain_keys(false);
        }
    }
}

#[cfg(target_os = "windows")]
#[derive(Debug)]
pub(crate) struct Window(windows::Win32::Foundation::HWND);

#[cfg(target_os = "windows")]
impl Window {
    pub(crate) fn of(handle: RawWindowHandle) -> Result<Option<Self>, String> {
        let RawWindowHandle::Win32(handle) = handle else {
            return Err(String::from("not a Win32 window"));
        };
        Ok(Some(Self(windows::Win32::Foundation::HWND(
            handle.hwnd.get() as *mut _,
        ))))
    }

    fn key(&self) -> usize {
        self.0.0 as usize
    }

    fn plain_keys(&self, on: bool) {
        use windows::Win32::UI::Input::Ime::HIMC;
        use windows::Win32::UI::Input::Ime::IACE_DEFAULT;
        use windows::Win32::UI::Input::Ime::ImmAssociateContextEx;
        let flags = if on { 0 } else { IACE_DEFAULT };
        // ast-grep-ignore
        // SAFETY: the call takes no pointers and fails harmlessly for a window that is gone.
        let _ = unsafe { ImmAssociateContextEx(self.0, HIMC::default(), flags) };
    }

    pub(crate) fn forget_composition(&self) {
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
pub(crate) struct Window(objc2::rc::Retained<objc2_app_kit::NSView>);

#[cfg(target_os = "macos")]
impl Window {
    pub(crate) fn of(handle: RawWindowHandle) -> Result<Option<Self>, String> {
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
        Ok(Some(Self(view)))
    }

    fn key(&self) -> usize {
        objc2::rc::Retained::as_ptr(&self.0) as usize
    }

    fn plain_keys(&self, on: bool) {
        use objc2_app_kit::NSAllRomanInputSourcesLocaleIdentifier;
        use objc2_foundation::NSArray;

        #[link(name = "Carbon", kind = "framework")]
        unsafe extern "C" {
            fn EnableSecureEventInput() -> i32;
            fn DisableSecureEventInput() -> i32;
        }

        let context = self.0.inputContext();
        if on {
            if let Some(context) = &context {
                context.discardMarkedText();
                // ast-grep-ignore
                // SAFETY: AppKit exports the name, a constant string that lives as long as the app.
                let roman = unsafe { NSAllRomanInputSourcesLocaleIdentifier };
                context.setAllowedInputSourceLocales(Some(&NSArray::from_slice(&[roman])));
            }
            // ast-grep-ignore
            // SAFETY: the call takes nothing; macOS counts it until the matching call below.
            unsafe { EnableSecureEventInput() };
        } else {
            if let Some(context) = &context {
                context.setAllowedInputSourceLocales(None);
            }
            // ast-grep-ignore
            // SAFETY: the call takes nothing and undoes the one above, made once for this window.
            unsafe { DisableSecureEventInput() };
        }
    }

    pub(crate) fn forget_composition(&self) {
        if let Some(context) = self.0.inputContext() {
            context.discardMarkedText();
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
#[derive(Debug)]
pub(crate) enum Window {}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
impl Window {
    pub(crate) fn of(_: RawWindowHandle) -> Result<Option<Self>, String> {
        Ok(None)
    }

    fn key(&self) -> usize {
        match *self {}
    }

    fn plain_keys(&self, _: bool) {
        match *self {}
    }

    pub(crate) fn forget_composition(&self) {
        match *self {}
    }
}
