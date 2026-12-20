use std::sync::Arc;
use std::sync::Mutex;

use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;

use super::*;

async fn serving(status: &'static str, body: &'static str) -> (String, Arc<Mutex<Vec<u8>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let address = listener.local_addr().expect("address");
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&asked);
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accepted");
        let mut request = Vec::new();
        let mut buffer = [0_u8; 4096];
        loop {
            let read = stream.read(&mut buffer).await.expect("read");
            request.extend_from_slice(&buffer[..read]);
            if read == 0 || whole(&request) {
                break;
            }
        }
        *kept.lock().expect("kept") = request;
        let answer = format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(answer.as_bytes()).await;
    });
    (format!("http://{address}/v1/"), asked)
}

fn whole(request: &[u8]) -> bool {
    let text = String::from_utf8_lossy(request);
    let Some(end) = text.find("\r\n\r\n") else {
        return false;
    };
    let length = text[..end]
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    request.len() >= end + 4 + length
}

#[tokio::test]
async fn the_sound_goes_as_a_wav_file_with_the_model_and_language() {
    let (base_url, asked) = serving("200 OK", r#"{"text":" 내일 세 시에 알려 줘 "}"#).await;
    let api = Api {
        base_url,
        model: String::from("whisper-test"),
        key: Some(Secret::from("sk-test")),
    };
    let heard = api
        .transcribe(&[0.; 1600], Language::Korean)
        .await
        .expect("heard");
    assert_eq!(heard, "내일 세 시에 알려 줘");
    let request = String::from_utf8_lossy(&asked.lock().expect("asked")).into_owned();
    assert!(
        request.starts_with("POST /v1/audio/transcriptions "),
        "{request}"
    );
    assert!(
        request
            .to_ascii_lowercase()
            .contains("authorization: bearer sk-test")
    );
    for part in [
        "name=\"model\"\r\n\r\nwhisper-test",
        "name=\"language\"\r\n\r\nko",
        "name=\"response_format\"\r\n\r\njson",
        "filename=\"speech.wav\"",
        "RIFF",
    ] {
        assert!(request.contains(part), "{part} missing");
    }
}

#[tokio::test]
async fn a_refusal_says_the_status_and_what_the_api_said() {
    let (base_url, _) = serving("401 Unauthorized", r#"{"error":"bad key"}"#).await;
    let api = Api {
        base_url,
        model: String::from("whisper-test"),
        key: None,
    };
    let refused = api
        .transcribe(&[0.; 160], Language::English)
        .await
        .expect_err("refused");
    assert!(
        refused.contains("401") && refused.contains("bad key"),
        "{refused}"
    );
}

#[test]
fn a_wav_file_says_16_khz_mono_16_bit() {
    let file = wav(&[0., 1., -1.]);
    assert_eq!(&file[..4], b"RIFF");
    assert_eq!(
        u32::from_le_bytes(file[24..28].try_into().expect("rate")),
        16_000
    );
    assert_eq!(
        u16::from_le_bytes(file[22..24].try_into().expect("channels")),
        1
    );
    assert_eq!(
        u16::from_le_bytes(file[34..36].try_into().expect("bits")),
        16
    );
    assert_eq!(file.len(), 44 + 6);
    assert_eq!(i16::from_le_bytes([file[46], file[47]]), i16::MAX);
}
