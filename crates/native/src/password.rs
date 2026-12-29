//! Keyboard input for a password field on macOS, as browsers set it up for
//! `<input type="password">`: the input method that composes letters, such as one for Korean,
//! gives way to plain keys, and other programs cannot read the keys while the field takes them.

use std::cell::RefCell;
use std::collections::HashMap;

use raw_window_handle::RawWindowHandle;

use crate::input_method::Window;

/// Plain keys for a password field in one window, until it is dropped. While a window has more
/// than one, it keeps plain keys until the last goes, so the field the focus left and the field
/// it moved to can hand over in either order.
#[derive(Debug)]
pub struct PasswordTyping {
    window: Window,
}

thread_local! {
    static HELD: RefCell<HashMap<usize, usize>> = RefCell::new(HashMap::new());
}

impl PasswordTyping {
    /// Plain keys in `window` from now on. It must be called on the thread that runs the window.
    pub fn begin(window: RawWindowHandle) -> Result<Self, String> {
        let window = Window::of(window)?;
        let first = HELD.with_borrow_mut(|held| {
            let count = held.entry(window.key()).or_default();
            *count += 1;
            *count == 1
        });
        if first {
            window.plain_keys(true);
        }
        Ok(Self { window })
    }
}

impl Drop for PasswordTyping {
    fn drop(&mut self) {
        let last = HELD.with_borrow_mut(|held| {
            let key = self.window.key();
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
            self.window.plain_keys(false);
        }
    }
}

impl Window {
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
}
