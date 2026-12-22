use std::collections::HashMap;
use std::process::Stdio;

use super::*;

fn deaf_server() -> (tokio::process::Child, ChildStdin) {
    let mut command = tokio::process::Command::from(dotori_native::command("/bin/sleep"));
    command
        .arg("600")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = dotori_native::spawn_async(&mut command).expect("started");
    let stdin = child.stdin.take().expect("its input");
    (child, stdin)
}

fn long_call(id: u64) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "text": "x".repeat(1024 * 1024) } })
}

#[tokio::test(start_paused = true)]
async fn calls_to_a_server_that_reads_nothing_are_sent_off_at_once_and_end_when_it_counts_as_stopped()
 {
    let (_child, stdin) = deaf_server();
    let waiting: Waiting = Arc::new(std::sync::Mutex::new(Some(HashMap::new())));
    let input = Input::to(stdin, Arc::clone(&waiting));

    let mut calls = Vec::new();
    for id in 0..4 {
        let sent = Pending::send(
            id,
            true,
            &long_call(id),
            input.clone(),
            Arc::clone(&waiting),
        );
        calls.push(sent.expect("sent off"));
    }

    for mut call in calls {
        let ended = call.answer().await.expect_err("no answer");
        assert!(matches!(ended, Failure::Other(_)), "{ended:?}");
    }
    assert!(waiting.lock().expect("unpoisoned").is_none());
    let late = Pending::send(9, true, &long_call(9), input, waiting);
    assert!(matches!(late, Err(Failure::Unsent(_))));
}
