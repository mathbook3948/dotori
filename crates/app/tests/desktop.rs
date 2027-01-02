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
    #[cfg(target_os = "macos")]
    use std::io::BufRead;
    #[cfg(target_os = "macos")]
    use std::io::BufReader;
    use std::path::PathBuf;
    use std::process::Child;
    use std::process::Command;
    #[cfg(target_os = "macos")]
    use std::process::Stdio;
    use std::sync::Mutex;
    use std::sync::MutexGuard;
    #[cfg(target_os = "macos")]
    use std::sync::mpsc;
    use std::time::Duration;
    use std::time::Instant;

    use dotori_connectors::desktop::Helper;
    use dotori_core::lock::locked;
    use dotori_desktop::Action;
    use dotori_desktop::Answer;
    use dotori_desktop::Budget;
    use dotori_desktop::Failure;
    use dotori_desktop::Key;
    use dotori_desktop::Request;
    use dotori_desktop::Spot;
    use dotori_desktop::Summary;
    use dotori_desktop::Target;
    use dotori_desktop::Window;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../desktop/fixtures");

    #[cfg(target_os = "macos")]
    const OPENS: Duration = Duration::from_secs(120);

    static SCREEN: Mutex<()> = Mutex::new(());

    struct WindowApp(Child);

    impl Drop for WindowApp {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    struct Fixture {
        _app: WindowApp,
        _screen: MutexGuard<'static, ()>,
    }

    fn fixture(title: &str, args: &[&str]) -> Fixture {
        let screen = locked(&SCREEN);
        Fixture {
            _app: started(title, args),
            _screen: screen,
        }
    }

    fn helper() -> Helper {
        Helper {
            program: PathBuf::from(env!("CARGO_BIN_EXE_dotori")),
            args: vec![String::from("desktop")],
            limit: Duration::from_secs(20),
            memory: dotori_desktop::MEMORY,
        }
    }

    #[cfg(target_os = "windows")]
    fn started(title: &str, args: &[&str]) -> WindowApp {
        let program = std::env::temp_dir().join(format!("{title}.exe"));
        let built = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "Add-Type -OutputAssembly '{}' -OutputType WindowsApplication \
                 -ReferencedAssemblies System.Windows.Forms,System.Drawing,Accessibility -Path '{FIXTURES}/window.cs'",
                program.display()
            ))
            .status()
            .expect("PowerShell runs");
        assert!(built.success(), "the test window builds");
        WindowApp(
            Command::new(program)
                .arg(title)
                .args(args)
                .spawn()
                .expect("the test window starts"),
        )
    }

    #[cfg(target_os = "macos")]
    fn started(title: &str, args: &[&str]) -> WindowApp {
        let mut app = WindowApp(
            Command::new("osascript")
                .args(["-l", "JavaScript", &format!("{FIXTURES}/window.js"), title])
                .args(args)
                .stdout(Stdio::piped())
                .spawn()
                .expect("the test window starts"),
        );
        let output = app.0.stdout.take().expect("piped");
        let (says, said) = mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let read = BufReader::new(output).read_line(&mut line);
            let _ = says.send(read.map(|_| line));
        });
        let line = said
            .recv_timeout(OPENS)
            .expect("the test window neither opened nor ended")
            .expect("read from the test window");
        assert_eq!(line, "shown\n", "the test window opens");
        app
    }

    fn listed(helper: &Helper, title: &str) -> Window {
        let started = Instant::now();
        loop {
            let titles: Vec<String> = match helper.ask(&Request::List) {
                Answer::Windows(windows) => {
                    if let Some(window) = windows.iter().find(|window| window.title == title) {
                        return window.clone();
                    }
                    windows.into_iter().map(|window| window.title).collect()
                }
                other => panic!("the windows are not listed: {other:?}"),
            };
            let waited = started.elapsed();
            assert!(
                waited < Duration::from_secs(30),
                "the window shows up in the list: {waited:?} passed, and the list has {titles:?}"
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
        let _app = fixture(&title, &[]);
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
    }

    #[test]
    fn the_window_reader_presses_enter_in_a_native_text_field() {
        let title = format!("dotori-native-key-{}", std::process::id());
        let _app = fixture(&title, &[]);
        let helper = helper();
        let window = listed(&helper, &title);
        let summary = read(&helper, &window);
        let typed = acted(
            &helper,
            &window,
            act(
                &helper,
                &window,
                numbered(&summary, "Email"),
                Action::SetText(String::from("안녕")),
            ),
        );

        let entered = acted(
            &helper,
            &window,
            act(
                &helper,
                &window,
                numbered(&typed, "Email"),
                Action::PressKey(Key::Enter),
            ),
        );

        assert!(
            entered.text.contains("Enter was pressed in 안녕"),
            "{}",
            entered.text
        );
    }

    #[test]
    fn the_window_reader_double_clicks_a_chat_open_in_a_native_window() {
        let title = format!("dotori-native-open-{}", std::process::id());
        let _app = fixture(&title, &[]);
        let helper = helper();
        let window = listed(&helper, &title);
        let summary = read(&helper, &window);
        let opened = acted(
            &helper,
            &window,
            act(
                &helper,
                &window,
                numbered(&summary, "Book club"),
                Action::DoubleClick,
            ),
        );
        assert!(
            opened.text.contains("Book club was opened"),
            "{}",
            opened.text
        );
    }

    fn magenta_spot(helper: &Helper, window: &Window) -> (Spot, dotori_desktop::Around) {
        let picture = match answered(
            helper,
            &Request::Capture {
                window: window.id.clone(),
            },
        ) {
            Answer::Captured { picture, .. } => picture,
            other => panic!("not a picture: {other:?}"),
        };
        let pixels = image::load_from_memory(&picture.bytes)
            .expect("decodes")
            .into_rgb8();
        let magenta: Vec<(u32, u32)> = pixels
            .enumerate_pixels()
            .filter(|(_, _, pixel)| pixel.0[0] > 200 && pixel.0[1] < 90 && pixel.0[2] > 200)
            .map(|(x, y, _)| (x, y))
            .collect();
        assert!(!magenta.is_empty(), "the spot shows in the picture");
        let count = magenta.len() as u64;
        let (x, y) = magenta.iter().fold((0u64, 0u64), |(x, y), (across, down)| {
            (x + u64::from(*across), y + u64::from(*down))
        });
        let spot = Spot {
            frame: picture.frame,
            width: picture.width,
            height: picture.height,
            x: u32::try_from(x / count).expect("fits"),
            y: u32::try_from(y / count).expect("fits"),
        };
        let around = dotori_desktop::around(&picture, spot.x, spot.y).expect("around");
        (spot, around)
    }

    #[test]
    fn the_window_reader_clicks_a_point_of_a_native_window_picture() {
        let title = format!("dotori-native-spot-{}", std::process::id());
        let _app = fixture(&title, &[]);
        let helper = helper();
        let window = listed(&helper, &title);
        let (spot, around) = magenta_spot(&helper, &window);
        let clicked = acted(
            &helper,
            &window,
            answered(
                &helper,
                &Request::Click {
                    window: window.id.clone(),
                    program: window.program.clone(),
                    spot,
                    around: around.clone(),
                    times: 1,
                    budget: Budget::MOST,
                },
            ),
        );
        assert!(
            clicked.text.contains("The spot got 1 click"),
            "{}",
            clicked.text
        );
        let moved = Spot {
            frame: dotori_desktop::Frame {
                x: spot.frame.x + 7,
                ..spot.frame
            },
            ..spot
        };
        assert_eq!(
            answered(
                &helper,
                &Request::Click {
                    window: window.id.clone(),
                    program: window.program.clone(),
                    spot: moved,
                    around,
                    times: 1,
                    budget: Budget::MOST,
                },
            ),
            Answer::Failed(Failure::Moved)
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn the_window_reader_brings_a_covered_window_forward_before_clicking() {
        let pid = std::process::id();
        let back_title = format!("dotori-native-covered-back-{pid}");
        let front_title = format!("dotori-native-covered-front-{pid}");
        let top_title = format!("dotori-native-covered-top-{pid}");
        let _back = fixture(&back_title, &["normal"]);
        let helper = helper();
        let back = listed(&helper, &back_title);

        let _front = started(&front_title, &["normal"]);
        let front = listed(&helper, &front_title);
        let front_summary = read(&helper, &front);

        let (spot, around) = magenta_spot(&helper, &back);
        let clicked = acted(
            &helper,
            &back,
            answered(
                &helper,
                &Request::Click {
                    window: back.id.clone(),
                    program: back.program.clone(),
                    spot,
                    around: around.clone(),
                    times: 2,
                    budget: Budget::MOST,
                },
            ),
        );
        assert!(
            clicked.text.contains("The spot got 2 click"),
            "{}",
            clicked.text
        );

        let opened = acted(
            &helper,
            &front,
            act(
                &helper,
                &front,
                numbered(&front_summary, "Book club"),
                Action::DoubleClick,
            ),
        );
        assert!(
            opened.text.contains("Book club was opened"),
            "{}",
            opened.text
        );

        let _top = started(&top_title, &[]);
        let top = listed(&helper, &top_title);
        let _ = read(&helper, &top);
        let blocked = answered(
            &helper,
            &Request::Click {
                window: back.id.clone(),
                program: back.program.clone(),
                spot,
                around,
                times: 1,
                budget: Budget::MOST,
            },
        );
        assert!(
            matches!(blocked, Answer::Failed(Failure::NoAction(_))),
            "a topmost window still covers the target: {blocked:?}"
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn the_window_reader_clicks_a_button_whose_accessibility_answers_without_acting() {
        let title = format!("dotori-native-drawn-{}", std::process::id());
        let _app = fixture(&title, &[]);
        let helper = helper();
        let window = listed(&helper, &title);
        let summary = read(&helper, &window);
        let clicked = acted(
            &helper,
            &window,
            act(&helper, &window, numbered(&summary, "Send"), Action::Press),
        );
        assert!(
            clicked.text.contains("Send was clicked"),
            "{}",
            clicked.text
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn a_native_window_whose_app_does_not_answer_reads_as_busy_until_it_does() {
        let title = format!("dotori-native-stalled-{}", std::process::id());
        let _app = fixture(&title, &["6000"]);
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
    }
}
