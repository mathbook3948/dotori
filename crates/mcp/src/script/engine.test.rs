use std::sync::Mutex;

use super::*;
use crate::script::value::function_source;

struct Fake {
    calls: Mutex<Vec<String>>,
}

impl Host for Fake {
    fn call<'a>(
        &'a self,
        this: &'a Native,
        method: &'a str,
        args: Vec<Value>,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let first = args.first().map(string).unwrap_or_default();
            self.calls
                .lock()
                .expect("unpoisoned")
                .push(format!("{}.{method}({first})", this.kind));
            match (this.kind, method) {
                ("page", "locator" | "getByRole") => Ok(Value::Native(Native {
                    kind: "locator",
                    data: json!(first),
                })),
                ("page", "title") => Ok(Value::Str(Arc::from("Shop"))),
                ("page", "url") => Ok(Value::Str(Arc::from("https://shop.test/"))),
                ("page", "slowUrl") => {
                    time::sleep(Duration::from_millis(300)).await;
                    Ok(Value::Str(Arc::from("https://shop.test/")))
                }
                ("page", "evaluate") => Ok(Value::Str(Arc::from(
                    function_source(&args[0]).unwrap_or_default(),
                ))),
                ("page", "regex") => Ok(Value::Str(Arc::from(match &args[0] {
                    Value::Regex(regex) => format!("{}|{}", regex.0, regex.1),
                    _ => String::from("not a regex"),
                }))),
                ("locator", "first") => Ok(Value::Native(this.clone())),
                ("locator", "textContent") => Ok(Value::Str(Arc::from("text"))),
                ("locator", "count") => {
                    time::sleep(Duration::from_millis(100)).await;
                    Ok(Value::Number(2.0))
                }
                ("locator" | "keyboard", "click" | "press") => Ok(Value::Undefined),
                (kind, method) => Err(format!("`{kind}.{method}` is not supported here")),
            }
        })
    }

    fn property(&self, this: &Native, name: &str) -> Option<Value> {
        match (this.kind, name) {
            ("page", "keyboard") => Some(Value::Native(Native {
                kind: "keyboard",
                data: Json::Null,
            })),
            _ => None,
        }
    }

    fn at_once(&self, _: &Native, method: &str) -> bool {
        matches!(
            method,
            "locator" | "getByRole" | "first" | "url" | "slowUrl" | "broken"
        )
    }
}

fn fake() -> Fake {
    Fake {
        calls: Mutex::new(Vec::new()),
    }
}

fn home() -> Native {
    Native {
        kind: "page",
        data: Json::Null,
    }
}

async fn run_code(code: &str) -> Result<Outcome, String> {
    run(code, &fake(), home()).await
}

#[tokio::test]
async fn ordinary_javascript_runs_and_logs_and_returns() {
    let code = "const a = 1, b = 2; const o = { x: 1, y: [1, { z: 2 }] }; \
        class K { constructor(v) { this.v = v; } get d() { return this.v * 2; } } \
        const { x, y: [, { z }] } = o; const keys = []; for (const k in o) keys.push(k); \
        console.log('hi', a, [1, 'two'], { k: 'v' }); \
        await new Promise((r) => setTimeout(r, 20)); \
        return { sum: a + b + x + z, keys, spread: [...keys, ...[9]], d: new K(4).d, \
        s: 'axxb'.replace(/x/g, 'y') };";
    let outcome = run_code(code).await.expect("ran");
    assert_eq!(
        outcome.logs,
        vec![String::from("hi 1 [1,\"two\"] {\"k\":\"v\"}")]
    );
    assert_eq!(
        outcome.value.as_deref(),
        Some(r#"{"sum":6,"keys":["x","y"],"spread":["x","y",9],"d":8,"s":"ayyb"}"#)
    );
}

#[tokio::test]
async fn natives_are_proxies_that_reach_the_host() {
    let code = "const loc = page.getByRole('button', { name: /Go/ }); \
        await loc.click(); \
        const [n, t] = await Promise.all([loc.count(), page.locator('p').textContent()]); \
        await page.keyboard.press('Enter'); \
        const src = await page.evaluate((a) => a + 1, 5); \
        const same = await loc; \
        return [n, t, src, typeof same, await page.title()];";
    let outcome = run_code(code).await.expect("ran");
    assert_eq!(
        outcome.value.as_deref(),
        Some(r#"[2,"text","(a) => a + 1","object","Shop"]"#)
    );
}

#[tokio::test]
async fn what_playwright_answers_at_once_is_a_value_not_a_promise() {
    let code = "const where = 'at ' + page.url(); \
        const first = page.locator('a').first(); \
        let error; try { page.broken(); } catch (e) { error = e.message; } \
        return [where, typeof first.then, await first.textContent(), error];";
    let outcome = run_code(code).await.expect("ran");
    assert_eq!(
        outcome.value.as_deref(),
        Some(
            r#"["at https://shop.test/","undefined","text","`page.broken` is not supported here"]"#
        )
    );
}

#[tokio::test]
async fn waiting_on_the_browser_does_not_count_as_running_too_long() {
    let code = "let n = 0; for (let i = 0; i < 18; i++) { if (page.slowUrl()) n++; } return n;";
    let outcome = run_code(code).await.expect("ran");
    assert_eq!(outcome.value.as_deref(), Some("18"));
}

#[tokio::test]
async fn an_unknown_method_reaches_the_host_and_its_error_comes_back() {
    let error = run_code("await page.$$('a');").await.expect_err("refused");
    assert_eq!(error, "Uncaught Error: `page.$$` is not supported here");
    let error = run_code("console.log('before'); throw new TypeError('bad');")
        .await
        .expect_err("thrown");
    assert_eq!(error, "before\n\nUncaught TypeError: bad");
}

#[tokio::test]
async fn a_regex_reaches_the_host_as_a_regex() {
    let outcome = run_code("return await page.regex(/a+/gi);")
        .await
        .expect("ran");
    assert_eq!(outcome.value.as_deref(), Some("a+|gi"));
}

#[tokio::test]
async fn a_loop_that_never_ends_is_stopped() {
    let started = Instant::now();
    let error = run_code("while (true) {}").await.expect_err("stopped");
    assert!(error.contains("was stopped"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(15), "took too long");
}

#[tokio::test]
async fn code_that_does_not_parse_is_refused() {
    let error = run_code("const = ;").await.expect_err("refused");
    assert!(error.starts_with("the code does not parse"), "{error}");
}

#[tokio::test]
async fn a_promise_nothing_settles_is_reported() {
    let error = run_code("await new Promise(() => {});")
        .await
        .expect_err("stuck");
    assert!(error.contains("nothing will settle"), "{error}");
}

#[tokio::test]
async fn a_call_that_is_not_awaited_still_finishes() {
    let host = fake();
    let outcome = run("page.locator('a').click(); return 1;", &host, home())
        .await
        .expect("ran");
    assert_eq!(outcome.value.as_deref(), Some("1"));
    assert_eq!(
        host.calls.lock().expect("unpoisoned").as_slice(),
        ["page.locator(a)", "locator.click()"]
    );
}

#[tokio::test]
async fn a_script_that_eats_memory_is_stopped() {
    let error =
        run_code("const keep = []; while (true) keep.push('x'.repeat(1 << 20) + keep.length);")
            .await
            .expect_err("stopped");
    assert!(error.contains("memory"), "{error}");
}

#[tokio::test]
async fn an_object_that_holds_itself_logs_as_circular() {
    let code = "const a = { n: 1 }; a.x = a; a.y = a; a.z = [a]; console.log(a); return a;";
    let outcome = run_code(code).await.expect("ran");
    let shown = r#"{"n":1,"x":"[Circular]","y":"[Circular]","z":["[Circular]"]}"#;
    assert_eq!(outcome.logs, vec![String::from(shown)]);
    assert_eq!(outcome.value.as_deref(), Some(shown));
}
