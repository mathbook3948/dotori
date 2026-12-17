use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use super::now_ms;

#[test]
fn now_reads_the_system_clock_in_milliseconds() {
    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let now = now_ms();
    let after = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let now = u128::try_from(now).unwrap();
    assert!(before <= now && now <= after);
}
