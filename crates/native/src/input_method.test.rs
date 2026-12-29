use windows::Win32::Foundation::LPARAM;
use windows::Win32::Foundation::WPARAM;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_PROCESSKEY;
use windows::Win32::UI::WindowsAndMessaging::GetMessageW;
use windows::Win32::UI::WindowsAndMessaging::MSG;
use windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW;
use windows::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
use windows::Win32::UI::WindowsAndMessaging::WM_NULL;
use windows::Win32::UI::WindowsAndMessaging::WM_SYSKEYDOWN;

use super::windows_hook::install;

fn taken_after_posting(message: u32, key: usize) -> MSG {
    let mut taken = MSG::default();
    // ast-grep-ignore
    // SAFETY: the message goes to this thread's own queue, and `taken` lives through the call.
    unsafe {
        PostThreadMessageW(GetCurrentThreadId(), message, WPARAM(key), LPARAM(1))
            .expect("this thread takes messages");
        assert!(GetMessageW(&raw mut taken, None, 0, 0).as_bool());
    }
    taken
}

#[test]
fn a_window_sees_every_key_but_the_ones_the_input_method_took() {
    let claimed = usize::from(VK_PROCESSKEY.0);
    let _ = taken_after_posting(WM_NULL, 0);
    install().expect("a hook on this thread");

    assert_eq!(taken_after_posting(WM_KEYDOWN, claimed).message, WM_NULL);
    assert_eq!(taken_after_posting(WM_SYSKEYDOWN, claimed).message, WM_NULL);

    let plain = taken_after_posting(WM_KEYDOWN, usize::from(b'P'));
    assert_eq!(
        (plain.message, plain.wParam.0),
        (WM_KEYDOWN, usize::from(b'P'))
    );
}
