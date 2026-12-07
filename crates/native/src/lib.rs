//! The only place in dotori with `unsafe` code: the calls into the operating system that have no
//! safe binding, each behind a safe function that checks what it is given. Every other crate
//! forbids `unsafe`.

#![deny(unsafe_op_in_unsafe_fn)]

const PURGE_DELAY: libmimalloc_sys::mi_option_t = 15;

/// Hands the memory mimalloc holds but no longer uses back to the operating system, such as what
/// a large unloaded model leaves behind. Where mimalloc is not the allocator, it has nothing to
/// hand back.
pub fn return_unused_memory() {
    // ast-grep-ignore
    // SAFETY: mi_collect takes no pointers and only frees pages that hold no live allocation.
    unsafe { libmimalloc_sys::mi_collect(true) }
}

/// From now on, has mimalloc hand freed memory back to the operating system at once rather than
/// after its purge delay, so that loading a large model peaks lower. Where mimalloc is not the
/// allocator, it changes nothing.
pub fn return_freed_memory_at_once() {
    // ast-grep-ignore
    // SAFETY: mi_option_set takes no pointers, and mimalloc reads the purge delay again at every purge.
    unsafe { libmimalloc_sys::mi_option_set(PURGE_DELAY, 0) }
}

/// Shows `small` and `big`, whole PNG images of their side in pixels, as the icon of the window
/// with the Win32 handle `window`: in its corner and on its taskbar button. Elsewhere than on
/// Windows it does nothing, since the desktop finds the app's own icon.
pub fn set_window_icon(
    window: isize,
    small: (&[u8], u32),
    big: (&[u8], u32),
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        windows_icon::set(window, small, big)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, small, big);
        Ok(())
    }
}

/// Shows `png`, a whole PNG image, as the app's icon in the Dock on macOS, in place of the one
/// macOS gives a program without an app bundle. It must be called on the main thread once the
/// app has started. Elsewhere it does nothing, since the desktop finds the app's own icon.
pub fn set_dock_icon(png: &[u8]) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        macos_dock::set_icon(png)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = png;
        Ok(())
    }
}

/// Keeps the app out of the Dock and the app switcher on macOS, so that it shows only in the menu
/// bar. It must be called on the main thread once the app has started. Elsewhere it does nothing.
pub fn keep_out_of_dock() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        macos_dock::keep_out()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

/// Reads `bytes` that a console program wrote, such as `cmd`, in the code page Windows gives
/// console programs, when they are not UTF-8. Elsewhere than on Windows, or when Windows cannot
/// read them, it gives nothing.
pub fn console_text(bytes: &[u8]) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        windows_text::read(bytes)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = bytes;
        None
    }
}

#[cfg(target_os = "macos")]
mod macos_dock {
    use objc2::AnyThread;
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_app_kit::NSApplicationActivationPolicy;
    use objc2_app_kit::NSImage;
    use objc2_foundation::NSData;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

    fn app() -> Result<objc2::rc::Retained<NSApplication>, String> {
        MainThreadMarker::new()
            .map(NSApplication::sharedApplication)
            .ok_or_else(|| String::from("only the main thread may change the Dock"))
    }

    pub(super) fn set_icon(png: &[u8]) -> Result<(), String> {
        if !png.starts_with(PNG) {
            return Err(String::from("the Dock icon must be a PNG"));
        }
        let app = app()?;
        let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png))
            .ok_or_else(|| String::from("macOS cannot read the icon"))?;
        // ast-grep-ignore
        // SAFETY: the image is a live NSImage, never nil, and the app keeps its own reference to it.
        unsafe { app.setApplicationIconImage(Some(&image)) };
        Ok(())
    }

    pub(super) fn keep_out() -> Result<(), String> {
        if app()?.setActivationPolicy(NSApplicationActivationPolicy::Accessory) {
            Ok(())
        } else {
            Err(String::from("macOS keeps the app in the Dock"))
        }
    }
}

#[cfg(target_os = "windows")]
mod windows_text {
    use windows::Win32::Globalization::CP_OEMCP;
    use windows::Win32::Globalization::MB_ERR_INVALID_CHARS;
    use windows::Win32::Globalization::MultiByteToWideChar;

    pub(super) fn read(bytes: &[u8]) -> Option<String> {
        if bytes.is_empty() || i32::try_from(bytes.len()).is_err() {
            return None;
        }
        // ast-grep-ignore
        // SAFETY: `bytes` fits an i32, checked above, and with no buffer the call only counts.
        let wide = unsafe { MultiByteToWideChar(CP_OEMCP, MB_ERR_INVALID_CHARS, bytes, None) };
        let wide = usize::try_from(wide).ok().filter(|wide| *wide > 0)?;
        let mut text = vec![0u16; wide];
        // ast-grep-ignore
        // SAFETY: `text` holds as many units as the call counted for the same `bytes`.
        let written =
            unsafe { MultiByteToWideChar(CP_OEMCP, MB_ERR_INVALID_CHARS, bytes, Some(&mut text)) };
        let written = usize::try_from(written)
            .ok()
            .filter(|written| *written > 0)?;
        Some(String::from_utf16_lossy(&text[..written.min(wide)]))
    }
}

#[cfg(target_os = "windows")]
mod windows_icon {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Foundation::WPARAM;
    use windows::Win32::UI::WindowsAndMessaging::CreateIconFromResourceEx;
    use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;
    use windows::Win32::UI::WindowsAndMessaging::HICON;
    use windows::Win32::UI::WindowsAndMessaging::ICON_BIG;
    use windows::Win32::UI::WindowsAndMessaging::ICON_SMALL;
    use windows::Win32::UI::WindowsAndMessaging::IsWindow;
    use windows::Win32::UI::WindowsAndMessaging::LR_DEFAULTCOLOR;
    use windows::Win32::UI::WindowsAndMessaging::SendMessageW;
    use windows::Win32::UI::WindowsAndMessaging::WM_SETICON;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    const ICON_VERSION: u32 = 0x0003_0000;

    pub(super) fn set(window: isize, small: (&[u8], u32), big: (&[u8], u32)) -> Result<(), String> {
        let hwnd = HWND(window as *mut _);
        // ast-grep-ignore
        // SAFETY: IsWindow takes any value and only answers whether it names a live window.
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return Err(String::from("no window has this handle"));
        }
        for (which, (png, side)) in [(ICON_SMALL, small), (ICON_BIG, big)] {
            if !png.starts_with(PNG) || side == 0 || side > 256 {
                return Err(String::from(
                    "an icon must be a PNG from 1 to 256 pixels square",
                ));
            }
            let side = side as i32;
            // ast-grep-ignore
            // SAFETY: `png` is a whole PNG, checked above, that the call copies into a new icon.
            let icon = unsafe {
                CreateIconFromResourceEx(png, true, ICON_VERSION, side, side, LR_DEFAULTCOLOR)
            }
            .map_err(|error| format!("the icon cannot be made: {error}"))?;
            // ast-grep-ignore
            // SAFETY: `hwnd` names a live window, checked above, and `icon` was made just now.
            let previous = unsafe {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(which as usize)),
                    Some(LPARAM(icon.0 as isize)),
                )
            };
            if previous.0 != 0 {
                // ast-grep-ignore
                // SAFETY: only this function sets icons by message, so the one handed back is ours and unset.
                let _ = unsafe { DestroyIcon(HICON(previous.0 as *mut _)) };
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
