//! What `page`, its locators, `page.keyboard` and `page.mouse` do when a script calls them. Each
//! action waits for its element the way Playwright does, and refuses a locator that matches more
//! than one element.

use std::time::Duration;
use std::time::Instant;

use serde_json::Value as Json;
use serde_json::json;
use tokio::time;

use crate::browser::page::Page;
use crate::script::value::BoxFuture;
use crate::script::value::Host;
use crate::script::value::Native;
use crate::script::value::Value;
use crate::script::value::from_json;
use crate::script::value::function_source;
use crate::script::value::number;
use crate::script::value::string;
use crate::script::value::to_json;
use crate::script::value::truthy;
const LOCATOR: &str = include_str!("locator.js");
const WAIT: Duration = Duration::from_secs(5);
const LONGEST_WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(100);
const CONTENT: usize = 100_000;

pub(crate) struct Driver<'a> {
    pub(crate) page: Page<'a>,
}

fn native(kind: &'static str, data: Json) -> Value {
    Value::Native(Native { kind, data })
}

fn locator(chain: Json) -> Value {
    native("locator", chain)
}

fn chain_of(this: &Native) -> Vec<Json> {
    this.data.as_array().cloned().unwrap_or_default()
}

fn pattern(value: &Value) -> Json {
    match value {
        Value::Regex(regex) => json!({ "regex": regex.0, "flags": regex.1 }),
        other => json!(string(other)),
    }
}

fn option(options: Option<&Value>, key: &str) -> Option<Value> {
    match options {
        Some(Value::Object(fields)) => fields
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone()),
        _ => None,
    }
}

fn timeout(options: Option<&Value>) -> Duration {
    option(options, "timeout")
        .map(|ms| number(&ms))
        .filter(|ms| ms.is_finite() && *ms >= 0.0)
        .map_or(WAIT, |ms| {
            Duration::from_millis(ms as u64).min(LONGEST_WAIT)
        })
}

fn pointer_need(options: Option<&Value>, careful: Need, forced: Need) -> Need {
    if option(options, "force").is_some_and(|force| truthy(&force)) {
        forced
    } else {
        careful
    }
}

fn get_by(method: &str, args: &[Value]) -> Option<Json> {
    let first = args.first().map(pattern).unwrap_or(Json::Null);
    let options = args.get(1);
    let exact = option(options, "exact").is_some_and(|exact| truthy(&exact));
    Some(match method {
        "getByRole" => {
            let mut step = json!({ "role": string(args.first()?), "exact": exact });
            if let Some(name) = option(options, "name") {
                step["name"] = pattern(&name);
            }
            if let Some(level) = option(options, "level") {
                step["level"] = json!(number(&level));
            }
            if option(options, "includeHidden").is_some_and(|hidden| truthy(&hidden)) {
                step["includeHidden"] = json!(true);
            }
            step
        }
        "getByText" => json!({ "text": first, "exact": exact }),
        "getByLabel" => json!({ "label": first, "exact": exact }),
        "getByPlaceholder" => json!({ "placeholder": first, "exact": exact }),
        "getByTestId" => json!({ "testId": first, "exact": true }),
        "getByAltText" => json!({ "alt": first, "exact": exact }),
        "getByTitle" => json!({ "title": first, "exact": exact }),
        "locator" => json!({ "css": string(args.first()?) }),
        _ => return None,
    })
}

fn described(chain: &[Json]) -> String {
    let shown = |value: &Json| match value {
        Json::Object(regex) if regex.contains_key("regex") => format!(
            "/{}/{}",
            regex["regex"].as_str().unwrap_or_default(),
            regex["flags"].as_str().unwrap_or_default()
        ),
        other => other.to_string(),
    };
    let mut text = String::from("page");
    for step in chain {
        let Json::Object(step) = step else {
            continue;
        };
        let part = if let Some(css) = step.get("css") {
            format!("locator({})", shown(css).replace('"', "'"))
        } else if let Some(role) = step.get("role") {
            match step.get("name") {
                Some(name) => format!("getByRole({}, {{ name: {} }})", shown(role), shown(name)),
                None => format!("getByRole({})", shown(role)),
            }
        } else if let Some(nth) = step.get("nth") {
            format!("nth({nth})")
        } else if let Some((key, value)) = step.iter().find(|(key, _)| *key != "exact") {
            let call = match key.as_str() {
                "text" => "getByText",
                "label" => "getByLabel",
                "placeholder" => "getByPlaceholder",
                "testId" => "getByTestId",
                "alt" => "getByAltText",
                "title" => "getByTitle",
                "hasText" => "filter({ hasText })",
                other => other,
            };
            format!("{call}({})", shown(value))
        } else {
            continue;
        };
        text.push('.');
        text.push_str(&part);
    }
    text
}

fn chained(chain: &[Json], step: Json) -> Value {
    let mut longer = chain.to_vec();
    longer.push(step);
    locator(Json::Array(longer))
}

#[derive(Clone, Copy, PartialEq)]
enum Need {
    Attached,
    Visible,
    Enabled,
    Editable,
    Hover,
    Click,
}

impl Driver<'_> {
    async fn pw(&self, call: &str) -> Result<Json, String> {
        self.page
            .evaluate(&format!("(globalThis.__pw ??= {LOCATOR}).{call}"))
            .await
    }

    async fn probe(&self, chain: &[Json], scroll: bool) -> Result<Json, String> {
        self.pw(&format!("probe({}, {scroll})", Json::Array(chain.to_vec())))
            .await
    }

    async fn ready(&self, chain: &[Json], need: Need, wait: Duration) -> Result<Json, String> {
        let started = Instant::now();
        loop {
            let probe = self.probe(chain, need != Need::Attached).await?;
            let count = probe.get("count").and_then(Json::as_u64).unwrap_or(0);
            let flag = |name: &str| probe.get(name).and_then(Json::as_bool).unwrap_or(false);
            let covered = probe.get("covered").and_then(Json::as_str);
            let problem = match count {
                0 => Some(String::from("matches no element")),
                1 if need != Need::Attached && !flag("visible") => {
                    Some(String::from("is not visible"))
                }
                1 if matches!(need, Need::Enabled | Need::Editable | Need::Click)
                    && !flag("enabled") =>
                {
                    Some(String::from("is disabled"))
                }
                1 if need == Need::Editable && !flag("editable") => {
                    Some(String::from("does not take text"))
                }
                1 => match covered {
                    Some(cover) if matches!(need, Need::Hover | Need::Click) => {
                        Some(format!("is covered by {cover}"))
                    }
                    _ => None,
                },
                many => {
                    return Err(format!(
                        "{} matched {many} elements; use .first(), .nth(i) or a narrower locator",
                        described(chain)
                    ));
                }
            };
            match problem {
                None => return Ok(probe),
                Some(problem) if started.elapsed() >= wait => {
                    return Err(format!(
                        "{} {problem} after {} ms",
                        described(chain),
                        wait.as_millis()
                    ));
                }
                Some(_) => time::sleep(POLL).await,
            }
        }
    }

    fn closed_by(&self, sent: Result<(), String>) -> Result<(), String> {
        match sent {
            Err(_) if self.page.closed() => Ok(()),
            sent => sent,
        }
    }

    async fn mouse(&self, x: f64, y: f64, clicks: u32, button: &str) -> Result<(), String> {
        let sent = self.mouse_events(x, y, clicks, button).await;
        self.closed_by(sent)
    }

    async fn mouse_events(&self, x: f64, y: f64, clicks: u32, button: &str) -> Result<(), String> {
        self.page.pointer(x, y);
        self.page
            .send(
                "Input.dispatchMouseEvent",
                json!({ "type": "mouseMoved", "x": x, "y": y }),
            )
            .await?;
        for count in 1..=clicks {
            for kind in ["mousePressed", "mouseReleased"] {
                self.page
                    .send(
                        "Input.dispatchMouseEvent",
                        json!({ "type": kind, "x": x, "y": y, "button": button, "clickCount": count }),
                    )
                    .await?;
            }
        }
        Ok(())
    }

    async fn after_action(&self) -> Result<(), String> {
        time::sleep(Duration::from_millis(150)).await;
        self.page.settle().await?;
        if self.page.closed() {
            return Ok(());
        }
        self.page.guard().await
    }

    async fn press(&self, combo: &str) -> Result<(), String> {
        for event in key_events(combo)? {
            let sent = self.page.send("Input.dispatchKeyEvent", event).await;
            self.closed_by(sent.map(drop))?;
            if self.page.closed() {
                break;
            }
        }
        Ok(())
    }

    async fn insert(&self, text: &str) -> Result<(), String> {
        if !text.is_empty() {
            self.page
                .send("Input.insertText", json!({ "text": text }))
                .await?;
        }
        Ok(())
    }

    async fn read(
        &self,
        chain: &[Json],
        what: &str,
        arg: &str,
        wait: Duration,
    ) -> Result<Value, String> {
        self.ready(chain, Need::Attached, wait).await?;
        let read = self
            .pw(&format!(
                "read({}, {}, {})",
                Json::Array(chain.to_vec()),
                json!(what),
                json!(arg)
            ))
            .await?;
        match read.get("value") {
            Some(value) => Ok(from_json(value)),
            None => Err(format!("{} is gone", described(chain))),
        }
    }

    async fn run_in_page(
        &self,
        chain: Option<&[Json]>,
        args: &[Value],
        every: bool,
    ) -> Result<Value, String> {
        let function = args.first().ok_or("pass a function")?;
        let source = match function_source(function) {
            Some(source) => source,
            None => format!("() => ({})", string(function)),
        };
        let arg = args.get(1).map_or(Json::Null, to_json);
        let expression = match chain {
            Some(chain) => format!(
                "(globalThis.__pw ??= {LOCATOR}).call({}, {source}, {arg}, {every})",
                Json::Array(chain.to_vec())
            ),
            None => format!("({source})({arg})"),
        };
        Ok(from_json(&self.page.evaluate_once(&expression).await?))
    }
}

const UPLOAD_ONLY: &str = "files go into the page only through upload_files, which the owner \
                           allows on a card; name the file input, the button or the drop area \
                           there by its [n]";

const LEAVES_PAGE: [&str; 11] = [
    "goto",
    "close",
    "reload",
    "goBack",
    "goForward",
    "url",
    "title",
    "waitForTimeout",
    "waitForLoadState",
    "waitForNavigation",
    "waitForURL",
];
const DIALOGS: [&str; 4] = [
    "__listenDialogs",
    "__unlistenDialogs",
    "__nextDialog",
    "__answerDialog",
];
const BUILDS_LOCATOR: [&str; 8] = [
    "locator",
    "getByRole",
    "getByText",
    "getByLabel",
    "getByPlaceholder",
    "getByTestId",
    "getByAltText",
    "getByTitle",
];
const RUNS_CODE: [&str; 4] = ["evaluate", "evaluateAll", "$eval", "$$eval"];
const READS_ELEMENT: [&str; 11] = [
    "textContent",
    "innerText",
    "innerHTML",
    "inputValue",
    "getAttribute",
    "isVisible",
    "isHidden",
    "isChecked",
    "isEnabled",
    "isDisabled",
    "isEditable",
];
const READS_PAGE: [&str; 3] = ["url", "title", "content"];
const READS_LOCATOR: [&str; 8] = [
    "first",
    "last",
    "nth",
    "filter",
    "count",
    "all",
    "allTextContents",
    "allInnerTexts",
];

/// The page as a condition sees it while dotori waits on it: every call that reads the page,
/// and none that moves it, types into it or runs code in it.
pub(crate) struct Reading<'a>(pub(crate) Driver<'a>);

fn reads(this: &Native, method: &str, args: &[Value]) -> bool {
    get_by(method, args).is_some()
        || READS_ELEMENT.contains(&method)
        || match this.kind {
            "page" => READS_PAGE.contains(&method),
            "locator" => READS_LOCATOR.contains(&method),
            _ => false,
        }
}

impl Host for Reading<'_> {
    fn call<'a>(
        &'a self,
        this: &'a Native,
        method: &'a str,
        args: Vec<Value>,
    ) -> BoxFuture<'a, Result<Value, String>> {
        if !reads(this, method, &args) {
            let refused = format!(
                "`{}.{method}` is refused: a condition only reads the page",
                this.kind
            );
            return Box::pin(async move { Err(refused) });
        }
        self.0.call(this, method, args)
    }

    fn property(&self, _this: &Native, _name: &str) -> Option<Value> {
        None
    }

    fn code_done(&self) -> BoxFuture<'_, ()> {
        self.0.code_done()
    }

    fn at_once(&self, this: &Native, method: &str) -> bool {
        self.0.at_once(this, method)
    }
}

impl Host for Driver<'_> {
    fn call<'a>(
        &'a self,
        this: &'a Native,
        method: &'a str,
        args: Vec<Value>,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let quiet = get_by(method, &args).is_some()
                || match this.kind {
                    "page" => LEAVES_PAGE.contains(&method) || DIALOGS.contains(&method),
                    "locator" => matches!(method, "first" | "last" | "nth" | "filter"),
                    _ => false,
                };
            let runs_code = RUNS_CODE.contains(&method);
            if runs_code {
                self.page.touch().await?;
            } else if !quiet {
                self.page.unsealed().await?;
            }
            let done = self.dispatch(this, method, args).await;
            if runs_code {
                self.page.touch().await?;
            }
            done
        })
    }

    fn property(&self, this: &Native, name: &str) -> Option<Value> {
        match (this.kind, name) {
            ("page", "keyboard") => Some(native("keyboard", Json::Null)),
            ("page", "mouse") => Some(native("mouse", Json::Null)),
            _ => None,
        }
    }
    fn code_done(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.page.stop_dialogs())
    }

    fn at_once(&self, this: &Native, method: &str) -> bool {
        BUILDS_LOCATOR.contains(&method)
            || match this.kind {
                "page" => matches!(method, "url" | "__listenDialogs" | "__unlistenDialogs"),
                "locator" => matches!(method, "first" | "last" | "nth" | "filter"),
                _ => false,
            }
    }
}

impl Driver<'_> {
    async fn dispatch(
        &self,
        this: &Native,
        method: &str,
        args: Vec<Value>,
    ) -> Result<Value, String> {
        {
            match this.kind {
                "page" => self.page_call(method, &args).await,
                "locator" => self.locator_call(&chain_of(this), method, &args).await,
                "keyboard" => {
                    let first = args.first().map(string).unwrap_or_default();
                    match method {
                        "press" => self.press(&first).await?,
                        "type" | "insertText" => self.insert(&first).await?,
                        "down" | "up" => return Err(String::from("use keyboard.press")),
                        _ => return Err(format!("`keyboard.{method}` is not supported here")),
                    }
                    if method == "press" {
                        self.after_action().await?;
                    }
                    Ok(Value::Undefined)
                }
                "mouse" => {
                    let at = |index: usize| args.get(index).map_or(0.0, number);
                    match method {
                        "click" => {
                            self.mouse(at(0), at(1), 1, "left").await?;
                            self.after_action().await?;
                        }
                        "move" => {
                            self.page
                                .send(
                                    "Input.dispatchMouseEvent",
                                    json!({ "type": "mouseMoved", "x": at(0), "y": at(1) }),
                                )
                                .await?;
                        }
                        "wheel" => {
                            self.page
                                .send(
                                    "Input.dispatchMouseEvent",
                                    json!({ "type": "mouseWheel", "x": 100, "y": 100, "deltaX": at(0), "deltaY": at(1) }),
                                )
                                .await?;
                            time::sleep(Duration::from_millis(200)).await;
                        }
                        _ => return Err(format!("`mouse.{method}` is not supported here")),
                    }
                    Ok(Value::Undefined)
                }
                other => Err(format!("{other} has no `{method}`")),
            }
        }
    }
}

/// Whether `url` matches `pattern` as Playwright reads a URL glob: `**` stands for anything,
/// `*` for anything but a slash, and the rest must match exactly.
pub(crate) fn glob(pattern: &str, url: &str) -> bool {
    fn from(pattern: &[char], url: &[char]) -> bool {
        match pattern {
            [] => url.is_empty(),
            ['*', '*', rest @ ..] => (0..=url.len()).any(|skip| from(rest, &url[skip..])),
            ['*', rest @ ..] => (0..=url.len())
                .take_while(|skip| *skip == 0 || url[skip - 1] != '/')
                .any(|skip| from(rest, &url[skip..])),
            [first, rest @ ..] => url.first() == Some(first) && from(rest, &url[1..]),
        }
    }
    let pattern: Vec<char> = pattern.chars().collect();
    let url: Vec<char> = url.chars().collect();
    from(&pattern, &url)
}

mod keys;
mod locators;
mod pages;

pub(crate) use keys::key_events;

#[cfg(test)]
#[path = "playwright.test.rs"]
mod tests;
