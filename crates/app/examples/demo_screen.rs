//! Stands in for dotori's browser so an agent can see the windows ask the owner for it. Usage:
//! `cargo run -p dotori --example demo_screen -- <home> <what dotori asks>`. It opens a screen
//! door of its own, with its own secret, and writes it in `<home>/pc.sqlite3` in place of the
//! daemon's, sends one page asking the owner, and prints what the windows send back, such as
//! `{"kind":"take"}`, until it is stopped. What dotori asks may also be a JSON object of the
//! browser's state, such as `{"card": {...}}`, which is sent as it is.

use std::io::Cursor;
use std::path::PathBuf;

use dotori_link::door::Name;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;

use image::ImageFormat;
use image::Rgb;
use image::RgbImage;

const WIDE: u32 = 1280;
const TALL: u32 = 800;

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let home = PathBuf::from(args.next().expect("usage: demo_screen <home> <asked>"));
    let asked = args.next().expect("usage: demo_screen <home> <asked>");
    let (door, doorway) = dotori_link::door::open(Name::Screen).expect("a door");
    rusqlite::Connection::open(home.join("pc.sqlite3"))
        .and_then(|store| {
            store.execute(
                "INSERT INTO doors (name, port, token) VALUES (?1, ?2, ?3) \
                 ON CONFLICT (name) DO UPDATE SET port = excluded.port, token = excluded.token",
                rusqlite::params![door.name.code(), door.port, door.secret.expose()],
            )
        })
        .expect("door written");
    let mut proven = doorway.admit().expect("admitting");
    let page = page();
    while let Some(stream) = proven.next().await {
        let asked = asked.clone();
        let page = page.clone();
        tokio::spawn(async move {
            let (read, mut write) = stream.into_split();
            let mut state = serde_json::json!({
                "kind": "state",
                "mode": "agent",
                "url": "https://shop.example.com/login",
            });
            match serde_json::from_str::<serde_json::Value>(&asked) {
                Ok(serde_json::Value::Object(given)) => {
                    state["mode"] = serde_json::json!("idle");
                    for (key, value) in given {
                        state[key] = value;
                    }
                }
                _ => {
                    state["ask"] = serde_json::json!(1);
                    state["asked"] = serde_json::json!(asked);
                }
            }
            let frame = serde_json::json!({
                "kind": "frame",
                "jpeg": page,
                "width": WIDE,
                "height": TALL,
            });
            let _ = write
                .write_all(format!("{state}\n{frame}\n").as_bytes())
                .await;
            let mut lines = BufReader::new(read).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                println!("{line}");
                if line.contains("\"take\"") {
                    let owner = serde_json::json!({
                        "kind": "state",
                        "mode": "owner",
                        "url": "https://shop.example.com/login",
                    });
                    let _ = write
                        .write_all(format!("{owner}\n{frame}\n").as_bytes())
                        .await;
                }
            }
        });
    }
}

fn page() -> String {
    let mut page = RgbImage::from_pixel(WIDE, TALL, Rgb([255, 255, 255]));
    let mut fill = |x: u32, y: u32, w: u32, h: u32, color: [u8; 3]| {
        for row in y..(y + h).min(TALL) {
            for column in x..(x + w).min(WIDE) {
                page.put_pixel(column, row, Rgb(color));
            }
        }
    };
    fill(0, 0, WIDE, 72, [244, 245, 247]);
    fill(48, 26, 180, 20, [26, 29, 33]);
    fill(440, 200, 400, 360, [244, 245, 247]);
    fill(480, 240, 160, 28, [26, 29, 33]);
    fill(480, 300, 320, 48, [255, 255, 255]);
    fill(480, 368, 320, 48, [255, 255, 255]);
    fill(480, 448, 320, 52, [47, 111, 235]);
    let mut jpeg = Vec::new();
    page.write_to(&mut Cursor::new(&mut jpeg), ImageFormat::Jpeg)
        .expect("encoded");
    base64(&jpeg)
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let joined = chunk.iter().enumerate().fold(0u32, |joined, (n, byte)| {
            joined | u32::from(*byte) << (16 - 8 * n)
        });
        for n in 0..4 {
            if n <= chunk.len() {
                out.push(char::from(ALPHABET[(joined >> (18 - 6 * n) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}
