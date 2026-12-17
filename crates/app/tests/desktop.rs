#![allow(
    clippy::disallowed_methods,
    reason = "tests start programs as they are, with no window to keep closed"
)]

use std::process::Command;
use std::process::Stdio;

#[test]
fn the_window_reader_does_not_start_without_its_memory_cap() {
    let status = Command::new(env!("CARGO_BIN_EXE_dotori"))
        .arg("desktop")
        .env_remove("MIMALLOC_RESERVE_OS_MEMORY")
        .env_remove("MIMALLOC_DISALLOW_OS_ALLOC")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("ran");
    assert!(!status.success());
}

#[cfg(target_os = "linux")]
mod atspi {
    use std::path::PathBuf;
    use std::process::Command;
    use std::time::Duration;
    use std::time::Instant;

    use dotori_connectors::desktop::Helper;
    use dotori_desktop::Action;
    use dotori_desktop::Answer;
    use dotori_desktop::Budget;
    use dotori_desktop::Failure;
    use dotori_desktop::Request;

    fn helper() -> Helper {
        Helper {
            program: PathBuf::from(env!("CARGO_BIN_EXE_dotori")),
            args: vec![String::from("desktop")],
            limit: Duration::from_secs(20),
            memory: dotori_desktop::MEMORY,
        }
    }

    #[test]
    #[ignore = "needs a display and an accessibility bus; see docs/engineering/testing.md"]
    fn the_window_reader_lists_and_reads_a_gtk_window_with_only_the_environment_it_keeps() {
        let title = format!("dotori-helper-{}", std::process::id());
        let mut app = Command::new("python3")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../desktop/fixtures/window.py"
            ))
            .arg(&title)
            .spawn()
            .expect("the GTK window starts");
        let helper = helper();
        let started = Instant::now();
        let window = loop {
            let Answer::Windows(windows) = helper.ask(&Request::List) else {
                panic!("the windows are listed");
            };
            if let Some(window) = windows.into_iter().find(|window| window.title == title) {
                break window;
            }
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "the window shows up in the list"
            );
            std::thread::sleep(Duration::from_millis(200));
        };

        let answer = helper.ask(&Request::Read {
            window: window.id,
            budget: Budget::MOST,
        });
        let _ = app.kill();
        let _ = app.wait();

        let Answer::Read { summary, .. } = answer else {
            panic!("not a reading: {answer:?}");
        };
        assert!(
            summary
                .text
                .contains("[2] text field: Password (password, not shown)"),
            "{}",
            summary.text
        );
        assert!(!summary.text.contains("hunter2"), "{}", summary.text);
        assert_eq!(summary.refs.len(), 4);
    }

    #[test]
    #[ignore = "needs a display and an accessibility bus; see docs/engineering/testing.md"]
    fn the_window_reader_presses_a_gtk_button_and_reads_the_window_after_it() {
        let title = format!("dotori-helper-act-{}", std::process::id());
        let mut app = Command::new("python3")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../desktop/fixtures/window.py"
            ))
            .arg(&title)
            .spawn()
            .expect("the GTK window starts");
        let helper = helper();
        let started = Instant::now();
        let window = loop {
            let Answer::Windows(windows) = helper.ask(&Request::List) else {
                panic!("the windows are listed");
            };
            if let Some(window) = windows.into_iter().find(|window| window.title == title) {
                break window;
            }
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "the window shows up in the list"
            );
            std::thread::sleep(Duration::from_millis(200));
        };
        let Answer::Read { summary, .. } = helper.ask(&Request::Read {
            window: window.id.clone(),
            budget: Budget::MOST,
        }) else {
            panic!("read");
        };
        let next = summary
            .refs
            .iter()
            .find(|target| target.label == "Next")
            .cloned()
            .expect("the Next button is numbered");

        let answer = helper.ask(&Request::Act {
            window: window.id,
            program: window.program,
            target: next,
            action: Action::Press,
            budget: Budget::MOST,
        });
        let _ = app.kill();
        let _ = app.wait();

        let Answer::Acted { summary, .. } = answer else {
            panic!("not acted: {answer:?}");
        };
        assert!(
            summary.text.contains("Next was pressed"),
            "{}",
            summary.text
        );
        assert!(!summary.text.contains("hunter2"), "{}", summary.text);
    }

    #[test]
    #[ignore = "needs an X display and an accessibility bus; see docs/engineering/testing.md"]
    fn the_window_reader_captures_a_gtk_window_within_its_memory_cap() {
        let title = format!("dotori-helper-capture-{}", std::process::id());
        let mut app = Command::new("python3")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../desktop/fixtures/window.py"
            ))
            .arg(&title)
            .spawn()
            .expect("the GTK window starts");
        let helper = helper();
        let started = Instant::now();
        let window = loop {
            let Answer::Windows(windows) = helper.ask(&Request::List) else {
                panic!("the windows are listed");
            };
            if let Some(window) = windows.into_iter().find(|window| window.title == title) {
                break window;
            }
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "the window shows up in the list"
            );
            std::thread::sleep(Duration::from_millis(200));
        };
        std::thread::sleep(Duration::from_millis(500));

        let request = Request::Capture { window: window.id };
        assert_eq!(
            helper.ask(&request),
            Answer::Failed(Failure::NoCapture),
            "an X display without a compositing manager is never captured"
        );
        let mut compositor = Command::new("xcompmgr").spawn().expect("xcompmgr starts");
        let started = Instant::now();
        let answer = loop {
            let answer = helper.ask(&request);
            if answer != Answer::Failed(Failure::NoCapture)
                || started.elapsed() > Duration::from_secs(10)
            {
                break answer;
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        let _ = compositor.kill();
        let _ = compositor.wait();
        let _ = app.kill();
        let _ = app.wait();

        let Answer::Captured { window, picture } = answer else {
            panic!("not a picture: {answer:?}");
        };
        assert_eq!(window.title, title);
        assert!(picture.width > 50 && picture.height > 50);
        assert!(!picture.bytes.is_empty());
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod native {
    use std::path::PathBuf;
    use std::process::Child;
    use std::process::Command;
    use std::time::Duration;
    use std::time::Instant;

    use dotori_connectors::desktop::Helper;
    use dotori_desktop::Action;
    use dotori_desktop::Answer;
    use dotori_desktop::Budget;
    use dotori_desktop::Failure;
    use dotori_desktop::Request;
    use dotori_desktop::Summary;
    use dotori_desktop::Target;
    use dotori_desktop::Window;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../desktop/fixtures");

    fn helper() -> Helper {
        Helper {
            program: PathBuf::from(env!("CARGO_BIN_EXE_dotori")),
            args: vec![String::from("desktop")],
            limit: Duration::from_secs(20),
            memory: dotori_desktop::MEMORY,
        }
    }

    #[cfg(target_os = "windows")]
    fn fixture(title: &str, args: &[&str]) -> Child {
        let program = std::env::temp_dir().join(format!("{title}.exe"));
        let built = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "Add-Type -OutputAssembly '{}' -OutputType WindowsApplication \
                 -ReferencedAssemblies System.Windows.Forms,System.Drawing -Path '{FIXTURES}/window.cs'",
                program.display()
            ))
            .status()
            .expect("PowerShell runs");
        assert!(built.success(), "the test window builds");
        Command::new(program)
            .arg(title)
            .args(args)
            .spawn()
            .expect("the test window starts")
    }

    #[cfg(target_os = "macos")]
    fn fixture(title: &str, args: &[&str]) -> Child {
        Command::new("osascript")
            .args(["-l", "JavaScript", &format!("{FIXTURES}/window.js"), title])
            .args(args)
            .spawn()
            .expect("the test window starts")
    }

    fn listed(helper: &Helper, title: &str) -> Window {
        let started = Instant::now();
        loop {
            match helper.ask(&Request::List) {
                Answer::Windows(windows) => {
                    if let Some(window) = windows.into_iter().find(|window| window.title == title) {
                        return window;
                    }
                }
                other => panic!("the windows are not listed: {other:?}"),
            }
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "the window shows up in the list"
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn answered(helper: &Helper, request: &Request) -> Answer {
        let started = Instant::now();
        loop {
            let answer = helper.ask(request);
            if answer != Answer::Failed(Failure::Busy)
                || started.elapsed() > Duration::from_secs(30)
            {
                return answer;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn read(helper: &Helper, window: &Window) -> Summary {
        match answered(
            helper,
            &Request::Read {
                window: window.id.clone(),
                budget: Budget::MOST,
            },
        ) {
            Answer::Read { summary, .. } => summary,
            other => panic!("not read: {other:?}"),
        }
    }

    fn numbered(summary: &Summary, label: &str) -> Target {
        summary
            .refs
            .iter()
            .find(|target| target.label == label)
            .cloned()
            .unwrap_or_else(|| panic!("{label} is not numbered in:\n{}", summary.text))
    }

    fn act(helper: &Helper, window: &Window, target: Target, action: Action) -> Answer {
        answered(
            helper,
            &Request::Act {
                window: window.id.clone(),
                program: window.program.clone(),
                target,
                action,
                budget: Budget::MOST,
            },
        )
    }

    fn acted(helper: &Helper, window: &Window, answer: Answer) -> Summary {
        match answer {
            Answer::Acted { summary, .. } => summary,
            Answer::Failed(Failure::Unanswered) => read(helper, window),
            other => panic!("not acted: {other:?}"),
        }
    }

    #[test]
    fn the_window_reader_types_into_presses_and_focuses_a_native_window() {
        let title = format!("dotori-native-act-{}", std::process::id());
        let mut app = fixture(&title, &[]);
        let helper = helper();
        let window = listed(&helper, &title);
        let summary = read(&helper, &window);
        assert!(!summary.text.contains("hunter2"), "{}", summary.text);

        let typed = acted(
            &helper,
            &window,
            act(
                &helper,
                &window,
                numbered(&summary, "Email"),
                Action::SetText(String::from("주인@예시.한국")),
            ),
        );
        assert!(typed.text.contains("주인@예시.한국"), "{}", typed.text);
        let refused = act(
            &helper,
            &window,
            numbered(&typed, "Password"),
            Action::SetText(String::from("guess")),
        );
        assert_eq!(refused, Answer::Failed(Failure::Secret));
        let pressed = acted(
            &helper,
            &window,
            act(&helper, &window, numbered(&typed, "Next"), Action::Press),
        );
        assert!(
            pressed.text.contains("Next was pressed"),
            "{}",
            pressed.text
        );
        acted(
            &helper,
            &window,
            act(&helper, &window, numbered(&pressed, "Email"), Action::Focus),
        );
        let _ = app.kill();
        let _ = app.wait();
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn measure_stalled_in_parallel() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;
        use std::sync::atomic::Ordering;
        let built = fixture(&format!("dotori-native-built-{}", std::process::id()), &[]);
        let program =
            std::env::temp_dir().join(format!("dotori-native-built-{}.exe", std::process::id()));
        let mut built = built;
        let _ = built.kill();
        let _ = built.wait();
        let busy = Arc::new(AtomicBool::new(true));
        let spinners: Vec<_> = (0..2)
            .map(|_| {
                let busy = Arc::clone(&busy);
                std::thread::spawn(move || {
                    let mut n = 0u64;
                    while busy.load(Ordering::Relaxed) {
                        n = n.wrapping_mul(6364136223846793005).wrapping_add(1);
                    }
                    n
                })
            })
            .collect();
        let actor = {
            let busy = Arc::clone(&busy);
            let program = program.clone();
            std::thread::spawn(move || {
                let helper = self::helper();
                let title = format!("dotori-native-actor-{}", std::process::id());
                let mut app = Command::new(&program).arg(&title).spawn().expect("starts");
                let window = listed(&helper, &title);
                let mut log = String::new();
                while busy.load(Ordering::SeqCst) {
                    let summary = read(&helper, &window);
                    for (label, action) in [("Email", Action::Focus), ("Next", Action::Press)] {
                        let answer = act(&helper, &window, numbered(&summary, label), action);
                        if !matches!(answer, Answer::Acted { .. }) {
                            log.push_str(&format!("actor {label}: {answer:?}\n"));
                        }
                    }
                }
                let _ = app.kill();
                let _ = app.wait();
                log
            })
        };
        let started_all = Instant::now();
        let threads: Vec<_> = (0..6)
            .map(|lane| {
                let program = program.clone();
                std::thread::spawn(move || {
                    let helper = self::helper();
                    let mut log = String::new();
                    let mut round = 0;
                    while started_all.elapsed() < Duration::from_secs(420) {
                        round += 1;
                        let title = format!(
                            "dotori-native-measure-{}-{lane}-{round}",
                            std::process::id()
                        );
                        let mut app = Command::new(&program)
                            .arg(&title)
                            .arg("6000")
                            .spawn()
                            .expect("starts");
                        let window = listed(&helper, &title);
                        let marker = std::env::temp_dir().join(format!("{title}.stalled"));
                        while !marker.exists() {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        let started = Instant::now();
                        let mut seen = Vec::new();
                        loop {
                            let answer = helper.ask(&Request::Read {
                                window: window.id.clone(),
                                budget: Budget::MOST,
                            });
                            let at = started.elapsed().as_millis();
                            let kind = match answer {
                                Answer::Read { .. } => String::from("read"),
                                other => format!("{other:?}"),
                            };
                            seen.push(format!("{at}ms {kind}"));
                            if kind == "read" || started.elapsed() > Duration::from_secs(30) {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(200));
                        }
                        let odd = seen
                            .iter()
                            .any(|line| !line.ends_with("read") && !line.ends_with("Failed(Busy)"));
                        if odd {
                            log.push_str(&format!(
                                "ODD lane {lane} round {round}: {}\n",
                                seen.join(" | ")
                            ));
                        }
                        let _ = app.kill();
                        let _ = app.wait();
                    }
                    format!("{log}lane {lane}: {round} rounds\n")
                })
            })
            .collect();
        let mut report = String::new();
        for thread in threads {
            report.push_str(
                &thread
                    .join()
                    .unwrap_or_else(|_| String::from("lane panicked\n")),
            );
        }
        busy.store(false, Ordering::SeqCst);
        report.push_str(&actor.join().unwrap_or_default());
        for spinner in spinners {
            let _ = spinner.join();
        }
        panic!("MEASURE\n{report}");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn a_native_window_whose_app_does_not_answer_reads_as_busy_until_it_does() {
        let title = format!("dotori-native-stalled-{}", std::process::id());
        let mut app = fixture(&title, &["6000"]);
        let helper = helper();
        let window = listed(&helper, &title);
        let marker = std::env::temp_dir().join(format!("{title}.stalled"));
        let started = Instant::now();
        while !marker.exists() {
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "the window stalls"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        let stalled = helper.ask(&Request::Read {
            window: window.id.clone(),
            budget: Budget::MOST,
        });
        assert_eq!(stalled, Answer::Failed(Failure::Busy));
        let summary = read(&helper, &window);
        numbered(&summary, "Email");
        let _ = app.kill();
        let _ = app.wait();
    }
}
