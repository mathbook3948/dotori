use super::*;

const SAID: &str = "안녕하세요, 똠방각하";

fn korean(before: &str) -> Vec<u8> {
    let (bytes, _, lost) = EUC_KR.encode(SAID);
    assert!(!lost);
    [before.as_bytes(), &bytes].concat()
}

#[test]
fn a_page_is_read_in_the_encoding_its_header_or_its_head_names() {
    for kind in [
        "text/html;charset=ms949",
        "text/html; charset=\"EUC-KR\"",
        "text/plain; boundary=x; charset=ks_c_5601-1987",
    ] {
        assert_eq!(text(kind, &korean("")), SAID, "{kind}");
    }
    for head in [
        "<meta charset=\"euc-kr\">",
        "<title>x</title><META http-equiv=Content-Type content=\"text/html; charset=euc-kr\">",
        "<?xml version=\"1.0\" encoding=\"euc-kr\"?>",
    ] {
        for kind in ["text/html", "application/xml", ""] {
            assert_eq!(text(kind, &korean(head)), format!("{head}{SAID}"), "{head}");
        }
    }
}

#[test]
fn utf_8_stays_utf_8_whatever_the_page_names() {
    for kind in [
        "text/html",
        "text/html; charset=euc-kr",
        "text/html; charset=odd",
    ] {
        assert_eq!(text(kind, SAID.as_bytes()), SAID, "{kind}");
    }
    let named = format!("<meta charset=\"utf-16\">{SAID}");
    assert_eq!(text("text/html", named.as_bytes()), named);
    assert!(text("text/plain", b"ok \xff").contains('\u{fffd}'));
}

#[test]
fn a_byte_order_mark_wins_over_any_name() {
    let utf_16: Vec<u8> = "\u{feff}hi"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(text("text/plain; charset=utf-8", &utf_16), "hi");
}
