use std::sync::Mutex;

use super::*;

struct Prices {
    asked: Mutex<Vec<WebRequest>>,
    price: u32,
}

impl Web for Prices {
    fn send(&self, request: WebRequest) -> WebFuture<'_> {
        self.asked.lock().expect("unpoisoned").push(request);
        let price = self.price;
        Box::pin(async move {
            Ok(WebAnswer {
                status: 200,
                headers: vec![(
                    String::from("content-type"),
                    Secret::from("application/json"),
                )],
                body: format!(r#"{{"price": {price}}}"#),
            })
        })
    }
}

fn prices(price: u32) -> Prices {
    Prices {
        asked: Mutex::default(),
        price,
    }
}

const BELOW: &str = r#"
const meta = { name: "삼성전자 알림" };

async function check({ fetch, state }) {
  const answer = await fetch("https://quotes.example/005930", { headers: { "x-key": "k" } });
  const { price } = await answer.json();
  if (price >= 70000) { state.set("below", false); return; }
  if (state.get("below")) return;
  state.set("below", true);
  console.log("below at", price);
  return { price, threshold: 70000 };
}
"#;

#[tokio::test]
async fn a_check_fires_once_with_what_it_returns_and_keeps_its_state() {
    let low = prices(68_900);

    let first = check(BELOW, &Map::new(), &low, 0).await.expect("ran");
    assert_eq!(
        first.fired,
        Some(json!({ "price": 68900, "threshold": 70000 }))
    );
    assert_eq!(first.state.get("below"), Some(&json!(true)));
    assert_eq!(first.logs, vec![String::from("below at 68900")]);
    let asked = low.asked.lock().expect("unpoisoned").clone();
    assert_eq!(asked[0].url, "https://quotes.example/005930");
    assert_eq!(asked[0].method, "GET");
    assert_eq!(
        asked[0].headers,
        vec![(String::from("x-key"), Secret::from("k"))]
    );

    let again = check(BELOW, &first.state, &low, 0).await.expect("ran");
    assert_eq!(
        again.fired, None,
        "it fired once until the price comes back"
    );

    let back = check(BELOW, &again.state, &prices(71_000), 0)
        .await
        .expect("ran");
    assert_eq!(back.fired, None);
    assert_eq!(back.state.get("below"), Some(&json!(false)));
}

#[tokio::test]
async fn a_file_without_a_check_or_with_a_failing_one_says_why() {
    let web = prices(1);
    let none = check("const meta = {};", &Map::new(), &web, 0).await;
    assert!(
        none.as_ref()
            .is_err_and(|error| error.contains("async function check")),
        "{none:?}"
    );

    let thrown = check(
        "async function check() { console.log('looking'); throw new Error('no price'); }",
        &Map::new(),
        &web,
        0,
    )
    .await;
    assert_eq!(
        thrown,
        Err(String::from("looking\n\nUncaught Error: no price"))
    );
}

#[tokio::test]
async fn a_check_sees_the_time_it_runs_at() {
    let fired = check(
        "async function check({ now }) { return now.toISOString(); }",
        &Map::new(),
        &prices(1),
        1_700_000_000_000,
    )
    .await
    .expect("ran");
    assert_eq!(fired.fired, Some(json!("2023-11-14T22:13:20.000Z")));
}

#[tokio::test]
async fn a_check_fetches_only_so_many_times() {
    let busy = check(
        "async function check({ fetch }) { for (let i = 0; i < 30; i++) await fetch('https://a.example/'); }",
        &Map::new(),
        &prices(1),
        0,
    )
    .await;
    assert!(
        busy.as_ref()
            .is_err_and(|error| error.contains("at most 20")),
        "{busy:?}"
    );
}
