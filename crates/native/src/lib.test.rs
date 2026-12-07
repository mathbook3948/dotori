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
fn keeping_out_of_the_dock_is_refused_off_the_main_thread_where_macos_has_a_dock() {
    let kept = std::thread::spawn(keep_out_of_dock)
        .join()
        .expect("the thread ends");
    if cfg!(target_os = "macos") {
        assert!(kept.is_err(), "only the main thread may change the Dock");
    } else {
        assert!(kept.is_ok(), "nothing to do here");
    }
}
