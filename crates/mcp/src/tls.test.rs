use super::validate_tls_host;

#[test]
fn rejects_local_and_ip_hosts() {
    assert!(validate_tls_host("imap.gmail.com").is_ok());
    assert!(validate_tls_host("IMAP.GMAIL.COM.").unwrap() == "imap.gmail.com");
    assert!(validate_tls_host("").is_err());
    assert!(validate_tls_host("localhost").is_err());
    assert!(validate_tls_host("foo.localhost").is_err());
    assert!(validate_tls_host("127.0.0.1").is_err());
    assert!(validate_tls_host("[::1]").is_err());
    assert!(validate_tls_host("169.254.169.254").is_err());
}
