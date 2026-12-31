use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;

use super::*;

#[test]
fn an_error_body_is_read_for_its_type_and_message() {
    let body = r#"{"error":{"type":"rate_limit_error","message":"slow down"}}"#;

    let detail = status_detail("anthropic", StatusCode::TOO_MANY_REQUESTS, body);

    assert_eq!(
        detail,
        "anthropic answered 429 Too Many Requests: rate_limit_error slow down"
    );
}

#[test]
fn the_parameter_an_error_names_is_shown_too() {
    let body = r#"{"error":{"type":"invalid_request_error","message":"Unsupported parameter","param":"parallel_tool_calls"}}"#;

    let detail = status_detail("openai-compatible", StatusCode::BAD_REQUEST, body);

    assert_eq!(
        detail,
        "openai-compatible answered 400 Bad Request: invalid_request_error Unsupported parameter (param `parallel_tool_calls`)"
    );
}

#[test]
fn an_unreadable_error_body_is_shown_cut_short() {
    let body = "x".repeat(10_000);

    let detail = status_detail("openai-compatible", StatusCode::BAD_GATEWAY, &body);

    assert!(detail.starts_with("openai-compatible answered 502 Bad Gateway: xxx"));
    assert!(detail.len() < 400);
}

#[test]
fn only_passing_failures_are_tried_again() {
    for code in [408, 409, 429, 500, 503, 529] {
        assert!(
            passing(StatusCode::from_u16(code).expect("status")),
            "{code}"
        );
    }
    for code in [400, 401, 403, 404, 413, 422] {
        assert!(
            !passing(StatusCode::from_u16(code).expect("status")),
            "{code}"
        );
    }
}

async fn answering(status: &'static str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accepted");
        let mut request = [0; 1024];
        let _ = stream.read(&mut request).await;
        let reply =
            format!("HTTP/1.1 {status}\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}");
        let _ = stream.write_all(reply.as_bytes()).await;
    });
    format!("http://{address}/v1/models")
}

#[tokio::test]
async fn a_check_fails_only_on_a_refused_key_or_an_address_that_does_not_answer() {
    let client = client().expect("client");

    assert_eq!(check(client.get(answering("200 OK").await)).await, Ok(()));
    assert_eq!(
        check(client.get(answering("401 Unauthorized").await)).await,
        Err(CheckError::KeyRefused)
    );
    assert_eq!(
        check(client.get(answering("403 Forbidden").await)).await,
        Err(CheckError::KeyRefused)
    );
    for passing in ["404 Not Found", "429 Too Many Requests", "529 Overloaded"] {
        assert_eq!(
            check(client.get(answering(passing).await)).await,
            Ok(()),
            "{passing}"
        );
    }
    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .expect("bound")
        .local_addr()
        .expect("address");
    assert_eq!(
        check(client.get(format!("http://{closed}/v1/models"))).await,
        Err(CheckError::NoAnswer)
    );
}

#[tokio::test]
async fn a_failed_request_says_why_it_failed() {
    let client = client().expect("client");
    let once = Retry {
        attempts: 1,
        first_wait: Duration::ZERO,
        max_wait: Duration::ZERO,
    };
    let failure = async |status: &'static str| {
        let url = answering(status).await;
        send("anthropic", once, || client.get(&url))
            .await
            .expect_err("failed")
            .failure
    };

    assert_eq!(failure("401 Unauthorized").await, Failure::Key);
    assert_eq!(failure("403 Forbidden").await, Failure::Key);
    assert_eq!(failure("404 Not Found").await, Failure::Missing);
    assert_eq!(failure("400 Bad Request").await, Failure::Other);
    assert_eq!(failure("429 Too Many Requests").await, Failure::Busy);
    assert_eq!(failure("503 Service Unavailable").await, Failure::Busy);
    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .expect("bound")
        .local_addr()
        .expect("address");
    let error = send("anthropic", once, || {
        client.get(format!("http://{closed}/"))
    })
    .await
    .expect_err("unreachable");
    assert_eq!(error.failure, Failure::Unreachable);
}

const QUICK: Retry = Retry {
    attempts: 3,
    first_wait: Duration::from_millis(5),
    max_wait: Duration::from_millis(5),
};

const WHOLE: &[u8] = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}";

async fn dropping(answers: Vec<&'static [u8]>) -> (String, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let address = listener.local_addr().expect("address");
    let connections = Arc::new(AtomicUsize::new(0));
    let requests = Arc::new(AtomicUsize::new(0));
    let (opened, asked) = (Arc::clone(&connections), Arc::clone(&requests));
    tokio::spawn(async move {
        let mut answers = answers.into_iter();
        loop {
            let (mut stream, _) = listener.accept().await.expect("accepted");
            opened.fetch_add(1, Ordering::SeqCst);
            let mut request = [0; 4096];
            while stream.read(&mut request).await.is_ok_and(|read| read > 0) {
                asked.fetch_add(1, Ordering::SeqCst);
                let answer = answers.next().expect("an answer is left");
                let _ = stream.write_all(answer).await;
                if !answer.ends_with(b"{}") {
                    break;
                }
            }
        }
    });
    (format!("http://{address}/"), connections, requests)
}

#[tokio::test]
async fn a_request_whose_kept_connection_is_cut_is_sent_again_on_a_new_one() {
    let (url, connections, requests) = dropping(vec![WHOLE, b"", WHOLE]).await;
    let client = client().expect("client");
    let ask = || client.post(&url).body("{}");

    send("anthropic", QUICK, ask).await.expect("first answer");
    assert_eq!(connections.load(Ordering::SeqCst), 1);
    let answer = send("anthropic", QUICK, ask).await;

    assert_eq!(answer.expect("a whole answer"), "{}");
    assert_eq!(connections.load(Ordering::SeqCst), 2);
    assert_eq!(requests.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn an_answer_cut_in_the_middle_is_asked_for_again_and_only_the_whole_one_is_used() {
    let cut = b"HTTP/1.1 200 OK\r\ncontent-length: 40\r\n\r\n{\"half\":";
    let (url, _, requests) = dropping(vec![cut, WHOLE]).await;
    let client = client().expect("client");

    let answer = send("anthropic", QUICK, || client.post(&url).body("{}")).await;

    assert_eq!(answer.expect("a whole answer"), "{}");
    assert_eq!(requests.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_connection_that_is_cut_every_time_is_given_up_after_the_last_attempt() {
    let (url, _, requests) = dropping(vec![b""; 3]).await;
    let client = client().expect("client");

    let error = send("anthropic", QUICK, || client.post(&url).body("{}"))
        .await
        .expect_err("cut every time");

    assert_eq!(error.failure, Failure::Unreachable);
    assert!(error.detail.ends_with("after 3 attempts"), "{error:?}");
    assert_eq!(requests.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn a_request_whose_time_is_up_is_not_sent_again() {
    let headers_only = b"HTTP/1.1 200 OK\r\ncontent-length: 40\r\n\r\n";
    for said in [&b""[..], headers_only] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bound");
        let url = format!("http://{}/", listener.local_addr().expect("address"));
        let requests = Arc::new(AtomicUsize::new(0));
        let asked = Arc::clone(&requests);
        tokio::spawn(async move {
            let mut open = Vec::new();
            loop {
                let (mut stream, _) = listener.accept().await.expect("accepted");
                asked.fetch_add(1, Ordering::SeqCst);
                let _ = stream.read(&mut [0; 4096]).await;
                let _ = stream.write_all(said).await;
                open.push(stream);
            }
        });
        let client = client().expect("client");

        let error = send("anthropic", QUICK, || {
            client
                .post(&url)
                .body("{}")
                .timeout(Duration::from_millis(200))
        })
        .await
        .expect_err("no whole answer in time");

        assert_eq!(error.failure, Failure::Unreachable);
        assert_eq!(requests.load(Ordering::SeqCst), 1, "{error:?}");
    }
}

#[test]
fn a_connection_the_system_timed_out_is_told_from_a_request_whose_time_is_up() {
    assert!(system_gave_up(&io::Error::from(io::ErrorKind::TimedOut)));
    assert!(!system_gave_up(&io::Error::from(io::ErrorKind::BrokenPipe)));
}

#[tokio::test]
async fn a_cut_http2_connection_is_replaced_too() {
    const SETTINGS: &[u8] = &[0, 0, 0, 4, 0, 0, 0, 0, 0];
    const STATUS_200: &[u8] = &[0, 0, 1, 1, 4, 0, 0, 0, 1, 0x88];
    const BODY: &[u8] = &[0, 0, 2, 0, 1, 0, 0, 0, 1, b'{', b'}'];
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let url = format!("http://{}/", listener.local_addr().expect("address"));
    tokio::spawn(async move {
        let (mut cut, _) = listener.accept().await.expect("accepted");
        let _ = cut.write_all(SETTINGS).await;
        let _ = cut.read(&mut [0; 4096]).await;
        drop(cut);
        let (mut stream, _) = listener.accept().await.expect("accepted again");
        let mut read = Vec::new();
        while !read.ends_with(b"question") {
            let mut part = [0; 4096];
            let count = stream.read(&mut part).await.expect("readable");
            assert!(count > 0, "the client hung up");
            read.extend_from_slice(&part[..count]);
        }
        let _ = stream
            .write_all(&[SETTINGS, STATUS_200, BODY].concat())
            .await;
        let _ = stream.read(&mut [0; 4096]).await;
    });
    let client = dotori_http::client()
        .http2_prior_knowledge()
        .build()
        .expect("client");

    let answer = send("anthropic", QUICK, || client.post(&url).body("question")).await;

    assert_eq!(answer.expect("a whole answer"), "{}");
}
