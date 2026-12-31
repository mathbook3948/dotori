use std::net::Ipv4Addr;

use super::*;

fn from(last: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(192, 0, 2, last))
}

async fn leaves(guest: &Guest) -> bool {
    time::timeout(Duration::from_millis(10), guest.asked_to_leave())
        .await
        .is_ok()
}

#[tokio::test(start_paused = true)]
async fn an_address_that_holds_too_many_takes_no_place_of_another() {
    let guests = Guests::new(4, 1);
    let other = guests.enter(from(2)).await.expect("room");
    other.waits();
    let _busy = guests.enter(from(1)).await.expect("room");
    assert!(guests.enter(from(1)).await.is_none());
    assert!(!leaves(&other).await);
}

#[tokio::test(start_paused = true)]
async fn a_full_house_asks_an_idle_one_of_another_address_to_leave() {
    let guests = Guests::new(2, 2);
    let idle = guests.enter(from(2)).await.expect("room");
    idle.waits();
    let _busy = guests.enter(from(3)).await.expect("room");
    let (entered, ()) = tokio::join!(guests.enter(from(1)), async {
        idle.asked_to_leave().await;
        drop(idle);
    });
    assert!(entered.is_some());
}
