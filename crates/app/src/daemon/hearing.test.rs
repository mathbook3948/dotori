use serde_json::json;

use super::*;

#[tokio::test(start_paused = true)]
async fn the_assistant_waits_only_for_what_came_before_it_asked() {
    let (caught, counts) = Caught::new();
    caught.up().await;
    caught.came();
    caught.came();
    let mut up = std::pin::pin!(caught.up());
    for handled in 0..2 {
        counts.send_replace(handled);
        let early = time::timeout(Duration::from_secs(1), &mut up).await;
        assert!(early.is_err(), "went on with {handled} of 2 handled");
    }
    caught.came();
    counts.send_replace(2);
    time::timeout(Duration::from_secs(1), up)
        .await
        .expect("the third came later");
}

#[tokio::test(start_paused = true)]
async fn the_assistant_does_not_wait_for_messages_nothing_handles_any_more() {
    let (caught, counts) = Caught::new();
    caught.came();
    drop(counts);
    time::timeout(Duration::from_secs(1), caught.up())
        .await
        .expect("nothing is left to wait for");
}

#[test]
fn only_giving_a_job_up_is_heard_in_its_turn() {
    let heard = |kind: &str| Heard {
        public_key: String::from("a"),
        device: String::from("a"),
        line: 1,
        message: json!({ "kind": kind }),
    };
    assert!(gives_up(&heard("released")));
    for ahead in ["leases", "agreed", "linked"] {
        assert!(!gives_up(&heard(ahead)), "{ahead}");
    }
}
