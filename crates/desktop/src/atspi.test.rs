use std::process::Command;
use std::time::Instant;

use x11rb::rust_connection::RustConnection;

use super::*;
use crate::model::Tree;
use crate::summary::summarize;

#[test]
#[ignore = "needs a display and an accessibility bus; see docs/engineering/testing.md"]
fn a_gtk_window_is_listed_and_read_through_atspi() {
    let title = format!("dotori-atspi-{}", std::process::id());
    let mut app = Command::new("python3")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/window.py"))
        .arg(&title)
        .spawn()
        .expect("the GTK window starts");
    let mut desktop = Atspi::default();
    let started = Instant::now();
    let window = loop {
        let windows = desktop.windows().expect("the windows are listed");
        if let Some((window, _)) = windows
            .into_iter()
            .find(|(window, _)| window.title == title)
        {
            break window;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the window shows up in the list"
        );
        std::thread::sleep(Duration::from_millis(200));
    };
    assert_eq!(window.pid, app.id());

    let (root, cut) = desktop.read(&window.id, Budget::MOST).expect("read");
    let _ = app.kill();
    let _ = app.wait();

    let text = summarize(&Tree { window, root, cut }, 40_000).text;
    assert!(text.contains("Sign in to continue"), "{text}");
    assert!(
        text.contains("text field: Email = owner@example.com"),
        "{text}"
    );
    assert!(
        text.contains("text field: Password (password, not shown)"),
        "{text}"
    );
    assert!(text.contains("check box: Remember me [checked]"), "{text}");
    assert!(text.contains("button: Next"), "{text}");
    assert!(!text.contains("hunter2"), "{text}");
}

#[test]
#[ignore = "needs an X display and an accessibility bus; see docs/engineering/testing.md"]
fn a_gtk_window_is_captured_from_the_x_display() {
    let title = format!("dotori-capture-{}", std::process::id());
    let mut app = Command::new("python3")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/window.py"))
        .arg(&title)
        .spawn()
        .expect("the GTK window starts");
    let mut desktop = Atspi::default();
    let started = Instant::now();
    let window = loop {
        let windows = desktop.windows().expect("the windows are listed");
        if let Some((window, _)) = windows
            .into_iter()
            .find(|(window, _)| window.title == title)
        {
            break window;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the window shows up in the list"
        );
        std::thread::sleep(Duration::from_millis(200));
    };
    std::thread::sleep(Duration::from_millis(500));

    assert_eq!(desktop.capture(&window), Err(Failure::NoCapture));
    let mut compositor = Command::new("xcompmgr").spawn().expect("xcompmgr starts");
    let started = Instant::now();
    while !composited_here() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the compositing manager takes the display"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(500));

    let pixels = desktop.capture(&window);
    let _ = compositor.kill();
    let _ = compositor.wait();
    let _ = app.kill();
    let _ = app.wait();
    let pixels = pixels.expect("captured");

    assert!(
        pixels.width > 50 && pixels.height > 50,
        "{}x{}",
        pixels.width,
        pixels.height
    );
    assert_eq!(
        pixels.rgba.len(),
        pixels.width as usize * pixels.height as usize * 4
    );
    let colors: std::collections::HashSet<[u8; 4]> =
        pixels.rgba.as_chunks::<4>().0.iter().copied().collect();
    assert!(
        colors.len() > 8,
        "the window drew its controls, not one flat color"
    );
    let shot = crate::picture::shot(pixels).expect("encoded");
    std::fs::write(
        std::env::temp_dir().join(format!("{title}.{:?}", shot.format).to_lowercase()),
        &shot.bytes,
    )
    .expect("kept for a look");
}

fn composited_here() -> bool {
    let (connection, screen) = RustConnection::connect(None).expect("the X display");
    crate::x11::composited(&connection, screen).expect("the X display answers")
}
