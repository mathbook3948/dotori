use gpui::px;

use super::*;

#[test]
fn a_window_closes_once_dotori_it_saw_running_stops() {
    let mut seen = false;

    assert!(!dotori_stopped(&mut seen, false), "never seen running");
    assert!(!dotori_stopped(&mut seen, true));
    assert!(!dotori_stopped(&mut seen, true));
    assert!(dotori_stopped(&mut seen, false));
}

#[test]
fn a_launch_asks_for_a_window_by_its_own_name() {
    for which in [Which::Chat, Which::Settings, Which::Onboarding] {
        assert_eq!(Which::named(which.name()), Some(which));
    }
    assert_eq!(Which::named("terminal"), None);
}

#[gpui::test]
fn every_window_opens_once_in_this_process_however_often_it_is_asked_for(
    cx: &mut gpui::TestAppContext,
) {
    let root = std::env::temp_dir().join(format!("dotori-windows-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a folder");
    let home = Home { root: root.clone() };

    cx.update(|cx| {
        cx.set_global(Windows::new(home, |_| {}, QUIET));
        show(Which::Chat, cx);
        show(Which::Chat, cx);
    });
    cx.run_until_parked();

    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_settings_open_in_the_chat_window_rather_than_a_window_of_their_own(
    cx: &mut gpui::TestAppContext,
) {
    let root = std::env::temp_dir().join(format!("dotori-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a folder");
    let home = Home { root: root.clone() };
    let settings_shown = |cx: &mut gpui::TestAppContext| {
        cx.update(|cx| {
            let window = cx.windows()[0];
            window
                .update(cx, |root, _, cx| {
                    root.downcast::<ChatView>()
                        .expect("the chat")
                        .read(cx)
                        .settings
                        .is_some()
                })
                .expect("the window is open")
        })
    };

    cx.update(|cx| {
        cx.set_global(Windows::new(home, |_| {}, QUIET));
        show(Which::Chat, cx);
    });
    cx.run_until_parked();
    assert!(!settings_shown(cx), "the chat opens on the conversation");

    cx.update(|cx| show(Which::Settings, cx));
    cx.run_until_parked();

    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
    assert!(settings_shown(cx), "the chat window turned to its settings");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn once_the_last_window_closes_the_process_opens_no_other(cx: &mut gpui::TestAppContext) {
    let root = std::env::temp_dir().join(format!("dotori-closing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a folder");
    let home = Home { root: root.clone() };
    cx.update(|cx| {
        cx.set_global(Windows::new(home, |_| {}, QUIET));
        assert_eq!(show(Which::Chat, cx), Shown::Yes);
    });
    cx.run_until_parked();

    let window = cx.update(|cx| cx.windows()[0]);
    window
        .update(cx, |_, window, _| window.remove_window())
        .expect("the chat is open");
    cx.run_until_parked();

    cx.update(|cx| {
        assert!(closed(cx), "no window is left");
        assert_eq!(show(Which::Settings, cx), Shown::Closing);
        assert!(cx.windows().is_empty(), "the ending process opened nothing");
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_launch_told_the_windows_are_closing_reaches_the_process_that_comes_next() {
    let root = std::env::temp_dir().join(format!("dotori-next-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a folder");
    let home = Home { root: root.clone() };
    let held = Opener::Windows
        .take(&home)
        .expect("the first process holds the lock");
    let answering = |shown: Shown| {
        let (asked, mut asks) = mpsc::unbounded_channel::<front::Ask>();
        let front = Front::open(&home, asked).expect("listens");
        std::thread::spawn(move || {
            while let Some(ask) = asks.blocking_recv() {
                ask.answer(shown);
            }
        });
        front
    };
    let closing = answering(Shown::Closing);
    let launch = {
        let home = home.clone();
        std::thread::spawn(move || take_or_hand_over(&home, Which::Chat))
    };

    // ast-grep-ignore: window-tests-move-the-clock
    std::thread::sleep(Duration::from_millis(100));
    drop(closing);
    let _next = answering(Shown::Yes);

    let handed = launch.join().expect("the launch ends");
    assert!(
        matches!(handed, Ok(None)),
        "the next process shows the window, so the launch opens none"
    );
    drop(held);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn each_window_opens_again_at_the_size_it_was_left(cx: &mut gpui::TestAppContext) {
    let root = std::env::temp_dir().join(format!("dotori-reopen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a folder");
    let home = Home { root: root.clone() };
    let resized = size(px(1100.), px(760.));
    let open = |which: Which, cx: &mut gpui::TestAppContext| {
        cx.update(|cx| assert_eq!(show(which, cx), Shown::Yes));
        cx.run_until_parked();
        cx.update(|cx| cx.global::<Windows>().open[&which.window()])
    };
    let size_of = |handle: AnyWindowHandle, cx: &mut gpui::TestAppContext| {
        handle
            .update(cx, |_, window, _| window.window_bounds().get_bounds().size)
            .expect("open")
    };
    cx.update(|cx| cx.set_global(Windows::new(home, |_| {}, QUIET)));

    let chat = open(Which::Chat, cx);
    let onboarding = open(Which::Onboarding, cx);
    let first = size_of(onboarding, cx);
    cx.simulate_window_resize(chat, resized);
    cx.run_until_parked();
    chat.update(cx, |_, window, _| window.remove_window())
        .expect("the chat is open");
    cx.run_until_parked();
    cx.update(|cx| assert!(!closed(cx), "the onboarding is still open"));

    let chat = open(Which::Chat, cx);
    assert_eq!(size_of(chat, cx), resized);
    assert_eq!(
        size_of(onboarding, cx),
        first,
        "the onboarding keeps its own size"
    );
    let _ = std::fs::remove_dir_all(&root);
}

const QUIET: Dial = Dial {
    link: |_| {
        let (_, updates) = mpsc::unbounded_channel();
        let (say, _) = mpsc::unbounded_channel();
        Link { updates, say }
    },
    screen: |_| {
        let (_, seen) = mpsc::unbounded_channel();
        let (send, _) = mpsc::unbounded_channel();
        ScreenLink { seen, send }
    },
};

fn connected() -> (Link, link::Update) {
    let (_sent, updates) = mpsc::unbounded_channel();
    let (say, _said) = mpsc::unbounded_channel();
    (Link { updates, say }, link::Update::Connected)
}

fn onboarding_open(name: &str, cx: &mut gpui::TestAppContext) -> (PathBuf, AnyWindowHandle) {
    let root = std::env::temp_dir().join(format!("dotori-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a folder");
    let home = Home { root: root.clone() };
    cx.update(|cx| {
        cx.set_global(Windows::new(home, |_| {}, QUIET));
        assert_eq!(show(Which::Onboarding, cx), Shown::Yes);
    });
    cx.run_until_parked();
    let handle = cx.update(|cx| cx.global::<Windows>().open[&Kind::Onboarding]);
    (root, handle)
}

#[gpui::test]
fn a_finished_onboarding_window_becomes_the_chat_window(cx: &mut gpui::TestAppContext) {
    let (root, handle) = onboarding_open("onboarded", cx);

    handle
        .update(cx, |_, window, cx| swap_to_chat(connected(), window, cx))
        .expect("the onboarding is open");
    cx.run_until_parked();

    cx.update(|cx| {
        assert!(cx.windows() == vec![handle], "no other window opened");
        let open = &cx.global::<Windows>().open;
        assert!(open.get(&Kind::Chat) == Some(&handle));
        assert!(!open.contains_key(&Kind::Onboarding));
    });
    let shown = handle
        .update(cx, |root, _, _| root.downcast::<ChatView>().is_ok())
        .expect("the window stays open");
    assert!(shown, "the window shows the chat");
    cx.update(|cx| assert_eq!(show(Which::Chat, cx), Shown::Yes));
    assert_eq!(
        cx.update(|cx| cx.windows().len()),
        1,
        "asking for the chat raises it"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_chat_already_open_takes_over_from_the_finished_onboarding(cx: &mut gpui::TestAppContext) {
    let (root, onboarding) = onboarding_open("onboarded-beside", cx);
    cx.update(|cx| assert_eq!(show(Which::Chat, cx), Shown::Yes));
    cx.run_until_parked();
    let chat = cx.update(|cx| cx.global::<Windows>().open[&Kind::Chat]);

    onboarding
        .update(cx, |_, window, cx| swap_to_chat(connected(), window, cx))
        .expect("the onboarding is open");
    cx.run_until_parked();

    cx.update(|cx| {
        assert!(cx.windows() == vec![chat], "the onboarding closed");
        assert!(!closed(cx), "the chat stays");
        assert!(cx.global::<Windows>().open.get(&Kind::Chat) == Some(&chat));
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn opening_dotori_again_during_first_run_shows_the_onboarding_not_the_chat() {
    let root = std::env::temp_dir().join(format!("dotori-reopened-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let home = Home { root: root.clone() };
    let store = PcStore::new(&home);

    first_run::write(&store, first_run::FirstRun::At(first_run::Step::Welcome)).expect("written");
    assert_eq!(reopened(&home), Which::Onboarding);
    first_run::write(&store, first_run::FirstRun::Done).expect("written");
    assert_eq!(reopened(&home), Which::Chat);
    let _ = std::fs::remove_dir_all(&root);
}
