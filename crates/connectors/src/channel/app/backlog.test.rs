use super::*;

fn reply_at(text: &str, at: i64) -> String {
    serde_json::to_string(&ToWindow::Reply {
        text: text.to_owned(),
        files: Vec::new(),
        at,
        before_card: false,
    })
    .expect("json")
}

fn decided(id: u64) -> String {
    serde_json::to_string(&ToWindow::Decided { id, ok: true }).expect("json")
}

#[test]
fn lines_from_another_pc_go_in_by_time_with_their_untimed_followers() {
    let ours = VecDeque::from([reply_at("a", 10), reply_at("c", 30), reply_at("e", 50)]);
    let theirs = vec![
        reply_at("a", 10),
        reply_at("b", 20),
        decided(7),
        reply_at("d", 30),
        reply_at("f", 60),
    ];

    let lines = merged(&ours, theirs);

    assert_eq!(
        lines,
        [
            reply_at("a", 10),
            reply_at("b", 20),
            decided(7),
            reply_at("c", 30),
            reply_at("d", 30),
            reply_at("e", 50),
            reply_at("f", 60),
        ]
    );
}

#[test]
fn merging_keeps_only_the_last_lines_a_backlog_holds() {
    let ours: VecDeque<String> = (0..BACKLOG)
        .map(|n| reply_at(&format!("ours {n}"), 100 + n as i64))
        .collect();

    let older = merged(&ours, vec![reply_at("long ago", 1)]);
    let newer = merged(&ours, vec![reply_at("just now", 10_000)]);

    assert_eq!(older, ours);
    assert_eq!(newer.len(), BACKLOG);
    assert_eq!(newer.back(), Some(&reply_at("just now", 10_000)));
}
