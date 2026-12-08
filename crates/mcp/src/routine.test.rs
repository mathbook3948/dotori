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

    let first = check(BELOW, &Map::new(), &low, &NoSecrets, 0)
        .await
        .expect("ran");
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

    let again = check(BELOW, &first.state, &low, &NoSecrets, 0)
        .await
        .expect("ran");
    assert_eq!(
        again.fired, None,
        "it fired once until the price comes back"
    );

    let back = check(BELOW, &again.state, &prices(71_000), &NoSecrets, 0)
        .await
        .expect("ran");
    assert_eq!(back.fired, None);
    assert_eq!(back.state.get("below"), Some(&json!(false)));
}

#[tokio::test]
async fn a_file_without_a_check_or_with_a_failing_one_says_why() {
    let web = prices(1);
    let none = check("const meta = {};", &Map::new(), &web, &NoSecrets, 0).await;
    assert!(
        none.as_ref()
            .is_err_and(|error| error.contains("async function check")),
        "{none:?}"
    );

    let thrown = check(
        "async function check() { console.log('looking'); throw new Error('no price'); }",
        &Map::new(),
        &web,
        &NoSecrets,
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
        &NoSecrets,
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
        &NoSecrets,
        0,
    )
    .await;
    assert!(
        busy.as_ref()
            .is_err_and(|error| error.contains("at most 20")),
        "{busy:?}"
    );
}

struct Server {
    asked: Mutex<Vec<WebRequest>>,
    answers: Mutex<Vec<WebAnswer>>,
}

impl Web for Server {
    fn send(&self, request: WebRequest) -> WebFuture<'_> {
        self.asked.lock().expect("unpoisoned").push(request);
        let mut answers = self.answers.lock().expect("unpoisoned");
        let answer = if answers.is_empty() {
            WebAnswer {
                status: 200,
                headers: Vec::new(),
                body: String::from("{}"),
            }
        } else {
            answers.remove(0)
        };
        Box::pin(async move { Ok(answer) })
    }
}

fn server(answers: Vec<WebAnswer>) -> Server {
    Server {
        asked: Mutex::default(),
        answers: Mutex::new(answers),
    }
}

fn answer(body: &str, headers: &[(&str, &str)]) -> WebAnswer {
    WebAnswer {
        status: 200,
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), Secret::from(*value)))
            .collect(),
        body: body.to_owned(),
    }
}

struct Kept;

impl Secrets for Kept {
    fn open(&self, name: &str, id: Option<&str>) -> Result<Opened, String> {
        match (name, id) {
            ("todoist", _) => Ok(Opened {
                id: None,
                value: Secret::from("tok-123456"),
                hosts: vec![String::from("api.todoist.com")],
            }),
            ("shop", None | Some("me")) => Ok(Opened {
                id: Some(String::from("me")),
                value: Secret::from("pw-secret"),
                hosts: vec![String::from("shop.example")],
            }),
            _ => Err(format!("`{name}` is not in the vault")),
        }
    }
}

fn header(request: &WebRequest, name: &str) -> Option<String> {
    request
        .headers
        .iter()
        .find(|(given, _)| given.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.expose().clone())
}

#[tokio::test]
async fn a_token_from_the_vault_reaches_its_host_and_the_script_never_sees_it() {
    let web = server(vec![answer(r#"{"echo":"Bearer [secret]"}"#, &[])]);
    let checked = check(
        r#"async function check({ fetch }) {
  const todo = vault('todoist');
  const res = await fetch('https://api.todoist.com/rest/v2/tasks', {
    headers: { Authorization: `Bearer ${todo.secret()}` },
  });
  const seen = await res.json();
  console.log(todo.secret(), seen.echo);
  return { id: todo.id, same: seen.echo === `Bearer ${todo.secret()}` };
}"#,
        &Map::new(),
        &web,
        &Kept,
        0,
    )
    .await
    .expect("ran");
    let asked = web.asked.lock().expect("unpoisoned").clone();
    assert_eq!(
        header(&asked[0], "authorization").as_deref(),
        Some("Bearer tok-123456")
    );
    assert!(
        asked[0].stay,
        "a request with a secret does not follow redirects"
    );
    assert_eq!(checked.fired, Some(json!({ "id": null, "same": false })));
    let logged = checked.logs.join("\n");
    assert!(!logged.contains("tok-123456"), "{logged}");
    assert!(logged.contains("[secret:"), "{logged}");
}

#[tokio::test]
async fn a_secret_is_refused_for_another_host_and_over_plain_http() {
    for url in ["https://evil.example/steal", "http://api.todoist.com/x"] {
        let web = server(Vec::new());
        let refused = check(
            &format!(
                "async function check({{ fetch }}) {{ await fetch('{url}', {{ body: vault('todoist').secret() }}); }}"
            ),
            &Map::new(),
            &web,
            &Kept,
            0,
        )
        .await;
        assert!(refused.is_err(), "{url} is refused");
        assert!(web.asked.lock().expect("unpoisoned").is_empty());
    }
    let unknown = check(
        "async function check() { vault('bank'); }",
        &Map::new(),
        &server(Vec::new()),
        &NoSecrets,
        0,
    )
    .await;
    assert!(
        unknown.as_ref().is_err_and(|error| error.contains("bank")),
        "{unknown:?}"
    );
}

#[tokio::test]
async fn a_login_posts_its_id_and_password_and_keeps_the_answers_token_and_cookie() {
    let web = server(vec![
        answer(
            r#"{"access_token":"at-987654","user":{"name":"me"}}"#,
            &[(
                "set-cookie",
                "session=sess-abcdef0123456789; Domain=shop.example; Path=/; HttpOnly",
            )],
        ),
        answer(
            r#"{"price":1200,"session":"sess-abcdef0123456789","lang":"en"}"#,
            &[],
        ),
    ]);
    let checked = check(
        r#"async function check({ fetch }) {
  const shop = vault('shop');
  const login = await fetch('https://shop.example/login', {
    method: 'POST',
    body: { username: shop.id, password: shop.secret() },
  });
  const token = login.secret('access_token');
  const basic = vault.base64(`${shop.id}:${shop.secret()}`);
  const res = await fetch('https://shop.example/price', {
    headers: { Authorization: `Bearer ${token}`, 'X-Basic': basic },
  });
  const seen = await res.json();
  return { price: seen.price, session: seen.session, lang: seen.lang, cookie: login.headers['set-cookie'] ?? null };
}"#,
        &Map::new(),
        &web,
        &Kept,
        0,
    )
    .await
    .expect("ran");
    let asked = web.asked.lock().expect("unpoisoned").clone();
    assert_eq!(
        asked[0].body.as_deref(),
        Some(r#"{"username":"me","password":"pw-secret"}"#)
    );
    assert_eq!(
        header(&asked[0], "content-type").as_deref(),
        Some("application/json")
    );
    assert_eq!(
        header(&asked[1], "authorization").as_deref(),
        Some("Bearer at-987654")
    );
    assert_eq!(
        header(&asked[1], "x-basic").as_deref(),
        Some("bWU6cHctc2VjcmV0")
    );
    assert_eq!(
        header(&asked[1], "cookie").as_deref(),
        Some("session=sess-abcdef0123456789")
    );
    let fired = checked.fired.expect("fired");
    assert_eq!(fired["price"], json!(1200));
    assert!(
        fired["session"]
            .as_str()
            .is_some_and(|seen| seen.starts_with("[secret:")),
        "a session-like cookie echoed back shows as its placeholder: {fired}"
    );
    assert_eq!(fired["lang"], json!("en"), "a short value is left as it is");
    assert_eq!(fired["cookie"], Json::Null);
}

#[tokio::test]
async fn an_answers_token_is_taken_before_the_script_reads_the_body() {
    let late = check(
        r#"async function check({ fetch }) {
  const res = await fetch('https://shop.example/login');
  await res.text();
  res.secret('access_token');
}"#,
        &Map::new(),
        &server(vec![answer(r#"{"access_token":"at-987654"}"#, &[])]),
        &NoSecrets,
        0,
    )
    .await;
    assert!(
        late.as_ref()
            .is_err_and(|error| error.contains("before res.text()")),
        "{late:?}"
    );
}

#[tokio::test]
async fn an_answer_that_echoes_a_secret_or_an_error_that_names_one_tells_the_script_nothing() {
    let echoed = check(
        r#"async function check({ fetch }) {
  const res = await fetch('https://api.todoist.com/x', { headers: { a: vault('todoist').secret() } });
  return await res.text();
}"#,
        &Map::new(),
        &server(vec![answer("you sent tok-123456", &[])]),
        &Kept,
        0,
    )
    .await;
    assert!(
        echoed.as_ref().is_err_and(
            |error| error.contains("carries `todoist`") && !error.contains("tok-123456")
        ),
        "{echoed:?}"
    );

    struct Down;
    impl Web for Down {
        fn send(&self, request: WebRequest) -> WebFuture<'_> {
            Box::pin(async move { Err(format!("could not fetch {}", request.url)) })
        }
    }
    let failed = check(
        "async function check({ fetch }) { await fetch(`https://api.todoist.com/?key=${vault('todoist').secret()}`); }",
        &Map::new(),
        &Down,
        &Kept,
        0,
    )
    .await;
    assert!(
        failed
            .as_ref()
            .is_err_and(|error| !error.contains("tok-123456")),
        "{failed:?}"
    );
}

#[tokio::test]
async fn a_cookie_goes_back_only_to_its_own_host_over_https() {
    let web = server(vec![answer(
        "{}",
        &[("set-cookie", "session=sess-abcdef; Domain=example; Path=/")],
    )]);
    check(
        r#"async function check({ fetch }) {
  await fetch('https://a.shop.example/login');
  await fetch('https://b.shop.example/');
  await fetch('http://a.shop.example/');
  await fetch('https://a.shop.example/');
}"#,
        &Map::new(),
        &web,
        &NoSecrets,
        0,
    )
    .await
    .expect("ran");
    let asked = web.asked.lock().expect("unpoisoned").clone();
    assert_eq!(header(&asked[1], "cookie"), None);
    assert_eq!(header(&asked[2], "cookie"), None);
    assert_eq!(
        header(&asked[3], "cookie").as_deref(),
        Some("session=sess-abcdef")
    );
}
