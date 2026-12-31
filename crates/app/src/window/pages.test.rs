use super::*;

#[test]
fn every_word_must_show_up_somewhere() {
    let account = ["쿠팡", "www.coupang.com", "minji.example@example.net"];
    assert!(finds("", &account));
    assert!(finds("  ", &account));
    assert!(finds("쿠팡", &account));
    assert!(finds("COUPANG", &account));
    assert!(finds("coupang minji", &account));
    assert!(finds(" minji  쿠 ", &account));
    assert!(!finds("coupang family", &account));
    assert!(!finds("네이버", &account));
}
