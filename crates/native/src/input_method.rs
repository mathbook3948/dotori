//! Keys the input method takes, handed back to it before the windows see them.

use raw_window_handle::RawWindowHandle;

use crate::password::Window;

/// Has the input method drop the letter it is composing in `window`, without writing it. It must
/// be called on the thread that runs the window. Where the windows have no such call, on Linux,
/// it does nothing.
pub fn forget_composition(window: RawWindowHandle) -> Result<(), String> {
    if let Some(window) = Window::of(window)? {
        window.forget_composition();
    }
    Ok(())
}

/// From now on, hands every key the input method claims in this thread's windows back to it, for
/// it to say what the key wrote. It must be called on the thread that runs the windows.
///
/// Windows gives a key the input method claims as `VK_PROCESSKEY`, and the input method writes
/// letters, finishes the one it composes or switches between Korean and English only once
/// `TranslateMessage` gets that key back. GPUI 0.2.2 leaves out the keys it has no name for, such
/// as the one that switches between Korean and English. GPUI 0.3 hands back every key itself, so
/// this goes with the update to it. Elsewhere than on Windows it does nothing.
pub fn hand_keys_to_input_method() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        windows_hook::install()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(())
    }
}

#[cfg(target_os = "windows")]
mod windows_hook {
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::Foundation::WPARAM;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_PROCESSKEY;
    use windows::Win32::UI::WindowsAndMessaging::CallNextHookEx;
    use windows::Win32::UI::WindowsAndMessaging::HC_ACTION;
    use windows::Win32::UI::WindowsAndMessaging::MSG;
    use windows::Win32::UI::WindowsAndMessaging::PM_REMOVE;
    use windows::Win32::UI::WindowsAndMessaging::SetWindowsHookExW;
    use windows::Win32::UI::WindowsAndMessaging::TranslateMessage;
    use windows::Win32::UI::WindowsAndMessaging::WH_GETMESSAGE;
    use windows::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
    use windows::Win32::UI::WindowsAndMessaging::WM_NULL;
    use windows::Win32::UI::WindowsAndMessaging::WM_SYSKEYDOWN;

    pub(super) fn install() -> Result<(), String> {
        // ast-grep-ignore
        // SAFETY: `taken` is a hook of the kind asked for, for this thread alone, and part of this program, so it is never unloaded.
        unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(taken), None, GetCurrentThreadId()) }
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    unsafe extern "system" fn taken(code: i32, removed: WPARAM, at: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 && removed.0 == PM_REMOVE.0 as usize {
            // ast-grep-ignore
            // SAFETY: for this code Windows passes the live message it is about to hand to this thread, which the hook may change.
            let message = unsafe { &mut *(at.0 as *mut MSG) };
            let pressed = matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN);
            if pressed && message.wParam.0 == usize::from(VK_PROCESSKEY.0) {
                // ast-grep-ignore
                // SAFETY: the message is a live one that this thread just took from its queue.
                let _ = unsafe { TranslateMessage(message) };
                message.message = WM_NULL;
            }
        }
        // ast-grep-ignore
        // SAFETY: the arguments are the ones Windows passed to this hook.
        unsafe { CallNextHookEx(None, code, removed, at) }
    }
}

#[cfg(all(test, target_os = "windows"))]
#[path = "input_method.test.rs"]
mod tests;
