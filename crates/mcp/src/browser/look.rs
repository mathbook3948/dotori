//! One look at a page dotori waits on: whether the condition the model gave holds there now.

use std::sync::Arc;
use std::time::Duration;

use reqwest::Url;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::Tab;
use crate::fetch;
use crate::playwright::Driver;
use crate::playwright::Reading;
use crate::script;
use crate::script::value::Native;
use crate::script::value::truthy;

use super::Browser;
use super::SHOWN;
use super::page::Page;

const LOOK_WAIT: Duration = Duration::from_secs(30);

/// What one look at a watched page found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "look", rename_all = "snake_case")]
pub enum Look {
    /// The condition holds, on the page as `page` shows it.
    Met {
        page: String,
    },
    NotYet,
    /// The condition could not be told: its code threw, or made a call that does not read.
    Faulty {
        why: String,
    },
}

impl Look {
    /// The look a call of the wait tool returned, when `text` is one.
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

/// What a wait watches, as the model gave it.
pub(super) struct Watched<'a> {
    pub(super) url: Url,
    until: &'a str,
    reload: bool,
}

impl<'a> Watched<'a> {
    pub(super) fn parse(arguments: &'a Value) -> Result<Self, String> {
        let url = arguments
            .get("url")
            .and_then(Value::as_str)
            .ok_or("`url` is required")?;
        let url = Url::parse(url).map_err(|error| format!("not a URL: {error}"))?;
        let until = arguments
            .get("until")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|until| !until.is_empty())
            .ok_or("`until` is required")?;
        let reload = arguments
            .get("reload")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok(Self { url, until, reload })
    }
}

impl Browser {
    /// Looks once at the page `watched` names, in `tab`, which holds nothing else. A tab that
    /// is new, as after the browser started again or moved to this PC, opens the address first.
    pub(super) async fn look(&self, tab: &Tab, watched: &Watched<'_>) -> Result<String, String> {
        let (running, own) = self.open(tab).await?;
        let _acting = own.acting.lock().await;
        let page = Page::own(&running, &own);
        let at = page.evaluate("location.href").await?;
        if at.as_str() == Some("about:blank") {
            page.go(watched.url.as_str()).await?;
        } else if watched.reload {
            page.send("Page.reload", json!({})).await?;
            page.settle().await?;
        }
        page.guard().await?;
        self.locked_here(&page).await?;
        let reading = Reading(Driver {
            page: Page {
                running: &running,
                tab: &own,
                window: Arc::clone(&page.window),
            },
        });
        let home = Native {
            kind: "page",
            data: Value::Null,
        };
        let told = script::engine::evaluate(watched.until, &reading, vec![("page", home)]);
        let look = match time::timeout(LOOK_WAIT, told).await {
            Ok(Ok((_, Ok(value)))) if truthy(&value) => Look::Met {
                page: fetch::window(&page.snapshot().await?, 0, SHOWN),
            },
            Ok(Ok((_, Ok(_)))) => Look::NotYet,
            Ok(Ok((_, Err(why)))) => Look::Faulty { why },
            Ok(Err(error)) => return Err(error),
            Err(_) => Look::Faulty {
                why: format!(
                    "the condition did not finish within {} seconds",
                    LOOK_WAIT.as_secs()
                ),
            },
        };
        serde_json::to_string(&look).map_err(|error| error.to_string())
    }
}
