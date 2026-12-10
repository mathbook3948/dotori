use super::*;

fn shell(script: &str, limit: Duration) -> Helper {
    Helper {
        program: PathBuf::from("/bin/sh"),
        args: vec![String::from("-c"), script.to_owned()],
        limit,
        memory: dotori_desktop::MEMORY,
    }
}

fn failure(answer: Answer) -> String {
    match answer {
        Answer::Failed(Failure::Other(why)) => why,
        other => panic!("not a failure: {other:?}"),
    }
}

fn alive(pid: &str) -> bool {
    std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", pid.trim()])
        .output()
        .is_ok_and(|shown| {
            let state = String::from_utf8_lossy(&shown.stdout);
            !state.trim().is_empty() && !state.trim().starts_with('Z')
        })
}

#[test]
fn the_helper_gets_the_request_and_its_answer_comes_back() {
    let helper = shell(
        r#"read request; case "$request" in '"List"') printf '{"Windows":[{"id":"7","app":"Terminal","program":"/usr/bin/xterm","pid":3,"title":"~","focused":true}]}\n';; *) printf '{"Failed":"Gone"}\n';; esac"#,
        Duration::from_secs(10),
    );

    let answer = helper.ask(&Request::List);

    let Answer::Windows(windows) = answer else {
        panic!("not windows: {answer:?}");
    };
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].app, "Terminal");
}

#[test]
fn a_helper_that_runs_out_of_time_is_ended_with_what_it_started() {
    let folder = std::env::temp_dir().join(format!("dotori-desktop-helper-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("folder");
    let started = folder.join("started");
    let helper = shell(
        &format!("sleep 60 & echo $! > '{}'; sleep 60", started.display()),
        Duration::from_millis(500),
    );

    let begun = Instant::now();
    let why = failure(helper.ask(&Request::List));

    assert!(why.contains("took longer than"), "{why}");
    assert!(begun.elapsed() < Duration::from_secs(10));
    let pid = std::fs::read_to_string(&started).expect("the helper started a process");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!alive(&pid), "what the helper started is ended too");
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_helper_that_answers_what_cannot_be_read_is_stopped_at_once() {
    let helper = shell("echo 'not json'; sleep 60", Duration::from_secs(60));

    let begun = Instant::now();
    let why = failure(helper.ask(&Request::List));

    assert!(why.contains("could not be read"), "{why}");
    assert!(begun.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_helper_that_answers_more_than_an_answer_may_hold_is_stopped() {
    let helper = shell(
        "printf '{\"Failed\":{\"Other\":\"'; head -c 20000000 /dev/zero | tr '\\0' a; sleep 60",
        Duration::from_secs(60),
    );

    let begun = Instant::now();
    let why = failure(helper.ask(&Request::List));

    assert!(why.contains("could not be read"), "{why}");
    assert!(begun.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_helper_that_cannot_start_says_so() {
    let helper = Helper {
        program: PathBuf::from("/no/such/program"),
        args: Vec::new(),
        limit: Duration::from_secs(1),
        memory: dotori_desktop::MEMORY,
    };
    assert!(failure(helper.ask(&Request::List)).contains("could not start"));
}

#[test]
fn the_helper_starts_with_the_memory_cap_and_without_dotoris_environment() {
    let helper = shell(
        r#"read request; printf '{"Failed":{"Other":"%s %s %s"}}\n' "$MIMALLOC_DISALLOW_OS_ALLOC" "${CARGO:-none}" "${HOME:-none}""#,
        Duration::from_secs(10),
    );

    assert_eq!(failure(helper.ask(&Request::List)), "1 none none");
}
