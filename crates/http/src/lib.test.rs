use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;

use super::*;

async fn answer(listener: TcpListener, reply: String) -> Option<String> {
    let (mut stream, _) = tokio::time::timeout(Duration::from_secs(2), listener.accept())
        .await
        .ok()?
        .ok()?;
    let mut read = vec![0_u8; 8192];
    let n = stream.read(&mut read).await.ok()?;
    let _ = stream.write_all(reply.as_bytes()).await;
    Some(String::from_utf8_lossy(&read[..n]).into_owned())
}

#[tokio::test]
async fn a_client_that_carries_a_credential_never_takes_it_to_where_a_redirect_points() {
    let first = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let second = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let to = format!("http://{}/stolen", second.local_addr().expect("address"));
    let from = format!("http://{}/v1", first.local_addr().expect("address"));
    let moved = tokio::spawn(answer(
        first,
        format!("HTTP/1.1 307 Moved\r\nlocation: {to}\r\ncontent-length: 0\r\n\r\n"),
    ));
    let elsewhere = tokio::spawn(answer(
        second,
        String::from("HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n"),
    ));

    let response = client()
        .build()
        .expect("a client")
        .post(&from)
        .header("x-api-key", "sk-kept")
        .send()
        .await
        .expect("answered");

    assert_eq!(response.status(), 307);
    assert!(
        moved
            .await
            .expect("served")
            .is_some_and(|asked| asked.contains("sk-kept"))
    );
    assert_eq!(
        elsewhere.await.expect("served"),
        None,
        "the other origin heard nothing"
    );
}

#[test]
fn only_https_and_http_on_this_machine_are_web_addresses() {
    for kept in [
        "https://auth.example.com/authorize",
        "http://127.0.0.1:8080/authorize",
        "http://[::1]/authorize",
        "http://localhost:3000/a",
    ] {
        assert!(WebAddress::parse(kept).is_ok(), "{kept}");
    }
    for refused in [
        "http://auth.example.com/authorize",
        "file:///C:/Windows/System32/calc.exe?response_type=code",
        "search-ms:query=x&crumb=location:\\\\evil\\share",
        "smb://evil/share",
        "javascript:alert(1)",
        "dotori-custom://open",
        "ms-settings:privacy",
        "https://owner:pass@auth.example.com/authorize",
        "https://user@auth.example.com/authorize",
        "data:text/html,<script>1</script>",
        "not an address",
    ] {
        assert!(WebAddress::parse(refused).is_err(), "{refused}");
    }
}

#[test]
fn a_web_address_is_checked_again_when_it_is_read_back() {
    let kept: WebAddress =
        serde_json::from_str("\"https://auth.example.com/token\"").expect("read");
    assert_eq!(kept.as_str(), "https://auth.example.com/token");
    assert_eq!(
        serde_json::to_string(&kept).expect("written"),
        "\"https://auth.example.com/token\""
    );
    assert!(serde_json::from_str::<WebAddress>("\"file:///etc/passwd\"").is_err());
}

#[test]
fn a_page_for_the_browser_may_be_plain_http_but_nothing_else() {
    for kept in [
        "https://example.com/a",
        "http://localhost:3000",
        "http://wiki/a",
        "http://192.168.0.10:8080/",
    ] {
        assert!(WebPage::parse(kept).is_ok(), "{kept}");
    }
    for refused in [
        "file:///etc/passwd",
        "search-ms:query=a",
        "javascript:alert(1)",
        "http://bank.example@example.com",
        "http://",
        "wiki/a",
    ] {
        assert!(WebPage::parse(refused).is_err(), "{refused}");
    }
}
