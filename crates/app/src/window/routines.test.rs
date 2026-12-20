use gpui::TestAppContext;

use super::*;

#[gpui::test]
fn a_failure_shows_even_when_no_routine_is_left(cx: &mut TestAppContext) {
    let root = std::env::temp_dir().join(format!(
        "dotori-routines-view-failed-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    let home = Home { root: root.clone() };
    let (view, cx) = cx.add_window_view(|_, cx| RoutinesView::new(&home, ScrollHandle::new(), cx));
    view.update(cx, |view, cx| {
        view.failed = Some(String::from("could not remove it"));
        cx.notify();
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("routines-empty").is_some());
    assert!(cx.debug_bounds("routines-failed").is_some());
    let _ = std::fs::remove_dir_all(&root);
}
