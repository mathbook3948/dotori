use crate::worded::routines::listed;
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

#[test]
fn a_phone_reads_what_a_routine_does_but_never_its_task() {
    let root = std::env::temp_dir().join(format!("dotori-routines-listed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let home = Home { root: root.clone() };
    let routines = Routines::of(&home);
    let draft = routines
        .draft_add(
            &serde_json::json!({
                "name": "아침 브리핑",
                "schedule": { "at": "08:00" },
                "description": "오늘 일정을 알려 줘요",
                "task": "tools.read_calendar로 오늘 일정을 읽어 요약해",
            }),
            0,
        )
        .expect("a routine");
    routines.save(&draft, 0).expect("saved");

    let row = &listed(&routines, None).routines[0];

    assert_eq!(row.about, "오늘 일정을 알려 줘요");
    let shown = serde_json::to_string(row).expect("worded");
    assert!(!shown.contains("read_calendar"), "{shown}");
    let _ = std::fs::remove_dir_all(&root);
}
