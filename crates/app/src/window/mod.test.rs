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
