use super::*;

#[test]
fn console_text_reads_the_code_page_of_this_pc_where_windows_has_one() {
    let ascii = console_text(b"dir C:\\");
    if cfg!(target_os = "windows") {
        assert_eq!(
            ascii.as_deref(),
            Some("dir C:\\"),
            "plain letters read the same"
        );
        assert_eq!(console_text(b""), None);
    } else {
        assert_eq!(ascii, None);
    }
}

#[test]
fn a_handle_that_names_no_window_is_refused_where_windows_has_windows() {
    let png = b"\x89PNG\r\n\x1a\nnot really";
    let set = set_window_icon(0, (png, 32), (png, 64));
    if cfg!(target_os = "windows") {
        assert!(set.is_err(), "no window has the handle 0");
    } else {
        assert!(set.is_ok(), "nothing to do here");
    }
}

#[test]
fn the_purge_delay_option_sits_where_mimalloc_numbers_it() {
    assert_eq!(PURGE_DELAY, libmimalloc_sys::mi_option_use_numa_nodes - 1);
}

#[test]
fn freed_memory_goes_back_at_once_after_it_is_asked_for() {
    return_freed_memory_at_once();

    // ast-grep-ignore
    // SAFETY: mi_option_get takes no pointers and only reads the option.
    let delay = unsafe { libmimalloc_sys::mi_option_get(PURGE_DELAY) };
    assert_eq!(delay, 0);
}

#[test]
fn a_dock_icon_that_is_no_png_is_refused_where_macos_has_a_dock() {
    let set = set_dock_icon(b"not a picture");
    if cfg!(target_os = "macos") {
        assert!(set.is_err(), "only a PNG may become the Dock icon");
    } else {
        assert!(set.is_ok(), "nothing to do here");
    }
}

#[test]
fn the_tray_loop_ticks_until_told_to_stop_and_refuses_off_the_main_thread_on_macos() {
    let ran = std::thread::spawn(|| {
        let mut ticks = 0;
        run_tray_loop(std::time::Duration::from_millis(1), |reopened| {
            assert!(!reopened, "nothing asked the app to open again");
            ticks += 1;
            ticks < 3
        })
        .map(|()| ticks)
    })
    .join()
    .expect("the thread ends");
    if cfg!(target_os = "macos") {
        assert!(ran.is_err(), "only the main thread may run the macOS loop");
    } else {
        assert_eq!(ran, Ok(3));
    }
}

#[cfg(unix)]
#[test]
fn a_program_written_while_others_start_runs_at_once() {
    use std::os::unix::fs::PermissionsExt;
    let folder = std::env::temp_dir().join(format!("dotori-native-busy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("made");
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let starters: Vec<_> = (0..3)
        .map(|_| {
            let done = std::sync::Arc::clone(&done);
            std::thread::spawn(move || {
                while !done.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = status(&mut command("true"));
                }
            })
        })
        .collect();
    let mut busy = 0;
    for n in 0..500 {
        let script = folder.join(format!("script-{n}"));
        writing(|| {
            std::fs::write(&script, "#!/bin/sh\nexit 0\n")?;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
        })
        .expect("written");
        match status(&mut command(&script)) {
            Err(error) if error.raw_os_error() == Some(26) => busy += 1,
            ran => assert!(ran.expect("ran").success()),
        }
    }
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    for starter in starters {
        starter.join().expect("the starter ends");
    }
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(busy, 0, "a run of a file written in writing found it busy");
}
