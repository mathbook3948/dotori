use super::*;

#[test]
fn hosts_under_one_registered_name_are_one_site() {
    for (address, site) in [
        ("https://mail.example.com/a?b", "example.com"),
        ("https://Example.com", "example.com"),
        ("https://www.shop.co.kr/", "shop.co.kr"),
        ("https://one.github.io/", "one.github.io"),
        ("https://two.github.io/", "two.github.io"),
        ("https://shop.herokuapp.com/", "shop.herokuapp.com"),
        ("http://board.corp.internal:8080/", "corp.internal"),
        ("http://wiki/page", "wiki"),
        ("http://10.0.0.1:81/", "10.0.0.1"),
        ("http://[fd12::1]/", "fd12::1"),
    ] {
        assert_eq!(site_of(address).as_deref(), Some(site), "{address}");
    }
    assert_eq!(of_host(".example.com").as_deref(), Some("example.com"));
    assert_eq!(site_of("about:blank"), None);
    assert_eq!(site_of("file:///etc/hosts"), None);
}
