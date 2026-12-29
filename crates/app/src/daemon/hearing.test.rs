use serde_json::json;

use super::*;

#[tokio::test(start_paused = true)]
async fn the_assistant_waits_only_for_what_came_before_it_asked() {
    let caught = Caught::default();
    caught.up().await;
    caught.came();
    caught.came();
    let mut up = std::pin::pin!(caught.up());
    for handled in 0..2 {
        caught.handled.send_replace(handled);
        let early = time::timeout(Duration::from_secs(1), &mut up).await;
        assert!(early.is_err(), "went on with {handled} of 2 handled");
    }
    caught.came();
    caught.handled.send_replace(2);
    time::timeout(Duration::from_secs(1), up)
        .await
        .expect("the third came later");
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
