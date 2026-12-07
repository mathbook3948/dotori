use std::pin::pin;
use std::task::Context;
use std::task::Poll;
use std::task::Waker;

use gpui::TestAppContext;
use tokio::sync::mpsc;

use super::*;

const WELL_OVER_A_BUDGET: usize = 1_000;

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .build()
        .expect("a runtime")
}

fn taken_without_yielding(updates: &mut mpsc::UnboundedReceiver<usize>) -> usize {
    let mut cx = Context::from_waker(Waker::noop());
    let mut taken = 0;
    while let Poll::Ready(Some(_)) = pin!(updates.recv()).poll(&mut cx) {
        taken += 1;
    }
    taken
}

fn filled() -> mpsc::UnboundedReceiver<usize> {
    let (send, updates) = mpsc::unbounded_channel();
    for update in 0..WELL_OVER_A_BUDGET {
        send.send(update).expect("the receiver is open");
    }
    updates
}

#[test]
fn a_thread_outside_any_runtime_may_start_the_loop() {
    assert_eq!(may_start_here(), Ok(()));
}

#[test]
fn a_thread_inside_a_runtime_may_not_start_the_loop() {
    let runtime = runtime();

    assert!(runtime.block_on(async { may_start_here() }).is_err());
    let _inside = runtime.enter();
    assert!(may_start_here().is_err());
}

#[test]
fn outside_any_runtime_a_channel_hands_over_every_update_without_yielding() {
    let mut updates = filled();

    assert_eq!(taken_without_yielding(&mut updates), WELL_OVER_A_BUDGET);
}

#[test]
fn inside_block_on_a_channel_runs_dry_before_it_is_empty() {
    let mut updates = filled();

    let taken = runtime().block_on(async { taken_without_yielding(&mut updates) });

    assert!(
        taken < WELL_OVER_A_BUDGET,
        "inside block_on tokio's budget stops the channel after {taken} updates"
    );
}

#[gpui::test]
async fn a_task_of_the_loop_takes_every_update_a_tokio_channel_holds(cx: &mut TestAppContext) {
    assert_eq!(may_start_here(), Ok(()));
    let mut updates = filled();

    let taken = cx
        .spawn(async move |_| {
            let mut taken = 0;
            while taken < WELL_OVER_A_BUDGET && updates.recv().await.is_some() {
                taken += 1;
            }
            taken
        })
        .await;

    assert_eq!(taken, WELL_OVER_A_BUDGET);
}
