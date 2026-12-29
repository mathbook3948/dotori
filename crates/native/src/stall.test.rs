use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use windows::Win32::UI::WindowsAndMessaging::CreateWindowExW;
use windows::Win32::UI::WindowsAndMessaging::MSG;
use windows::Win32::UI::WindowsAndMessaging::PM_REMOVE;
use windows::Win32::UI::WindowsAndMessaging::PeekMessageW;
use windows::Win32::UI::WindowsAndMessaging::WS_OVERLAPPEDWINDOW;
use windows::core::w;

use super::Stall;
use super::watch::Watched;
use super::watch_for_stalls;

fn answer() {
    let mut message = MSG::default();
    // ast-grep-ignore
    // SAFETY: the message goes to a live local.
    let _ = unsafe { PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE) };
}

#[test]
fn the_calls_of_a_waiting_thread_go_from_the_system_to_where_it_began() {
    let (told, watched) = mpsc::channel();
    let (end, ended) = mpsc::channel::<()>();
    let waiting = thread::spawn(move || {
        told.send(Watched::this_thread().expect("a handle to this thread"))
            .expect("the test waits for it");
        let _ = ended.recv();
    });
    let watched = watched.recv().expect("the thread runs");
    thread::sleep(Duration::from_millis(200));

    let calls = watched.calls();
    drop(end);
    waiting.join().expect("the thread goes on after the look");

    let own = std::env::current_exe().expect("this test has a file");
    let own = own.file_name().expect("a name").to_string_lossy();
    assert!(
        calls[0].to_lowercase().starts_with("ntdll.dll+"),
        "{calls:?}"
    );
    assert!(
        calls.iter().any(|call| call.starts_with(&*own)),
        "{calls:?}"
    );
    let outermost = calls.last().expect("calls").to_lowercase();
    assert!(outermost.starts_with("ntdll.dll+"), "{calls:?}");
}

#[test]
fn a_window_that_stops_answering_is_told_with_its_calls_until_it_answers() {
    // ast-grep-ignore
    // SAFETY: the class is one Windows has, and the window is this thread's own.
    unsafe {
        CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!("stalls"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            100,
            100,
            None,
            None,
            None,
            None,
        )
    }
    .expect("a window");
    answer();
    let (tell, told) = mpsc::channel();
    watch_for_stalls(move |stall| {
        let _ = tell.send(stall);
    })
    .expect("a watch");

    thread::sleep(Duration::from_secs(9));
    let mut found = Vec::new();
    while !matches!(found.last(), Some(Stall::Over { .. })) {
        answer();
        found.extend(told.recv_timeout(Duration::from_millis(100)));
        assert!(found.len() < 10, "{found:?}");
    }

    assert_eq!(found[0], Stall::Began);
    assert!(
        matches!(&found[1], Stall::Where { calls, .. } if calls.len() > 3),
        "{found:?}"
    );
}
