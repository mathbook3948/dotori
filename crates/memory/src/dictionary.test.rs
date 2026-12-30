use super::*;

#[test]
fn a_download_with_the_wrong_digest_is_refused() {
    let folder = dotori_testing::place("dictionary");
    let refused = unpack(b"not the dictionary", &folder).expect_err("damaged");
    assert!(refused.contains("damaged"), "{refused}");
    assert!(!ready(&folder));
}
