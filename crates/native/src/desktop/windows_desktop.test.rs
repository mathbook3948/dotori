use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Foundation::ERROR_TIMEOUT;
use windows::Win32::UI::Accessibility::UIA_E_TIMEOUT;
use windows::core::Error;
use windows::core::HRESULT;

use super::timed_out;

#[test]
fn either_timeout_code_reads_as_timed_out_and_another_failure_does_not() {
    assert!(timed_out(&Error::from_hresult(HRESULT(
        UIA_E_TIMEOUT.cast_signed()
    ))));
    assert!(timed_out(&Error::from_hresult(ERROR_TIMEOUT.to_hresult())));
    assert!(!timed_out(&Error::from_hresult(E_FAIL)));
}
