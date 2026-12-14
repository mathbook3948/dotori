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
        cx.set_global(Windows::new(home, |_| {}));
        show(Which::Chat, cx);
        show(Which::Settings, cx);
        show(Which::Chat, cx);
        show(Which::Settings, cx);
    });
    cx.run_until_parked();

    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn once_the_last_window_closes_the_process_opens_no_other(cx: &mut gpui::TestAppContext) {
    let root = std::env::temp_dir().join(format!("dotori-closing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a folder");
    let home = Home { root: root.clone() };
    cx.update(|cx| {
        cx.set_global(Windows::new(home, |_| {}));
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
    let held = Exclusive::take(&home.windows_lock()).expect("the first process holds the lock");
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
        cx.update(|cx| cx.global::<Windows>().open[&which])
    };
    let size_of = |handle: AnyWindowHandle, cx: &mut gpui::TestAppContext| {
        handle
            .update(cx, |_, window, _| window.window_bounds().get_bounds().size)
            .expect("open")
    };
    cx.update(|cx| cx.set_global(Windows::new(home, |_| {})));

    let chat = open(Which::Chat, cx);
    let settings = open(Which::Settings, cx);
    let first = size_of(settings, cx);
    cx.simulate_window_resize(chat, resized);
    cx.run_until_parked();
    chat.update(cx, |_, window, _| window.remove_window())
        .expect("the chat is open");
    cx.run_until_parked();
    cx.update(|cx| assert!(!closed(cx), "settings is still open"));

    let chat = open(Which::Chat, cx);
    assert_eq!(size_of(chat, cx), resized);
    assert_eq!(size_of(settings, cx), first, "settings keeps its own size");
    let _ = std::fs::remove_dir_all(&root);
}
