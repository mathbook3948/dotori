//! The browser tools the model calls, each one action on the shared browser, and the footprint
//! each call leaves.

use std::sync::Arc;
use std::time::Duration;

use dotori_core::clock::now_ms;
use dotori_core::tool::Told;
use dotori_core::tool::ToolName;
use reqwest::Url;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::Tab;
use crate::Tool;
use crate::ToolFuture;
use crate::card::Kept;
use crate::fetch;
use crate::playwright::Driver;
use crate::script;
use crate::script::value::Native;
use crate::skills;
use crate::trail;
use crate::trail::Footprint;

use super::ASK;
use super::Browser;
use super::FILL;
use super::FILL_LOGIN;
use super::Pick;
use super::READ;
use super::RUN;
use super::SHOWN;
use super::UPLOAD;
use super::WAIT;
use super::card_waiting;
use super::events::window_closed;
use super::look::Watched;
use super::owner_holds;
use super::page::Page;
use super::tabs::Answered;
use super::tabs::OpenTab;

const RUN_WAIT: Duration = Duration::from_secs(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Run,
    Read,
    Ask,
    Fill,
    LogIn,
    Upload,
    Wait,
}

const ACTIONS: [Action; 7] = [
    Action::Run,
    Action::Read,
    Action::Ask,
    Action::Fill,
    Action::LogIn,
    Action::Upload,
    Action::Wait,
];

impl Action {
    fn owner_only(self) -> bool {
        match self {
            Self::Run | Self::Read => false,
            Self::Ask | Self::Fill | Self::LogIn | Self::Upload | Self::Wait => true,
        }
    }
}

/// One of the browser tools, all driving the same browser.
#[derive(Debug)]
pub struct BrowserTool {
    browser: Arc<Browser>,
    action: Action,
}

impl BrowserTool {
    async fn act(&self, tab: Tab, arguments: Value) -> Result<String, String> {
        let main = tab == Tab::Main;
        let done = match self.action {
            Action::Fill => self.browser.fill(arguments).await,
            Action::LogIn => self.browser.log_in(&tab, Pick::of(&tab), arguments).await,
            Action::Upload => self.browser.upload(arguments).await,
            Action::Wait => match (&tab, Watched::parse(&arguments)) {
                (Tab::Main, _) => Err(String::from(
                    "a page is watched in a tab of its own, never in the main session's",
                )),
                (Tab::Run(_), Ok(watched)) => match super::events::reachable(&watched.url).await {
                    Ok(()) => self.browser.look(&tab, &watched).await,
                    Err(error) => Err(error),
                },
                (Tab::Run(_), Err(error)) => Err(error),
            },
            Action::Run | Action::Read | Action::Ask => self.drive(tab, arguments).await,
        };
        let told = |text: String| {
            if main {
                self.browser.told_with_news(text)
            } else {
                text
            }
        };
        match done {
            Ok(text) => self.browser.released(&text, &[]).map(told),
            Err(error) => Err(told(
                self.browser
                    .released(&error, &[])
                    .unwrap_or_else(|withheld| withheld),
            )),
        }
    }

    async fn drive(&self, tab: Tab, arguments: Value) -> Result<String, String> {
        if self.action == Action::Ask {
            let reason = arguments
                .get("reason")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|reason| !reason.is_empty())
                .ok_or("`reason` is required")?;
            return Ok(self.browser.ask_owner(reason).await);
        }
        let start = match arguments.get("start_index") {
            None => 0,
            Some(start) => start
                .as_u64()
                .and_then(|start| usize::try_from(start).ok())
                .ok_or("`start_index` must be a whole number from 0")?,
        };
        let open = match (self.action, arguments.get("url")) {
            (Action::Read, Some(url)) => {
                let url = url.as_str().ok_or("`url` is an address")?;
                let url = Url::parse(url).map_err(|error| format!("not a URL: {error}"))?;
                super::events::reachable(&url).await?;
                Some(url)
            }
            _ => None,
        };
        let script = match self.action {
            Action::Read
            | Action::Ask
            | Action::Fill
            | Action::LogIn
            | Action::Upload
            | Action::Wait => None,
            Action::Run => Some(
                arguments
                    .get("code")
                    .and_then(Value::as_str)
                    .ok_or("`code` is required")?,
            ),
        };
        if self
            .browser
            .owner
            .lock()
            .await
            .as_ref()
            .is_some_and(|(held, _)| held.tab == tab)
        {
            return Err(owner_holds());
        }
        if script.is_some() && tab == Tab::Main && self.browser.card_waits() {
            return Err(card_waiting());
        }
        let (running, own) = self.browser.open(&tab).await?;
        let mut held = self.browser.held.subscribe();
        let _acting = tokio::select! {
            acting = own.acting.lock() => acting,
            _ = held.wait_for(|held| held.as_ref() == Some(&tab)) => return Err(owner_holds()),
        };
        self.browser.show(&running, &own, false).await;
        let page = match open {
            Some(_) => Page::own(&running, &own),
            None => Page::new(&running, &own),
        };
        page.stop_dialogs().await;
        if open.is_none() {
            self.browser.locked_here(&page).await?;
        }
        if tab == Tab::Main {
            self.browser.settle_pending(&page).await;
        }
        self.browser.working(true);
        let mut stored = self.browser.stored_secrets(&page).await;
        let before = self.browser.origin_of_page(&page).await;
        let said = match (&script, &open) {
            (None, None) => Ok(String::new()),
            (None, Some(url)) => match self.browser.close_others(&page).await {
                Ok(_) => page.go(url.as_str()).await.map(|()| String::new()),
                Err(error) => Err(error),
            },
            (Some(code), _) => {
                let driver = Driver {
                    page: Page {
                        running: &running,
                        tab: &own,
                        window: Arc::clone(&page.window),
                    },
                };
                let home = Native {
                    kind: "page",
                    data: Value::Null,
                };
                let ran = time::timeout(RUN_WAIT, script::engine::run(code, &driver, home)).await;
                driver.page.stop_dialogs().await;
                match ran {
                    Ok(Ok(outcome)) => Ok(said(&outcome)),
                    Ok(Err(error)) => Err(error),
                    Err(_) => page.document().await.and_then(|(_, loader)| {
                        page.mark(loader);
                        Err(format!(
                            "the code did not finish within {} seconds",
                            RUN_WAIT.as_secs()
                        ))
                    }),
                }
            }
        };
        let page = match &open {
            Some(_) => page,
            None => Page::new(&running, &own),
        };
        let shown = match page.guard().await {
            Ok(()) => page.snapshot().await,
            Err(error) => Err(error),
        };
        stored.extend(self.browser.stored_secrets(&page).await);
        let locked = self.browser.locked_here(&page).await;
        let site = self.browser.origin_of_page(&page).await;
        let broken = !running.cdp.open();
        self.browser.working(false);
        match &shown {
            Err(_) if broken => self.browser.forget().await,
            Err(error) if error.contains("not found") && page.in_popup() => {
                window_closed(
                    &running.cdp,
                    &self.browser.screen,
                    &own,
                    &page.window.target,
                )
                .await;
            }
            Err(error) if error.contains("not found") => {
                running.tabs.gone(&own.own.target);
                let _ = running
                    .cdp
                    .send(
                        "Target.closeTarget",
                        json!({ "targetId": own.own.target }),
                        None,
                    )
                    .await;
            }
            _ => {}
        }
        let header = match (&self.browser.config.skills, &site) {
            (Some(folder), Some(site)) => skills::header(folder, site),
            _ => None,
        };
        let crossed = crossed(before.as_deref(), site.as_deref());
        let tool = self.name();
        let step = Footing {
            browser: &self.browser,
            origin: site.as_deref(),
            tool: tool.as_str(),
            input: script
                .filter(|_| !crossed)
                .map(str::to_owned)
                .or_else(|| open.as_ref().map(Url::to_string)),
            stored: &stored,
            skilled: header.is_some(),
        };
        if let Err(error) = locked {
            step.leave(false, None);
            return Err(error);
        }
        let dialogs = dialogs_note(&own.take_answered());
        let whole = [&said, &shown]
            .map(|part| part.as_ref().map_or_else(String::as_str, String::as_str))
            .concat();
        if let Err(error) = self.browser.released(&format!("{dialogs}{whole}"), &stored) {
            step.leave(false, None);
            return Err(error);
        }
        let shown = shown.map(|shown| fetch::window(&shown, start, SHOWN));
        let shown = match chooser(&own) {
            Some(open) => shown.map(|shown| format!("{}\n\n{shown}", chooser_note(&open))),
            None => shown,
        };
        let shown = if page.in_popup() {
            shown.map(|shown| format!("{POPUP_NOTE}\n\n{shown}"))
        } else {
            shown
        };
        let page_only = shown.clone();
        let told = match (said, shown) {
            (Ok(said), Ok(shown)) => Ok(format!("{said}{shown}")),
            (Err(error), Ok(shown)) => Err(format!("{error}\n\nThe page now:\n{shown}")),
            (Err(error), Err(page)) => Err(format!("{error}\n\nThe page cannot be shown: {page}")),
            (Ok(said), Err(page)) => Err(format!("{said}{page}")),
        };
        let told = if dialogs.is_empty() {
            told
        } else {
            let first = |text: String| format!("{dialogs}\n\n{text}");
            told.map(first).map_err(first)
        };
        let (ok, result) = recorded(crossed, &told, &page_only);
        step.leave(ok, Some(result));
        let head = |text: String| match &header {
            Some(header) => format!("{header}\n\n{text}"),
            None => text,
        };
        told.map(head).map_err(head)
    }
}

pub(super) const POPUP_NOTE: &str = "This is a window the page opened. Your browser tools act on it until it \
                          closes, then on the page that opened it.";

/// What the pages said in the dialogs that dotori or the model's code answered, and how each was
/// answered, as facts, or nothing when there were none.
pub(super) fn dialogs_note(answered: &[Answered]) -> String {
    let lines: Vec<String> = answered
        .iter()
        .map(|dialog| {
            let Answered {
                kind,
                by_code,
                site,
                message,
                accepted,
            } = dialog;
            let who = if *by_code { "The code" } else { "dotori" };
            let word = if *accepted { "OK" } else { "Cancel" };
            let fact = match kind.as_str() {
                "alert" => format!("{site} showed an alert: \"{message}\". {who} closed it."),
                "confirm" => {
                    format!("{site} asked to confirm: \"{message}\". {who} answered {word}.")
                }
                "prompt" if *accepted => {
                    format!("{site} asked for text: \"{message}\". {who} answered OK.")
                }
                "prompt" => format!(
                    "{site} asked for text: \"{message}\". {who} answered Cancel and gave no text."
                ),
                "beforeunload" => format!("{site} asked whether to leave it. {who} let it leave."),
                kind => {
                    format!("{site} showed a {kind} dialog: \"{message}\". {who} answered {word}.")
                }
            };
            Told::happened(fact).text()
        })
        .collect();
    lines.join("\n")
}

pub(super) fn chooser(open: &OpenTab) -> Option<Value> {
    open.chooser.lock().expect("unpoisoned").clone()
}

fn chooser_note(open: &Value) -> &'static str {
    if open.get("multiple").and_then(Value::as_bool) == Some(true) {
        "The page has a file chooser open and waits for files. upload_files puts them in, once the owner allows it."
    } else {
        "The page has a file chooser open and waits for a file. upload_files puts it in, once the owner allows it."
    }
}

pub(super) fn crossed(before: Option<&str>, after: Option<&str>) -> bool {
    before.is_some_and(|before| after != Some(before))
}

pub(super) fn recorded<'a>(
    crossed: bool,
    told: &'a Result<String, String>,
    page_only: &'a Result<String, String>,
) -> (bool, &'a str) {
    let chosen = if crossed { page_only } else { told };
    match chosen {
        Ok(text) => (true, text.as_str()),
        Err(text) => (false, text.as_str()),
    }
}

struct Footing<'a> {
    browser: &'a Browser,
    origin: Option<&'a str>,
    tool: &'a str,
    input: Option<String>,
    stored: &'a [Kept],
    skilled: bool,
}

impl Footing<'_> {
    fn leave(self, ok: bool, result: Option<&str>) {
        let Some(origin) = self.origin else {
            return;
        };
        let hidden = self
            .browser
            .hidden
            .lock()
            .expect("unpoisoned")
            .with(self.stored);
        let input = self.input.filter(|input| {
            hidden.found_in(input).is_empty() && hidden.found_in_address(input).is_empty()
        });
        self.browser.leave(&Footprint {
            origin: origin.to_owned(),
            at_ms: now_ms(),
            tool: self.tool.to_owned(),
            input,
            ok,
            result: result.map(trail::clipped),
            skilled: self.skilled,
        });
    }
}

pub(super) fn said(outcome: &script::value::Outcome) -> String {
    let mut said = String::new();
    for line in &outcome.logs {
        said.push_str(line);
        said.push('\n');
    }
    if let Some(value) = &outcome.value {
        said.push_str("Returned: ");
        said.push_str(value);
        said.push('\n');
    }
    if !said.is_empty() {
        said.push_str("\n---\n");
    }
    said
}

impl Tool for BrowserTool {
    fn name(&self) -> ToolName {
        ToolName::own(match self.action {
            Action::Run => RUN,
            Action::Read => READ,
            Action::Ask => ASK,
            Action::Fill => FILL,
            Action::LogIn => FILL_LOGIN,
            Action::Upload => UPLOAD,
            Action::Wait => WAIT,
        })
    }

    fn description(&self) -> &str {
        match self.action {
            Action::Run => {
                "Runs Playwright JavaScript in your browser, the one browser every PC of the owner and \
                 every sub-session shares, with the owner's logins. `page` is ready to use, and \
                 `ref=N` in a locator picks element [N] of the last page read. A locator that matches several elements is refused. What console.log prints and \
                 what the code returns come first in the result, then the page as read_page shows it. \
                 page.on('dialog'), page.once('dialog') and page.waitForEvent('dialog') hand the \
                 code the page's alerts, confirms and prompts to accept or dismiss, and a listener \
                 that returns without answering dismisses its dialog. Any other dialog dotori \
                 closes at once, with OK for an alert and Cancel for the rest."
            }
            Action::Read => {
                "Returns the page now open in your browser, the one browser every PC of the owner and \
                 every sub-session shares, with interactive elements as [n]. With \
                 `url`, opens that address first. Read a page with fetch_url first; open it here only \
                 when fetch_url cannot show it, such as a page behind a login or one that needs \
                 clicks or scripts."
            }
            Action::Ask => {
                "Asks the owner, through a card in the chat window, to take the browser over and do \
                 something themselves. It is the last resort, for what no other tool can do, such as \
                 passing a picture check. To log in, use fill_login with an account the vault keeps, \
                 or ask_owner_to_fill to show the owner the page's login fields; when one refuses, do \
                 what its reason says before you hand the browser over. Returns at once; when the \
                 owner hands the browser back, that arrives on the `decision` channel."
            }
            Action::Fill => {
                "Shows the owner a card in the chat window to fill fields of the page open in your \
                 browser, such as a login, a one-time code or a password reset, and to press its \
                 button or one of its links. Only on an https page that no evaluate of yours ran on since \
                 it loaded; clicks and typing are fine. Name its elements by their \
                 [n]; a secret field must be a password field. You cannot put values in the card, \
                 and what the owner types goes to the page, never to you. On a login card (one \
                 password field and at most one id field) the owner may choose to keep the account \
                 in the vault for fill_login. A site that asks for the id and the password on two \
                 screens gets a card for each: on the password card the owner gives the id to \
                 keep it under, filled in with the id from the card before on the same origin. \
                 The card itself tells the owner what happens to what they type, such as that \
                 you never see a password or that a code is not kept, so leave that out of \
                 `title` and `hint`. The owner answers in \
                 the chat window on any of their PCs, not on Telegram, Slack or Discord; when they \
                 talk to you there, ask them to do it on a PC. You learn which button or link they \
                 pressed, which fields were filled, and the page after."
            }
            Action::LogIn => {
                "Logs in to the page open in your browser with the account the vault keeps for its \
                 origin: the id and password fields you name by their [n] are filled and `submit` is \
                 pressed. Unless the owner said not to ask again for this site, the owner is asked \
                 first, in the chat window and in the room they asked you from, and picks the \
                 account when the site has several. On a page that asks for the id alone, leave out \
                 `password`: the kept id is typed and `submit` pressed without asking, when the site \
                 keeps one account or you name it with `account`; on the password page that follows, \
                 call fill_login again with that `account`. Only on the origin the account was kept \
                 for, and you never see the password. Same page rules as ask_owner_to_fill. Fails \
                 when the vault keeps no account for the page. Your browser holds no passkey and \
                 turns every passkey request down at once, so when a site asks for one, choose its \
                 other way to sign in, such as a password."
            }
            Action::Upload => {
                "Puts files of the PC that holds your browser into the page open there, as an upload. \
                 The owner sees the files and `site` on a card and allows each call first. Give \
                 the files' full paths, such as those the owner attached, and `site`, the host in \
                 the page's URL; nothing goes in when the page is then on another host or not on \
                 https. With `ref`, the files go to that file input, or to the file chooser that \
                 pressing that button opens; with `drop`, they are dropped on that area as from the \
                 desktop. Without `ref`, they go to the file chooser the page has open. Files go \
                 into a page only this way."
            }
            Action::Wait => {
                "Waits until a page shows what you name, without you: dotori opens `url` in a tab \
                 of its own, runs `until` there every few seconds, then every half minute, and \
                 wakes you when it returns a truthy value or `minutes` have passed. Returns at \
                 once, so go on with other work; what came of the wait arrives on the `decision` \
                 channel, with the page as read_page shows it once `until` held. Use it for \
                 anything that takes longer than a call of run_in_browser may wait, such as a \
                 build, an order's state or another service's long task. `until` is Playwright \
                 JavaScript that only reads `page`: locators with count, isVisible, textContent \
                 and the like, page.url() and page.title(). It cannot click, type, go anywhere \
                 or evaluate. Wait for the page to stop changing rather than for one way it can \
                 end, such as `return await page.getByRole('button', { name: 'Stop' }).count() \
                 === 0;`, and read what it stopped on when you are woken. A condition that throws \
                 on its first run ends the wait with its error. The tab starts from `url` alone, \
                 so the page must show the same thing when its address is opened again."
            }
        }
    }

    fn input_schema(&self) -> Value {
        let start = json!({ "type": "integer", "minimum": 0, "description": "Character of the page to start from." });
        match self.action {
            Action::Run => json!({
                "type": "object",
                "properties": {
                    "code": { "type": "string", "description": "The JavaScript to run, such as `await page.goto('https://example.com'); return await page.title();`." },
                    "start_index": start
                },
                "required": ["code"]
            }),
            Action::Read => json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "An address to open first." },
                    "start_index": start
                }
            }),
            Action::Ask => json!({
                "type": "object",
                "properties": { "reason": { "type": "string", "description": "What the owner should do, such as `Pass the picture check`." } },
                "required": ["reason"]
            }),
            Action::Fill => {
                let named = json!({
                    "type": "object",
                    "properties": {
                        "ref": { "type": "integer", "description": "The element's [n] in read_page." },
                        "label": { "type": "string", "description": "What the card calls it, in Korean." }
                    },
                    "required": ["ref", "label"]
                });
                json!({
                    "type": "object",
                    "properties": {
                        "title": { "type": "string", "description": "The card's title, such as `쿠팡 로그인`." },
                        "hint": {
                            "type": "string",
                            "description": "One short line under the title on what to fill or do, \
                                such as `휴대폰으로 받은 인증번호를 적어 주세요`. Not who sees the \
                                values or whether they are kept: the card says that itself."
                        },
                        "site": { "type": "string", "description": "The name the owner knows the site by, such as `쿠팡`, kept with the account. The page's host stands in without it." },
                        "fields": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "ref": { "type": "integer" },
                                    "label": { "type": "string" },
                                    "kind": { "type": "string", "enum": ["text", "secret", "code"], "description": "secret for a password, code for a one-time code that is never kept." }
                                },
                                "required": ["ref", "label", "kind"]
                            }
                        },
                        "checks": { "type": "array", "items": named, "description": "Checkboxes the owner may tick, such as `로그인 상태 유지`." },
                        "submit": named,
                        "links": { "type": "array", "items": named, "description": "Links the owner may press instead, such as `비밀번호 찾기`." }
                    },
                    "required": ["title", "fields", "submit"]
                })
            }
            Action::LogIn => json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "description": "The [n] of the id field, when the page shows one." },
                    "password": { "type": "integer", "description": "The [n] of the password field. Leave it out on a page that asks for the id alone." },
                    "submit": { "type": "integer", "description": "The [n] of the button that logs in." },
                    "account": { "type": "string", "description": "The id of the kept account to log in with, when the site has several and the owner named one, or the id typed on the page before." }
                },
                "required": ["submit"]
            }),
            Action::Upload => json!({
                "type": "object",
                "properties": {
                    "files": { "type": "array", "items": { "type": "string" }, "description": "The full paths of the files, on the PC that holds the browser." },
                    "site": { "type": "string", "description": "The host of the page, such as `drive.google.com`." },
                    "ref": { "type": "integer", "description": "The [n] in read_page of a file input, of the button that opens the file chooser, or with `drop` of the drop area." },
                    "drop": { "type": "boolean", "description": "Drop the files on `ref` instead of choosing them through it." }
                },
                "required": ["files", "site"]
            }),
            Action::Wait => json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "What is waited for, in the owner's language, such as `배포 끝나기`. The owner sees it while dotori waits." },
                    "url": { "type": "string", "description": "The address of the page to watch." },
                    "until": { "type": "string", "description": "The JavaScript that reads `page` and returns a truthy value once the wait is over." },
                    "minutes": { "type": "integer", "minimum": 1, "maximum": 1440, "description": "How long to wait at most. 60 without it." },
                    "reload": { "type": "boolean", "description": "Load the page again before each look, for a page that does not change on its own. Looks are then a minute apart." }
                },
                "required": ["title", "url", "until"]
            }),
        }
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        self.call_in(Tab::Main, arguments)
    }

    fn call_in(&self, tab: Tab, arguments: Value) -> ToolFuture<'_> {
        Box::pin(self.act(tab, arguments))
    }
}

impl Browser {
    /// The tools that drive this browser, for every session and coding agent.
    pub fn tools(self: &Arc<Self>) -> Vec<Box<dyn Tool>> {
        self.tools_where(false)
    }

    /// The tools that reach the owner through the chat window, for the main session alone.
    pub fn owner_tools(self: &Arc<Self>) -> Vec<Box<dyn Tool>> {
        self.tools_where(true)
    }

    fn tools_where(self: &Arc<Self>, owner: bool) -> Vec<Box<dyn Tool>> {
        ACTIONS
            .into_iter()
            .filter(|action| action.owner_only() == owner)
            .map(|action| {
                Box::new(BrowserTool {
                    browser: Arc::clone(self),
                    action,
                }) as Box<dyn Tool>
            })
            .collect()
    }
}
