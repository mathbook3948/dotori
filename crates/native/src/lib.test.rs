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
fn freed_memory_goes_back_at_once_while_or_after_it_is_asked_for() {
    let delay = || {
        // ast-grep-ignore
        // SAFETY: mi_option_get takes no pointers and only reads the option.
        unsafe { libmimalloc_sys::mi_option_get(PURGE_DELAY) }
    };
    let before = delay();
    assert_ne!(before, 0, "mimalloc waits by default");
    let first = ReturningMemory::start();
    let second = ReturningMemory::start();
    assert_eq!(delay(), 0);
    drop(first);
    assert_eq!(delay(), 0, "the second still runs");
    drop(second);
    assert_eq!(delay(), before);

    return_freed_memory_at_once();
    assert_eq!(delay(), 0);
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
    let folder = dotori_testing::folder("native-busy");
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
    assert_eq!(busy, 0, "a run of a file written in writing found it busy");
}

#[cfg(windows)]
#[test]
fn a_program_started_with_pipes_alone_holds_their_ends() {
    use std::io::Read;
    use std::io::Write;
    use std::os::windows::io::FromRawHandle;

    const NAME: &str = "tests::a_program_started_with_pipes_alone_holds_their_ends";
    let ends = std::env::args().find_map(|arg| {
        let (read, write) = arg.strip_prefix("pipes-")?.split_once('-')?;
        Some((read.parse::<usize>().ok()?, write.parse::<usize>().ok()?))
    });
    if let Some((read, write)) = ends {
        // ast-grep-ignore
        // SAFETY: the test that started this program made both handles for it alone.
        let (mut heard, mut said) = unsafe {
            (
                std::fs::File::from_raw_handle(read as _),
                std::fs::File::from_raw_handle(write as _),
            )
        };
        let mut all = Vec::new();
        heard.read_to_end(&mut all).expect("read to the end");
        said.write_all(&all).expect("written back");
        std::process::exit(0);
    }
    if std::env::args().any(|arg| arg == "waits") {
        std::thread::sleep(std::time::Duration::from_secs(20));
        std::process::exit(0);
    }

    let own = std::env::current_exe().expect("this test program");
    for round in 0..8 {
        let bystanders: Vec<_> = (0..3)
            .map(|_| {
                let own = own.clone();
                std::thread::spawn(move || {
                    let mut bystander = command(&own);
                    bystander
                        .args([NAME, "--exact", "waits"])
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null());
                    spawn(&mut bystander).expect("a bystander starts")
                })
            })
            .collect();
        let mut piped = command(&own);
        piped.args([NAME, "--exact"]);
        let (mut child, mut to_child, mut from_child) =
            spawn_with_pipes(&piped, |read, write| format!("pipes-{read}-{write}").into())
                .expect("started with pipes");
        let mut bystanders: Vec<_> = bystanders
            .into_iter()
            .map(|bystander| bystander.join().expect("joined"))
            .collect();

        to_child.write_all(b"hello").expect("written");
        drop(to_child);
        let (told, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut all = Vec::new();
            let read = from_child.read_to_end(&mut all).map(|_| all);
            let _ = told.send(read);
        });
        let heard = answer.recv_timeout(std::time::Duration::from_secs(10));
        for bystander in &mut bystanders {
            let _ = bystander.kill();
            let _ = bystander.wait();
        }
        let _ = child.kill();
        let heard = heard
            .unwrap_or_else(|_| panic!("round {round}: a bystander held an end of the pipes"))
            .expect("read to the end");
        assert_eq!(heard, b"hello", "round {round}");
    }
}

#[cfg(windows)]
#[test]
fn a_program_started_with_pipes_ends_when_the_process_that_started_it_is_ended() {
    const NAME: &str =
        "tests::a_program_started_with_pipes_ends_when_the_process_that_started_it_is_ended";
    const TOLD: &str = "DOTORI_TEST_STARTED_PID";
    if std::env::args().any(|arg| arg.starts_with("pipes-")) {
        std::thread::sleep(std::time::Duration::from_secs(60));
        std::process::exit(0);
    }
    if let Ok(told) = std::env::var(TOLD) {
        let own = std::env::current_exe().expect("this test program");
        let mut piped = command(&own);
        piped.args([NAME, "--exact"]).env_remove(TOLD);
        let (child, _to, _from) =
            spawn_with_pipes(&piped, |read, write| format!("pipes-{read}-{write}").into())
                .expect("started with pipes");
        std::fs::write(&told, child.id().to_string()).expect("the id told");
        std::thread::sleep(std::time::Duration::from_secs(60));
        std::process::exit(0);
    }

    let told = dotori_testing::place("started");
    let own = std::env::current_exe().expect("this test program");
    let mut starter = command(&own);
    starter
        .args([NAME, "--exact"])
        .env(TOLD, &told)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut starter = spawn(&mut starter).expect("the starter starts");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let started: u32 = loop {
        if let Some(id) = std::fs::read_to_string(&told)
            .ok()
            .and_then(|id| id.parse().ok())
        {
            break id;
        }
        assert!(
            std::time::Instant::now() < until,
            "the starter never told its child"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    assert!(process_runs(started), "the child is not running");

    starter.kill().expect("the starter ended hard");
    let _ = starter.wait();

    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while process_runs(started) {
        assert!(
            std::time::Instant::now() < until,
            "the child outlived the process that started it"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[cfg(windows)]
#[test]
fn a_process_is_known_by_its_start_and_ended_by_its_id() {
    let mut waiting = command("powershell");
    waiting
        .args(["-NoProfile", "-Command", "Start-Sleep -Seconds 60"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut waiting = spawn(&mut waiting).expect("a waiting program");
    let id = waiting.id();
    let started = process_started(id).expect("its start");

    assert!(process_runs(id));
    assert_eq!(process_started(id), Some(started));
    end_process(id, false).expect("ended");
    let _ = waiting.wait();

    assert!(!process_runs(id));
}

#[cfg(target_os = "linux")]
#[test]
fn a_program_replaced_while_it_runs_is_the_file_now_in_its_place() {
    use std::path::Path;
    use std::path::PathBuf;
    let named = PathBuf::from("/opt/dotori/dotori (deleted)");
    let new = |path: &Path| path == Path::new("/opt/dotori/dotori");
    assert_eq!(
        in_place(named.clone(), new),
        PathBuf::from("/opt/dotori/dotori")
    );
    assert_eq!(in_place(named.clone(), |_| true), named);
    assert_eq!(in_place(named.clone(), |_| false), named);
}

#[cfg(target_os = "linux")]
#[test]
fn a_helper_is_started_from_the_image_this_process_runs() {
    let same = same_program().expect("a program");
    assert_eq!(same, std::path::Path::new("/proc/self/exe"));
    assert_eq!(
        std::fs::canonicalize(same).expect("an image"),
        std::env::current_exe().expect("this test program")
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_helper_is_named_as_the_program_in_its_place() {
    if std::env::var_os("DOTORI_TEST_NAMED").is_some() {
        println!("named {}", std::env::args().next().expect("a name"));
        return;
    }
    let mut command = same_command().expect("a command");
    assert_eq!(command.get_program(), "/proc/self/exe");
    command
        .args([
            "--exact",
            "tests::a_helper_is_named_as_the_program_in_its_place",
            "--nocapture",
        ])
        .env("DOTORI_TEST_NAMED", "1");

    let shown = output(&mut command).expect("ran");

    let named = format!("named {}", own_program().expect("a program").display());
    let shown = String::from_utf8_lossy(&shown.stdout);
    assert!(shown.contains(&named), "{shown}");
}

#[cfg(unix)]
fn hears_signals() -> bool {
    let mut asks = command("sh");
    asks.args(["-c", "kill -TERM $$; echo held back"]);
    let told = output(&mut asks).expect("sh runs");
    told.stdout.is_empty() && !told.status.success()
}

#[cfg(unix)]
#[test]
fn a_program_hears_signals_also_when_the_thread_that_started_it_held_them_back() {
    assert!(hears_signals(), "started from a common thread");
    let (first, second) = dotori_testing::holding_signals(|| (hears_signals(), hears_signals()));
    assert!(first, "started from a thread that holds signals back");
    assert!(second, "and the next one from the same thread");
}

#[cfg(target_os = "macos")]
#[test]
fn a_program_started_from_a_background_queue_of_macos_hears_signals() {
    let (tell, told) = std::sync::mpsc::channel();
    dispatch2::DispatchQueue::global_queue(dispatch2::GlobalQueueIdentifier::QualityOfService(
        dispatch2::DispatchQoS::Default,
    ))
    .exec_async(move || {
        let _ = tell.send(hears_signals());
    });
    let heard = told
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("the queue ran it");
    assert!(heard);
}
