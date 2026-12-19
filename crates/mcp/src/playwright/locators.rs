use std::time::Instant;

use serde_json::Value as Json;
use serde_json::json;
use tokio::time;

use crate::script::value::Value;
use crate::script::value::array;
use crate::script::value::from_json;
use crate::script::value::number;
use crate::script::value::string;
use crate::script::value::truthy;

use super::Driver;
use super::Need;
use super::POLL;
use super::UPLOAD_ONLY;
use super::WAIT;
use super::chained;
use super::described;
use super::get_by;
use super::locator;
use super::option;
use super::pattern;
use super::pointer_need;
use super::timeout;

impl Driver<'_> {
    pub(super) async fn locator_call(
        &self,
        chain: &[Json],
        method: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        if let Some(step) = get_by(method, args) {
            return Ok(chained(chain, step));
        }
        let first = args.first().cloned().unwrap_or(Value::Undefined);
        let options = |at: usize| args.get(at);
        let list = Json::Array(chain.to_vec());
        Ok(match method {
            "first" => chained(chain, json!({ "nth": 0 })),
            "last" => chained(chain, json!({ "nth": -1 })),
            "nth" => chained(chain, json!({ "nth": number(&first) as i64 })),
            "filter" => {
                let mut longer = chain.to_vec();
                if let Some(text) = option(Some(&first), "hasText") {
                    longer.push(json!({ "hasText": pattern(&text) }));
                }
                if let Some(text) = option(Some(&first), "hasNotText") {
                    longer.push(json!({ "hasNotText": pattern(&text) }));
                }
                if let Some(visible) = option(Some(&first), "visible") {
                    longer.push(json!({ "visible": truthy(&visible) }));
                }
                locator(Json::Array(longer))
            }
            "count" => Value::Number(
                self.pw(&format!("count({list})"))
                    .await?
                    .as_f64()
                    .unwrap_or(0.0),
            ),
            "all" => {
                let count = self
                    .pw(&format!("count({list})"))
                    .await?
                    .as_u64()
                    .unwrap_or(0);
                let made: Vec<Value> = (0..count)
                    .map(|index| chained(chain, json!({ "nth": index })))
                    .collect();
                array(made)
            }
            "allTextContents" => {
                from_json(&self.pw(&format!("read({list}, 'all', 'text')")).await?)
            }
            "allInnerTexts" => from_json(&self.pw(&format!("read({list}, 'all', 'inner')")).await?),
            "click" | "dblclick" | "tap" => {
                let need = pointer_need(options(0), Need::Click, Need::Enabled);
                let probe = self.ready(chain, need, timeout(options(0))).await?;
                let at = |name: &str| probe.get(name).and_then(Json::as_f64).unwrap_or(0.0);
                let button = option(options(0), "button")
                    .map_or_else(|| String::from("left"), |b| string(&b));
                let clicks = if method == "dblclick" {
                    2
                } else {
                    option(options(0), "clickCount")
                        .map_or(1, |n| number(&n).clamp(1.0, 3.0) as u32)
                };
                self.mouse(at("x"), at("y"), clicks, &button).await?;
                self.after_action().await?;
                Value::Undefined
            }
            "hover" => {
                let need = pointer_need(options(0), Need::Hover, Need::Visible);
                let probe = self.ready(chain, need, timeout(options(0))).await?;
                let at = |name: &str| probe.get(name).and_then(Json::as_f64).unwrap_or(0.0);
                self.page
                    .send(
                        "Input.dispatchMouseEvent",
                        json!({ "type": "mouseMoved", "x": at("x"), "y": at("y") }),
                    )
                    .await?;
                Value::Undefined
            }
            "fill" | "clear" => {
                let text = if method == "clear" {
                    String::new()
                } else {
                    string(&first)
                };
                self.ready(chain, Need::Editable, timeout(options(1)))
                    .await?;
                self.pw(&format!("focus({list}, true)")).await?;
                self.press("Delete").await?;
                self.insert(&text).await?;
                Value::Undefined
            }
            "press" => {
                self.ready(chain, Need::Attached, timeout(options(1)))
                    .await?;
                self.pw(&format!("focus({list}, false)")).await?;
                self.press(&string(&first)).await?;
                self.after_action().await?;
                Value::Undefined
            }
            "type" | "pressSequentially" => {
                self.ready(chain, Need::Editable, timeout(options(1)))
                    .await?;
                self.pw(&format!("focus({list}, false)")).await?;
                for c in string(&first).chars() {
                    self.insert(&c.to_string()).await?;
                }
                Value::Undefined
            }
            "focus" => {
                self.ready(chain, Need::Attached, timeout(options(0)))
                    .await?;
                self.pw(&format!("focus({list}, false)")).await?;
                Value::Undefined
            }
            "check" | "uncheck" | "setChecked" => {
                let wanted = match method {
                    "check" => true,
                    "uncheck" => false,
                    _ => truthy(&first),
                };
                let at = if method == "setChecked" { 1 } else { 0 };
                self.ready(chain, Need::Attached, timeout(options(at)))
                    .await?;
                let now = truthy(&self.read(chain, "checked", "", WAIT).await?);
                if now != wanted {
                    let need = pointer_need(options(at), Need::Click, Need::Enabled);
                    let probe = self.ready(chain, need, timeout(options(at))).await?;
                    let point = |name: &str| probe.get(name).and_then(Json::as_f64).unwrap_or(0.0);
                    self.mouse(point("x"), point("y"), 1, "left").await?;
                    self.after_action().await?;
                }
                Value::Undefined
            }
            "selectOption" => {
                self.ready(chain, Need::Enabled, timeout(options(1)))
                    .await?;
                let wanted: Vec<String> = match &first {
                    Value::Array(items) => items.iter().map(string).collect(),
                    Value::Object(_) => option(Some(&first), "value")
                        .or_else(|| option(Some(&first), "label"))
                        .map(|v| vec![string(&v)])
                        .unwrap_or_default(),
                    other => vec![string(other)],
                };
                let chosen = self
                    .pw(&format!("select({list}, {})", json!(wanted)))
                    .await?;
                if let Some(error) = chosen.get("error").and_then(Json::as_str) {
                    return Err(format!("{}: {error}", described(chain)));
                }
                from_json(chosen.get("value").unwrap_or(&Json::Null))
            }
            "textContent" => self.read(chain, "text", "", timeout(options(0))).await?,
            "innerText" => self.read(chain, "inner", "", timeout(options(0))).await?,
            "innerHTML" => self.read(chain, "html", "", timeout(options(0))).await?,
            "inputValue" => self.read(chain, "value", "", timeout(options(0))).await?,
            "getAttribute" => {
                self.read(chain, "attribute", &string(&first), timeout(options(1)))
                    .await?
            }
            "isVisible" | "isHidden" => {
                let probe = self.probe(chain, false).await?;
                let visible = probe.get("count").and_then(Json::as_u64) == Some(1)
                    && probe.get("visible").and_then(Json::as_bool) == Some(true);
                Value::Bool(if method == "isVisible" {
                    visible
                } else {
                    !visible
                })
            }
            "isChecked" => self.read(chain, "checked", "", timeout(options(0))).await?,
            "isEnabled" | "isDisabled" => {
                let enabled = truthy(&self.read(chain, "enabled", "", timeout(options(0))).await?);
                Value::Bool(if method == "isEnabled" {
                    enabled
                } else {
                    !enabled
                })
            }
            "isEditable" => {
                self.read(chain, "editable", "", timeout(options(0)))
                    .await?
            }
            "waitFor" => {
                let state = option(options(0), "state")
                    .map_or_else(|| String::from("visible"), |s| string(&s));
                let wait = timeout(options(0));
                match state.as_str() {
                    "visible" => drop(self.ready(chain, Need::Visible, wait).await?),
                    "attached" => drop(self.ready(chain, Need::Attached, wait).await?),
                    "hidden" | "detached" => {
                        let started = Instant::now();
                        loop {
                            let probe = self.probe(chain, false).await?;
                            let count = probe.get("count").and_then(Json::as_u64).unwrap_or(0);
                            let gone = count == 0
                                || (state == "hidden"
                                    && probe.get("visible").and_then(Json::as_bool) == Some(false));
                            if gone {
                                break;
                            }
                            if started.elapsed() >= wait {
                                return Err(format!(
                                    "{} is still there after {} ms",
                                    described(chain),
                                    wait.as_millis()
                                ));
                            }
                            time::sleep(POLL).await;
                        }
                    }
                    other => return Err(format!("unknown state `{other}`")),
                }
                Value::Undefined
            }
            "scrollIntoViewIfNeeded" => {
                self.ready(chain, Need::Visible, timeout(options(0)))
                    .await?;
                Value::Undefined
            }
            "evaluate" => self.run_in_page(Some(chain), args, false).await?,
            "evaluateAll" => self.run_in_page(Some(chain), args, true).await?,
            "screenshot" => {
                return Err(String::from(
                    "screenshots are not available; read the page instead",
                ));
            }
            "setInputFiles" | "drop" => return Err(String::from(UPLOAD_ONLY)),
            _ => return Err(format!("locators here have no `{method}`")),
        })
    }
}
