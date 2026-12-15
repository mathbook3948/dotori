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
    fn fixture(title: &str) -> Child {
        let program =
            std::env::temp_dir().join(format!("dotori-window-{}.exe", std::process::id()));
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
            .spawn()
            .expect("the test window starts")
    }

    #[cfg(target_os = "macos")]
    fn fixture(title: &str) -> Child {
        Command::new("osascript")
            .args(["-l", "JavaScript", &format!("{FIXTURES}/window.js"), title])
            .spawn()
            .expect("the test window starts")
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
        helper.ask(&Request::Act {
            window: window.id.clone(),
            program: window.program.clone(),
            target,
            action,
            budget: Budget::MOST,
        })
    }

    fn acted(answer: Answer) -> Summary {
        match answer {
            Answer::Acted { summary, .. } => summary,
            other => panic!("not acted: {other:?}"),
        }
    }

    #[test]
    fn the_window_reader_types_into_presses_and_focuses_a_native_window() {
        let title = format!("dotori-native-act-{}", std::process::id());
        let mut app = fixture(&title);
        let helper = helper();
        let started = Instant::now();
        let window = loop {
            match helper.ask(&Request::List) {
                Answer::Windows(windows) => {
                    if let Some(window) = windows.into_iter().find(|window| window.title == title) {
                        break window;
                    }
                }
                other => panic!("the windows are not listed: {other:?}"),
            }
            assert!(
                started.elapsed() < Duration::from_secs(30),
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
        assert!(!summary.text.contains("hunter2"), "{}", summary.text);

        let typed = acted(act(
            &helper,
            &window,
            numbered(&summary, "Email"),
            Action::SetText(String::from("주인@예시.한국")),
        ));
        assert!(typed.text.contains("주인@예시.한국"), "{}", typed.text);
        let refused = act(
            &helper,
            &window,
            numbered(&typed, "Password"),
            Action::SetText(String::from("guess")),
        );
        assert_eq!(refused, Answer::Failed(Failure::Secret));
        let pressed = acted(act(
            &helper,
            &window,
            numbered(&typed, "Next"),
            Action::Press,
        ));
        assert!(
            pressed.text.contains("Next was pressed"),
            "{}",
            pressed.text
        );
        acted(act(
            &helper,
            &window,
            numbered(&pressed, "Email"),
            Action::Focus,
        ));
        let _ = app.kill();
        let _ = app.wait();
    }

    #[test]
    fn measure_native_window_reader() {
        let helper = helper();
        let mut log = String::new();
        for round in 0..30 {
            let title = format!("dotori-measure-{}-{round}", std::process::id());
            let spawned = Instant::now();
            let mut app = fixture(&title);
            let started = Instant::now();
            let mut lists = 0;
            let window = loop {
                lists += 1;
                if let Answer::Windows(windows) = helper.ask(&Request::List)
                    && let Some(window) = windows.into_iter().find(|window| window.title == title)
                {
                    break window;
                }
                std::thread::sleep(Duration::from_millis(200));
            };
            let listed = started.elapsed();
            let mut line = format!(
                "round {round}: build+spawn {:?}, listed after {listed:?} ({lists} lists), focused={}",
                started - spawned,
                window.focused
            );
            let t = Instant::now();
            let read = helper.ask(&Request::Read {
                window: window.id.clone(),
                budget: Budget::MOST,
            });
            line.push_str(&format!(", read {:?}", t.elapsed()));
            match read {
                Answer::Read { summary, .. } => {
                    line.push_str(&format!(
                        " ok refs={:?}",
                        summary
                            .refs
                            .iter()
                            .map(|r| r.label.clone())
                            .collect::<Vec<_>>()
                    ));
                    let mut last = summary;
                    for (label, action) in [
                        ("Email", Action::SetText(String::from("a@b.c"))),
                        ("Next", Action::Press),
                        ("Email", Action::Focus),
                    ] {
                        let Some(target) = last.refs.iter().find(|t| t.label == label).cloned()
                        else {
                            line.push_str(&format!("\n  no {label} in:\n{}", last.text));
                            break;
                        };
                        let t = Instant::now();
                        match act(&helper, &window, target, action) {
                            Answer::Acted { summary, .. } => {
                                line.push_str(&format!(", {label} ok {:?}", t.elapsed()));
                                last = summary;
                            }
                            other => {
                                line.push_str(&format!(
                                    "\n  {label} FAILED {:?}: {other:?}\n  read text was:\n{}",
                                    t.elapsed(),
                                    last.text
                                ));
                                break;
                            }
                        }
                    }
                }
                other => {
                    line.push_str(&format!(" FAILED: {other:?}"));
                    let t = Instant::now();
                    let again = helper.ask(&Request::Read {
                        window: window.id.clone(),
                        budget: Budget::MOST,
                    });
                    line.push_str(&format!(
                        "\n  read again after {:?}: {}",
                        t.elapsed(),
                        match again {
                            Answer::Read { .. } => String::from("ok"),
                            other => format!("{other:?}"),
                        }
                    ));
                }
            }
            eprintln!("{line}");
            log.push_str(&line);
            log.push('\n');
            let _ = app.kill();
            let _ = app.wait();
        }
        panic!("MEASURE\n{log}");
    }
}
