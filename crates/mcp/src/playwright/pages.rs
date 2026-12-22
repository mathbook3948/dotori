use std::time::Duration;
use std::time::Instant;

use reqwest::Url;
use serde_json::Value as Json;
use serde_json::json;
use tokio::time;

use crate::script::value::Value;
use crate::script::value::from_json;
use crate::script::value::number;
use crate::script::value::string;
use crate::script::value::truthy;

use super::CONTENT;
use super::Driver;
use super::LONGEST_WAIT;
use super::POLL;
use super::UPLOAD_ONLY;
use super::get_by;
use super::glob;
use super::locator;
use super::timeout;

impl Driver<'_> {
    pub(super) async fn page_call(&self, method: &str, args: &[Value]) -> Result<Value, String> {
        if let Some(step) = get_by(method, args) {
            return Ok(locator(Json::Array(vec![step])));
        }
        let (first, rest) = match args.split_first() {
            Some((first, rest)) => (first.clone(), rest),
            None => (Value::Undefined, args),
        };
        Ok(match method {
            "goto" => {
                let url =
                    Url::parse(&string(&first)).map_err(|error| format!("not a URL: {error}"))?;
                crate::browser::reachable(&url).await?;
                self.page.go(url.as_str()).await?;
                self.page.guard().await?;
                Value::Undefined
            }
            "reload" => {
                self.page.send("Page.reload", json!({})).await?;
                self.after_action().await?;
                Value::Undefined
            }
            "goBack" | "goForward" => {
                let step = if method == "goBack" { -1 } else { 1 };
                self.page.evaluate(&format!("history.go({step})")).await?;
                self.after_action().await?;
                Value::Undefined
            }
            "close" => {
                self.page.close().await?;
                Value::Undefined
            }
            "url" => from_json(&self.page.evaluate("location.href").await?),
            "title" => from_json(&self.page.evaluate("document.title").await?),
            "content" => {
                let html = self
                    .page
                    .evaluate("document.documentElement.outerHTML")
                    .await?;
                let html = html.as_str().unwrap_or_default();
                let cut: String = html.chars().take(CONTENT).collect();
                Value::Str(cut.into())
            }
            "waitForTimeout" => {
                let ms = number(&first).clamp(0.0, LONGEST_WAIT.as_millis() as f64);
                time::sleep(Duration::from_millis(ms as u64)).await;
                Value::Undefined
            }
            "waitForLoadState" | "waitForNavigation" => {
                self.page.settle().await?;
                Value::Undefined
            }
            "waitForURL" => {
                let wait = timeout(args.get(1));
                let started = Instant::now();
                loop {
                    let href = string(&from_json(&self.page.evaluate("location.href").await?));
                    let reached = match &first {
                        Value::Regex(regex) => truthy(&from_json(
                            &self
                                .page
                                .evaluate(&format!(
                                    "new RegExp({}, {}).test({})",
                                    json!(regex.0),
                                    json!(regex.1),
                                    json!(href)
                                ))
                                .await?,
                        )),
                        other => glob(&string(other), &href),
                    };
                    if reached {
                        break;
                    }
                    if started.elapsed() >= wait {
                        return Err(format!(
                            "the page is still at {href} after {} ms",
                            wait.as_millis()
                        ));
                    }
                    time::sleep(POLL).await;
                }
                self.page.settle().await?;
                Value::Undefined
            }
            "waitForSelector" => {
                let chain = vec![json!({ "css": string(&first) })];
                self.locator_call(&chain, "waitFor", rest).await?
            }
            "evaluate" => self.run_in_page(None, args, false).await?,
            "$eval" | "$$eval" => {
                let chain = vec![json!({ "css": string(&first) })];
                if method == "$eval" {
                    self.locator_call(&chain, "evaluate", rest).await?
                } else {
                    self.locator_call(&chain, "evaluateAll", rest).await?
                }
            }
            "screenshot" => {
                return Err(String::from(
                    "screenshots are not available; read the page instead",
                ));
            }
            "click" | "dblclick" | "fill" | "press" | "type" | "check" | "uncheck" | "hover"
            | "focus" | "selectOption" | "textContent" | "innerText" | "innerHTML"
            | "inputValue" | "getAttribute" | "isVisible" | "isHidden" | "isChecked"
            | "isEnabled" | "isDisabled" => {
                let chain = vec![json!({ "css": string(&first) })];
                self.locator_call(&chain, method, rest).await?
            }
            "setInputFiles" => return Err(String::from(UPLOAD_ONLY)),
            "__nextDialog" => from_json(&self.page.next_dialog(number(&first) as u64).await?),
            "__listenDialogs" => {
                self.page.listen_for_dialogs();
                Value::Undefined
            }
            "__unlistenDialogs" => {
                self.page.stop_listening_for_dialogs().await;
                Value::Undefined
            }
            "__answerDialog" => {
                let id = number(&first) as u64;
                let accept = args.get(1).is_some_and(truthy);
                let text = args
                    .get(2)
                    .filter(|text| !matches!(text, Value::Null | Value::Undefined))
                    .map(string);
                let by_rule = args.get(3).is_some_and(truthy);
                let answer = (!by_rule).then_some((accept, text.as_deref()));
                self.page.answer_dialog(id, answer).await?;
                Value::Undefined
            }
            _ => return Err(format!("`page.{method}` is not supported here")),
        })
    }
}
