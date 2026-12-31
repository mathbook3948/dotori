//! The cards that fill a page's fields: asking the owner for the values, logging in with an
//! account the vault keeps, and checking what the page did once the fields were filled.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use dotori_core::tool::Told;
use dotori_secret::Secret;
use reqwest::Url;
use serde_json::Value;
use serde_json::json;
use tokio::sync::oneshot;
use tokio::time;

use super::Browser;
use super::CARD_WAIT;
use super::FILL_JS;
use super::Login;
use super::Pending;
use super::Pick;
use super::SHOWN;
use super::Waiting;
use super::files::fresh_world;
use super::files::node_of;
use super::other_pages;
use super::owner_holds;
use super::page::Page;
use super::page::in_world;
use super::tabs::Window;
use super::tool::POPUP_NOTE;
use super::touched;
use crate::Tab;
use crate::card;
use crate::card::Account;
use crate::card::Accounts;
use crate::card::Answer;
use crate::card::Carried;
use crate::card::FillSpec;
use crate::card::Keeping;
use crate::card::LogInSpec;
use crate::card::Offer;
use crate::card::Role;
use crate::cdp::Cdp;
use crate::fetch;
use crate::playwright::key_events;
use crate::site;
use crate::trail::Seen;

impl Browser {
    pub(super) fn card_waits(&self) -> bool {
        self.card.lock().expect("unpoisoned").is_some()
    }

    async fn check_card(
        &self,
        tab: &Tab,
        id: u64,
        roles: &[(u64, Role)],
    ) -> Result<Checked, String> {
        if self.owner.lock().await.is_some() {
            return Err(owner_holds());
        }
        let (running, main) = self.open(tab).await?;
        let _acting = main.acting.lock().await;
        self.show(&running, &main, *tab == Tab::Main).await;
        let page = Page::new(&running, &main);
        if *tab == Tab::Main {
            self.settle_pending(&page).await;
        }
        let (frame, loader) = page.document().await?;
        let marked = page.marked(&loader);
        if marked.touched || marked.sealed {
            self.close_others(&page).await?;
            return Err(touched());
        }
        if reached_from_others(&page).await? {
            return Err(String::from(IN_POPUP));
        }
        let refs = page.world(false).await?;
        let mut nodes = Vec::new();
        for (at, _) in roles {
            nodes.push((*at, node_of(&page, refs, *at).await?));
        }
        let checked = check_in_world(&page, &frame, id, roles, &nodes)
            .await
            .map_err(|refused| refused.told())?;
        let text = |key: &str| {
            checked
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| String::from("the page gave no origin"))
        };
        let origin = text("origin")?;
        if !card::keepable(&origin) {
            return Err(format!(
                "this page is at {origin}, which is not a website, so nothing was shown to the owner."
            ));
        }
        let once = checked
            .get("spent")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .collect();
        let ticked = checked
            .get("checks")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|check| Some((check.get("ref")?.as_u64()?, check.get("on")?.as_bool()?)))
            .collect();
        if self.close_others(&page).await? {
            page.mark(page.document().await?.1);
            return Err(touched());
        }
        Ok(Checked {
            origin,
            host: text("host")?,
            path: text("path").unwrap_or_default(),
            url: text("href")?,
            ticked,
            once,
            account: checked
                .get("account")
                .and_then(Value::as_str)
                .map(str::to_owned),
            loader,
            roles: roles.to_vec(),
            nodes,
            window: Arc::clone(&page.window),
        })
    }

    async fn wait_card(&self, id: u64, shown: Value) -> Waited {
        let (answer, answered) = oneshot::channel();
        *self.card.lock().expect("unpoisoned") = Some(Waiting { id, answer });
        self.show_main().await;
        self.screen.update(json!({ "card": shown }));
        let waited = match time::timeout(CARD_WAIT, answered).await {
            Ok(Ok(answer)) => Waited::Answer(answer),
            Ok(Err(_)) => Waited::Replaced,
            Err(_) => Waited::Lapsed,
        };
        let mut card = self.card.lock().expect("unpoisoned");
        if card.as_ref().is_some_and(|waiting| waiting.id == id) {
            *card = None;
            self.screen.update(json!({ "card": null }));
        }
        waited
    }

    async fn run_card(
        &self,
        tab: &Tab,
        card: &Checked,
        steps: Vec<Step>,
        logs_in: bool,
    ) -> Result<Ran, String> {
        if self.owner.lock().await.is_some() {
            return Err(Told::happened("the owner is using the browser now, so dotori filled nothing")
                .next("When you asked them to with ask_owner_in_browser, their handing it back arrives on the `decision` channel: ask again then.")
                .text());
        }
        let (running, main) = self.open(tab).await?;
        let _acting = main.acting.lock().await;
        self.working(true);
        let page = Page::new(&running, &main).at(Arc::clone(&card.window));
        let mut typed = Vec::new();
        let done = self.steps(&page, card, steps, &mut typed).await;
        let login = if logs_in && !typed.is_empty() && done.is_ok() {
            Some(after_button(&look(&page).await, &card.loader, &card.url))
        } else {
            None
        };
        let cleared = if typed.is_empty() || page.closed() {
            Ok(())
        } else {
            clear_typed(&page, card, &typed).await
        };
        let now = if page.closed() {
            Page::new(&running, &main)
        } else {
            page.at(Arc::clone(&card.window))
        };
        let shown = match (cleared, now.guard().await) {
            (Err(error), _) | (_, Err(error)) => Err(error),
            (Ok(()), Ok(())) => now.snapshot().await,
        };
        let still = !typed.is_empty()
            && page
                .document()
                .await
                .is_ok_and(|(_, loader)| loader == card.loader);
        let stored = self.stored_secrets(&now).await;
        self.spend_codes(&now).await;
        let stopped = page.marked(&card.loader).stopped;
        self.working(false);
        if stopped {
            return Err(String::from(IN_ADDRESS));
        }
        done?;
        if !typed.is_empty() {
            self.saw(&card.origin, Seen::LoggedIn);
        }
        self.note(&now, true).await;
        let shown = self.masked(&shown?, &stored);
        let shown = fetch::window(&shown, 0, SHOWN);
        let shown = if now.in_popup() {
            format!("{POPUP_NOTE}\n\n{shown}")
        } else {
            shown
        };
        Ok(Ran {
            page: if still {
                format!("{shown}\n\n{}", still_sealed())
            } else {
                shown
            },
            login,
        })
    }

    async fn steps(
        &self,
        page: &Page<'_>,
        card: &Checked,
        steps: Vec<Step>,
        typed: &mut Vec<i64>,
    ) -> Result<(), String> {
        if page.closed() {
            return Err(String::from(CHANGED));
        }
        let (frame, loader) = page.document().await?;
        if loader != card.loader {
            return Err(String::from(CHANGED));
        }
        if page.marked(&loader).touched {
            return Err(touched());
        }
        let again = check_in_world(page, &frame, 0, &card.roles, &card.nodes)
            .await
            .map_err(|refused| format!("{}. {CHANGED}", refused.why))?;
        if again.get("origin").and_then(Value::as_str) != Some(card.origin.as_str()) {
            return Err(String::from(CHANGED));
        }
        let world = fresh_world(page, &frame).await?;
        let mut plain = Vec::new();
        if steps.iter().any(|step| matches!(step, Step::Type(..))) {
            page.call_in(
                world,
                FILL_JS,
                vec![json!({ "value": "remember" }), json!({})],
            )
            .await?;
        }
        let node = |at: u64| {
            card.nodes
                .iter()
                .find(|(each, _)| *each == at)
                .map(|(_, node)| *node)
                .ok_or_else(|| String::from(CHANGED))
        };
        let on = |command: &'static str, at: u64, arg: Value| async move {
            let object = page
                .resolve(node(at)?, world)
                .await
                .map_err(|_| String::from(CHANGED))?;
            let done = page
                .call_in(
                    world,
                    FILL_JS,
                    vec![
                        json!({ "value": command }),
                        json!({ "value": arg }),
                        json!({ "objectId": object }),
                    ],
                )
                .await?;
            if done.get("error").is_some() {
                return Err(String::from(CHANGED));
            }
            Ok(done)
        };
        let click = |at: u64| async move { page.press_at(&on("at", at, Value::Null).await?).await };
        for step in steps {
            match step {
                Step::Type(at, value, secret) => {
                    if value.expose().is_empty() {
                        continue;
                    }
                    if !other_pages(page).await?.is_empty() {
                        return Err(String::from(OTHER_WINDOW));
                    }
                    if reached_from_others(page).await? {
                        return Err(String::from(IN_POPUP));
                    }
                    let focused = on("focus", at, Value::Null).await?;
                    if focused.get("focused").and_then(Value::as_bool) != Some(true) {
                        return Err(format!(
                            "the cursor did not land in [{at}], so dotori typed nothing there and stopped"
                        ));
                    }
                    if secret {
                        page.window.starts_with(&loader);
                        self.hidden.lock().expect("unpoisoned").add(
                            value.expose(),
                            card.once.contains(&at).then_some(loader.as_str()),
                        );
                        let mut marks = page.tab.marks.lock().expect("unpoisoned");
                        marks.sealed.insert(loader.clone());
                        marks
                            .typed
                            .entry(loader.clone())
                            .or_default()
                            .push(node(at)?);
                        drop(marks);
                        typed.push(node(at)?);
                    } else {
                        plain.push(node(at)?);
                    }
                    for event in key_events("Delete")? {
                        page.send("Input.dispatchKeyEvent", event).await?;
                    }
                    let still = on("focused", at, Value::Null).await?;
                    if still.get("focused").and_then(Value::as_bool) != Some(true)
                        || page.document().await?.1 != loader
                    {
                        return Err(format!(
                            "the cursor left [{at}] or the page moved, so dotori typed nothing there and stopped"
                        ));
                    }
                    page.send("Input.insertText", json!({ "text": value.expose() }))
                        .await?;
                    let landed = on("landed", at, json!(value.expose())).await?;
                    if landed.get("landed").and_then(Value::as_bool) != Some(true) {
                        return Err(format!(
                            "the page did not take what was typed into [{at}], so dotori stopped"
                        ));
                    }
                }
                Step::Set(at, on_now) => {
                    let now = on("checked", at, Value::Null).await?;
                    if now.get("checked").and_then(Value::as_bool) != Some(on_now) {
                        click(at).await?;
                    }
                }
                Step::Click(at) => match click(at).await {
                    Err(_) if page.closed() => {}
                    clicked => clicked?,
                },
            }
        }
        if page.closed() {
            return Ok(());
        }
        if typed.is_empty() {
            time::sleep(PRESS_PAUSE).await;
            return page.settle().await;
        }
        if page.left(&loader, SEAL_WAIT).await {
            page.loaded().await;
            return Ok(());
        }
        if page.document().await?.1 == loader {
            let changed = changed_nodes(page, world).await.unwrap_or_default();
            let mut marks = page.tab.marks.lock().expect("unpoisoned");
            let kept = marks.typed.entry(loader.clone()).or_default();
            for node in changed.into_iter().filter(|node| !plain.contains(node)) {
                if !kept.contains(&node) {
                    kept.push(node);
                }
                if !typed.contains(&node) {
                    typed.push(node);
                }
            }
        }
        Ok(())
    }

    pub(super) async fn fill(&self, arguments: Value) -> Result<String, String> {
        let spec = FillSpec::parse(&arguments)?;
        self.card_seen()?;
        let id = self.next_card.fetch_add(1, Ordering::SeqCst);
        let card = self.check_card(&Tab::Main, id, &spec.roles()).await?;
        let carried = spec
            .login()
            .and_then(|_| self.carried.lock().expect("unpoisoned").take())
            .and_then(|carried| carried.to(&card.origin, Instant::now()));
        let offer = self.offer(&spec, &card.origin, card.account.clone().or(carried));
        let mut shown = spec.shown(
            id,
            card::address(&card.origin),
            &card.ticked,
            offer.as_ref().map(|(_, offer)| offer),
        );
        shown["ticket"] = ticket_of(&arguments);
        let (at, values, checks, keep) = match self.wait_card(id, shown).await {
            Waited::Answer(Answer::Press {
                at,
                values,
                checks,
                keep,
            }) => (at, values, checks, keep),
            Waited::Answer(_) => return Ok(card::closed(&spec.title, false)),
            Waited::Lapsed => return Ok(card::closed(&spec.title, true)),
            Waited::Replaced => {
                return Err(String::from(
                    "a newer card took this card's place before the owner answered",
                ));
            }
        };
        let link = at != spec.submit.at;
        if link && !spec.links.iter().any(|named| named.at == at) {
            return Err(String::from(
                "the window pressed an element the card does not have, so dotori filled nothing",
            ));
        }
        if !link
            && let Some(refused) = spec
                .too_long(&values)
                .or_else(|| keep.as_ref().and_then(card::Keep::too_long))
        {
            return Err(refused);
        }
        let typed = |at: u64| {
            values
                .iter()
                .find(|(field, _)| *field == at)
                .map(|(_, value)| value.clone())
                .unwrap_or_default()
        };
        let mut steps = Vec::new();
        let mut filled = Vec::new();
        let mut set = Vec::new();
        if !link {
            for field in &spec.fields {
                let value = typed(field.at);
                if !value.is_empty() {
                    filled.push(field.at);
                }
                steps.push(Step::Type(
                    field.at,
                    Secret::new(value),
                    field.kind != card::Kind::Text,
                ));
            }
            for check in &spec.checks {
                if let Some((_, on)) = checks.iter().find(|(at, _)| *at == check.at) {
                    steps.push(Step::Set(check.at, *on));
                    set.push((check.at, *on));
                }
            }
        }
        steps.push(Step::Click(at));
        let to_keep = match (offer, keep) {
            (Some((accounts, _)), Some(keep)) if !link => accounts
                .find(&card.origin)
                .and_then(|kept| account_of(&spec, &card, typed, &keep, &kept))
                .map(|account| (accounts, account))
                .map_err(Keeping::Failed),
            (Some(_), None) if !link => Err(Keeping::Left),
            _ => Err(Keeping::Unoffered),
        };
        let ran = self
            .run_card(&Tab::Main, &card, steps, to_keep.is_ok())
            .await?;
        if !link && let Some(field) = spec.id_only() {
            *self.carried.lock().expect("unpoisoned") =
                Carried::new(&card.origin, &typed(field.at), Instant::now());
        }
        let keeping = match to_keep {
            Err(keeping) => keeping,
            Ok((accounts, account)) => match ran.login {
                Some(Login::Past) => match accounts.keep(&account) {
                    Ok(linked) => Keeping::Kept(account.site, linked),
                    Err(error) => Keeping::Failed(error),
                },
                Some(Login::Asks) => Keeping::Refused(account.site),
                Some(Login::Left | Login::Stays) | None => {
                    self.hold(Pending {
                        accounts,
                        account,
                        origin: card.origin.clone(),
                        at: Instant::now(),
                    });
                    Keeping::Waiting
                }
            },
        };
        let told = card::pressed(&spec, at, &filled, &set, &keeping);
        Ok(format!("{told}\n\nThe page now:\n{}", ran.page))
    }

    fn offer(
        &self,
        spec: &FillSpec,
        origin: &str,
        known: Option<String>,
    ) -> Option<(Arc<dyn Accounts>, Offer)> {
        let accounts = self.config.accounts.clone()?;
        spec.login()?;
        accounts.room(origin).ok()?;
        let kept = accounts.find(origin).ok()?;
        let offer = Offer::of(spec, &kept, known)?;
        Some((accounts, offer))
    }

    pub(super) async fn log_in(
        &self,
        tab: &Tab,
        pick: Pick,
        arguments: Value,
    ) -> Result<String, String> {
        let spec = LogInSpec::parse(&arguments)?;
        let accounts = self
            .config
            .accounts
            .clone()
            .ok_or("this dotori keeps no accounts")?;
        let id = self.next_card.fetch_add(1, Ordering::SeqCst);
        let card = self.check_card(tab, id, &spec.roles()).await?;
        let origin = card.origin.clone();
        let kept: Vec<Account> = accounts
            .find(&origin)?
            .into_iter()
            .filter(|account| account.origin == origin)
            .filter(|account| spec.id.is_none() || account.id.is_some())
            .filter(|account| {
                spec.account.is_none() || account.id.as_deref() == spec.account.as_deref()
            })
            .collect();
        if kept.is_empty() {
            return Err(Told::happened(format!(
                "the vault keeps no account for {origin} that fits these fields{}, so nothing was filled",
                spec.account
                    .as_deref()
                    .map(|id| format!(" with the id {id}"))
                    .unwrap_or_default()
            ))
            .next(match kept_over_https(&*accounts, &origin)? {
                Some(secure) => format!(
                    "It keeps one for {secure}, which is never filled in over http: open that address and log in there. If it does not open, show the owner a login card here with ask_owner_to_fill."
                ),
                None if pick == Pick::Nobody => String::from(
                    "Only the main session can link one, with a login card.",
                ),
                None => String::from(
                    "To link one, show the owner a login card with ask_owner_to_fill.",
                ),
            })
            .text());
        }
        let Some(password) = spec.password else {
            return self.type_id(tab, &card, &spec, &kept).await;
        };
        let trusted: Vec<&Account> = kept
            .iter()
            .filter(|account| {
                account.trusted && account.page.as_deref().is_none_or(|page| page == card.path)
            })
            .collect();
        let (account, asked) = match trusted.as_slice() {
            [one] => ((*one).clone(), false),
            _ => match pick {
                Pick::Owner => match self
                    .pick_account((id, ticket_of(&arguments)), &card, &kept, &*accounts)
                    .await?
                {
                    Ok(account) => (account, true),
                    Err(told) => return Ok(told),
                },
                Pick::Nobody => return Err(needs_a_pick(&origin, &trusted)),
            },
        };
        let mut steps = Vec::new();
        if let (Some(at), Some(id)) = (spec.id, account.id.clone()) {
            steps.push(Step::Type(at, Secret::new(id), false));
        }
        steps.push(Step::Type(password, account.password.clone(), true));
        steps.push(Step::Click(spec.submit));
        let ran = self.run_card(tab, &card, steps, false).await?;
        Ok(format!(
            "{}\n\nThe page now:\n{}",
            card::logged_in(&account.site, account.id.as_deref(), asked),
            ran.page
        ))
    }

    async fn type_id(
        &self,
        tab: &Tab,
        card: &Checked,
        spec: &LogInSpec,
        kept: &[Account],
    ) -> Result<String, String> {
        let [account] = kept else {
            return Err(format!(
                "the vault keeps several accounts for {}; give `account`, the id the owner wants, so nothing was filled",
                card.origin
            ));
        };
        let (Some(at), Some(id)) = (spec.id, account.id.clone()) else {
            return Err(String::from("the kept account has no id to type"));
        };
        let ran = self
            .run_card(
                tab,
                card,
                vec![
                    Step::Type(at, Secret::new(id.clone()), false),
                    Step::Click(spec.submit),
                ],
                false,
            )
            .await?;
        Ok(format!(
            "{}\n\nThe page now:\n{}",
            card::typed_id(&account.site, &id),
            ran.page
        ))
    }

    async fn pick_account(
        &self,
        (id, ticket): (u64, Value),
        card: &Checked,
        kept: &[Account],
        accounts: &dyn Accounts,
    ) -> Result<Result<Account, String>, String> {
        self.card_seen()?;
        let site = kept
            .first()
            .map(|account| account.site.clone())
            .unwrap_or_default();
        let shown = json!({
            "id": id,
            "kind": "log_in",
            "ticket": ticket,
            "site": site,
            "accounts": kept
                .iter()
                .map(|account| account.id.as_deref().map(card::shortened))
                .collect::<Vec<_>>(),
            "ids": kept
                .iter()
                .map(|account| account.id.as_deref())
                .collect::<Vec<_>>(),
            "host": card::address(&card.origin),
            "path": card.path,
        });
        let (trust, picked) = match self.wait_card(id, shown).await {
            Waited::Answer(Answer::Allow { trust, account }) => (trust, account),
            Waited::Answer(_) => return Ok(Err(card::declined(&site))),
            Waited::Lapsed => return Ok(Err(card::closed(&format!("{site} 로그인"), true))),
            Waited::Replaced => {
                return Err(String::from(
                    "a newer card took this card's place before the owner answered",
                ));
            }
        };
        let mut account = kept
            .get(picked)
            .cloned()
            .ok_or("the window picked an account the card does not have")?;
        let now = accounts.find(&card.origin)?;
        if !now.contains(&account) {
            return Err(String::from(
                "the account changed or was unlinked while the owner was asked, so nothing was filled; ask again if it is still wanted",
            ));
        }
        if trust {
            account.trusted = true;
            account.page = Some(card.path.clone());
            accounts.keep(&account)?;
        }
        Ok(Ok(account))
    }

    pub(super) async fn pick(&self, cdp: &Cdp, session: &str, input: &Value) -> Result<(), String> {
        let picker = self.screen.state.lock().expect("unpoisoned")["picker"].clone();
        self.screen.update(json!({ "picker": null }));
        if let Some(open) = self.shown_tab() {
            open.chooser.lock().expect("unpoisoned").take();
        }
        let cancel = input.get("cancel").and_then(Value::as_bool) == Some(true);
        if picker.get("kind").and_then(Value::as_str) == Some("dialog") {
            let at = picker
                .get("session")
                .and_then(Value::as_str)
                .unwrap_or(session);
            let mut answer = json!({ "accept": !cancel && input.get("accept").and_then(Value::as_bool) == Some(true) });
            if let Some(text) = input.get("text").and_then(Value::as_str) {
                answer["promptText"] = json!(text);
            }
            return cdp
                .send("Page.handleJavaScriptDialog", answer, Some(at))
                .await
                .map(drop);
        }
        if cancel || picker.is_null() {
            return Ok(());
        }
        match picker.get("kind").and_then(Value::as_str) {
            Some("files") => {
                let files = input.get("files").cloned().unwrap_or_else(|| json!([]));
                let node = picker.get("node").cloned().unwrap_or(Value::Null);
                let at = picker
                    .get("session")
                    .and_then(Value::as_str)
                    .unwrap_or(session);
                cdp.send(
                    "DOM.setFileInputFiles",
                    json!({ "files": files, "backendNodeId": node }),
                    Some(at),
                )
                .await
                .map(drop)
            }
            Some("select" | "value") => {
                let x = picker.get("x").and_then(Value::as_f64).unwrap_or(0.0);
                let y = picker.get("y").and_then(Value::as_f64).unwrap_or(0.0);
                let chosen = input.get("value").cloned().unwrap_or(Value::Null);
                in_world(cdp, session, &format!("({CHOOSE})({x}, {y}, {chosen})"))
                    .await
                    .map(drop)
            }
            _ => Ok(()),
        }
    }
}

fn kept_over_https(accounts: &dyn Accounts, origin: &str) -> Result<Option<String>, String> {
    let Some(host) = origin.strip_prefix("http://") else {
        return Ok(None);
    };
    let secure = format!("https://{host}");
    Ok((!accounts.find(&secure)?.is_empty()).then_some(secure))
}

async fn check_in_world(
    page: &Page<'_>,
    frame: &str,
    id: u64,
    roles: &[(u64, Role)],
    nodes: &[(u64, i64)],
) -> Result<Value, Refused> {
    let world = fresh_world(page, frame).await?;
    let mut arguments = vec![
        json!({ "value": "check" }),
        json!({ "value": {
            "card": id,
            "roles": roles
                .iter()
                .map(|(at, role)| json!({ "ref": at, "role": role }))
                .collect::<Vec<_>>(),
        } }),
    ];
    for (at, node) in nodes {
        let object = page
            .resolve(*node, world)
            .await
            .map_err(|_| format!("[{at}] is not on the page now; read the page again"))?;
        arguments.push(json!({ "objectId": object }));
    }
    let checked = page.call_in(world, FILL_JS, arguments).await?;
    match checked.get("error").and_then(Value::as_str) {
        Some(why) => Err(Refused {
            why: why.to_owned(),
            by_owner: checked.get("by_owner").and_then(Value::as_bool) == Some(true),
        }),
        None if !stays_home(&checked) => Err(Refused {
            why: String::from("the form sends what is typed to another site than this page"),
            by_owner: true,
        }),
        None => Ok(checked),
    }
}

fn stays_home(checked: &Value) -> bool {
    let url = |origin: &Value| origin.as_str().and_then(|origin| Url::parse(origin).ok());
    let Some(page) = checked.get("origin").and_then(url) else {
        return false;
    };
    checked
        .get("sends_to")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .all(|to| url(to).is_some_and(|to| takes_what_is_typed(&page, &to)))
}

/// Whether a form of a document at `page` may send what the owner typed to `to`: its own origin,
/// or another host of the same site that is no less protected on the way.
pub(super) fn takes_what_is_typed(page: &Url, to: &Url) -> bool {
    page.origin() == to.origin()
        || (to.scheme() == "https" || page.scheme() == to.scheme())
            && site::site_of(page.as_str())
                .is_some_and(|here| site::site_of(to.as_str()).is_some_and(|there| here == there))
}

struct Refused {
    why: String,
    by_owner: bool,
}

impl From<String> for Refused {
    fn from(why: String) -> Self {
        Self {
            why,
            by_owner: false,
        }
    }
}

impl Refused {
    fn told(&self) -> String {
        let told = Told::happened(format!("{}. Nothing was shown to the owner.", self.why));
        if self.by_owner {
            told.next(
                "The owner can still do it on the page: hand it over with ask_owner_in_browser.",
            )
        } else {
            told
        }
        .text()
    }
}

/// Whether a window other than `page` that stays open with it could reach into the document
/// it shows: one at the same origin, or on the same site while both of them let
/// `document.domain` widen their origins. The tab's own page reaches into nothing that it opened
/// at another origin, so a login a page opens at its sign-in provider takes cards.
pub(super) async fn reached_from_others(page: &Page<'_>) -> Result<bool, String> {
    if !page.in_popup() {
        return Ok(false);
    }
    let here = Reach::of(page).await?;
    for window in page.kept() {
        if Arc::ptr_eq(&window, &page.window) {
            continue;
        }
        if Reach::of(&page.at(window)).await?.reaches(&here) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Where a window's document is, as far as reaching into another window goes.
pub(super) struct Reach {
    /// The document's origin, or nothing for an opaque one.
    pub(super) origin: Option<Url>,
    /// Whether the document's agent cluster is keyed by its origin, which keeps
    /// `document.domain` from widening it.
    pub(super) keyed: bool,
}

impl Reach {
    async fn of(page: &Page<'_>) -> Result<Self, String> {
        let seen = page.evaluate(REACH).await?;
        Ok(Self {
            origin: seen
                .get("origin")
                .and_then(Value::as_str)
                .and_then(|origin| Url::parse(origin).ok()),
            keyed: seen.get("keyed").and_then(Value::as_bool) == Some(true),
        })
    }

    /// Whether a document here can reach into the DOM of `other`.
    pub(super) fn reaches(&self, other: &Self) -> bool {
        let (Some(one), Some(two)) = (&self.origin, &other.origin) else {
            return false;
        };
        if one.origin() == two.origin() {
            return true;
        }
        !self.keyed
            && !other.keyed
            && one.scheme() == two.scheme()
            && site::site_of(one.as_str()) == site::site_of(two.as_str())
    }
}

const REACH: &str = "({ origin: location.origin, keyed: self.originAgentCluster === true })";

async fn clear_typed(page: &Page<'_>, card: &Checked, typed: &[i64]) -> Result<(), String> {
    let (frame, loader) = page.document().await?;
    if loader != card.loader {
        return Ok(());
    }
    let cleared = async {
        let world = fresh_world(page, &frame).await?;
        for node in typed {
            if let Ok(object) = page.resolve(*node, world).await {
                page.call_in(
                    world,
                    FILL_JS,
                    vec![
                        json!({ "value": "clear" }),
                        json!({}),
                        json!({ "objectId": object }),
                    ],
                )
                .await?;
            }
        }
        Ok::<(), String>(())
    };
    if cleared.await.is_ok() {
        return Ok(());
    }
    let _ = page
        .send("Page.navigate", json!({ "url": "about:blank" }))
        .await;
    Err(String::from(
        "dotori could not clear what it typed, so it left the page or keeps it closed to code; open it again",
    ))
}

pub(super) async fn look(page: &Page<'_>) -> Looked {
    let loader = page.document().await.ok().map(|(_, loader)| loader);
    let now = page.evaluate(ASKS_PASSWORD).await.unwrap_or_default();
    let href = now
        .get("href")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Looked {
        closed: page.closed(),
        origin: Url::parse(&href)
            .ok()
            .map(|url| url.origin().ascii_serialization()),
        href,
        loader,
        asks: now.get("asks").and_then(Value::as_bool),
    }
}

pub(super) fn after_button(looked: &Looked, loader: &str, url: &str) -> Login {
    if looked.closed {
        return Login::Past;
    }
    let moved = looked.loader.as_deref().is_some_and(|now| now != loader) || looked.href != url;
    match (looked.asks, moved) {
        (Some(true), true) => Login::Asks,
        (Some(false), true) if looked.origin.as_deref().is_some_and(card::keepable) => Login::Past,
        _ => Login::Stays,
    }
}

pub(super) fn settled(looked: &Looked, origin: &str) -> Login {
    match looked.asks {
        _ if looked.origin.as_deref() != Some(origin) => Login::Left,
        Some(false) => Login::Past,
        Some(true) => Login::Asks,
        None => Login::Left,
    }
}

async fn changed_nodes(page: &Page<'_>, world: i64) -> Result<Vec<i64>, String> {
    let reply = page
        .send(
            "Runtime.callFunctionOn",
            json!({
                "functionDeclaration": FILL_JS,
                "executionContextId": world,
                "arguments": [{ "value": "changed" }, {}],
                "returnByValue": false
            }),
        )
        .await?;
    let list = reply
        .pointer("/result/objectId")
        .and_then(Value::as_str)
        .ok_or("the page gave no list")?
        .to_owned();
    let properties = page
        .send(
            "Runtime.getProperties",
            json!({ "objectId": list, "ownProperties": true }),
        )
        .await?;
    let mut nodes = Vec::new();
    for property in properties
        .get("result")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let is_index = property
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| name.parse::<usize>().is_ok());
        let Some(object) = property.pointer("/value/objectId").and_then(Value::as_str) else {
            continue;
        };
        if !is_index {
            continue;
        }
        let described = page
            .send("DOM.describeNode", json!({ "objectId": object }))
            .await?;
        if let Some(node) = described
            .pointer("/node/backendNodeId")
            .and_then(Value::as_i64)
        {
            nodes.push(node);
        }
    }
    let _ = page
        .send("Runtime.releaseObject", json!({ "objectId": list }))
        .await;
    Ok(nodes)
}

fn account_of(
    spec: &FillSpec,
    card: &Checked,
    typed: impl Fn(u64) -> String,
    keep: &card::Keep,
    kept: &[Account],
) -> Result<card::Account, String> {
    let (id_field, secret) = spec.login().ok_or("the card is not a login")?;
    let password = typed(secret.at);
    if password.trim().is_empty() {
        return Err(String::from("the owner left the password empty"));
    }
    let id = match id_field {
        Some(field) => Some((Some(field.label.clone()), typed(field.at))),
        None => keep
            .id
            .clone()
            .filter(|id| !id.trim().is_empty())
            .map(|id| (None, id)),
    };
    if id.as_ref().is_some_and(|(_, id)| id.trim().is_empty()) {
        return Err(String::from("the owner left the id empty"));
    }
    let id_label = id.as_ref().and_then(|(label, _)| label.clone());
    let id = id.map(|(_, id)| id.trim().to_owned());
    Ok(card::Account {
        trusted: card::starts_trusted(id.as_deref(), kept),
        site: spec.site.clone().unwrap_or_else(|| card.host.clone()),
        origin: card.origin.clone(),
        id_label,
        id,
        password_label: secret.label.clone(),
        password: Secret::new(password),
        page: Some(card.path.clone()),
        kept_ms: 0,
    })
}

pub(super) fn card_start() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX / 2))
        .unwrap_or(0)
        .saturating_mul(1000)
}

const ASKS_PASSWORD: &str = "({ href: location.href, asks: Array.from(document.querySelectorAll('input[type=password]')).some((el) => { const style = getComputedStyle(el); const rect = el.getBoundingClientRect(); return style.display !== 'none' && style.visibility !== 'hidden' && rect.width > 0 && rect.height > 0; }) })";

const PRESS_PAUSE: Duration = Duration::from_millis(150);

pub(super) const SEAL_WAIT: Duration = Duration::from_secs(2);

const CHANGED: &str = "the page changed since the card was shown, so dotori stopped; read the page \
                       and show the owner a new card";

const OTHER_WINDOW: &str = "another window of the browser opened since the card was shown, so \
                            dotori typed nothing; read the page and show the owner the card again";

pub(super) const IN_POPUP: &str = "this window was opened by a page of the same site, which can reach into \
                        it, so dotori shows no card and fills nothing here. Nothing was shown to \
                        the owner. Close it with page.close() and log in on the page itself, or \
                        ask the owner with ask_owner_in_browser for a password or a code.";

const IN_ADDRESS: &str = "the page tried to open an address holding the password or code, so dotori \
                          stopped it in the browser before it was sent and cleared what it typed. \
                          This site's form cannot be filled by a card or fill_login; tell the owner \
                          that it would send the password in the address, so dotori does not log \
                          in there.";

fn still_sealed() -> String {
    Told::happened("dotori typed into this page, so no code runs on it until it loads again")
        .next("read_page with its `url` loads it again.")
        .text()
}

fn needs_a_pick(origin: &str, trusted: &[&Account]) -> String {
    let (why, next) = if trusted.len() > 1 {
        (
            "several kept accounts are marked as trusted for this page and no `account` named one",
            "Give fill_login the `account`, the id of the one the owner wants.",
        )
    } else {
        (
            "no one kept account is marked as trusted for this page",
            "The main session can log in here: it opens the page on this PC and calls fill_login, \
             and the owner picks the account, or marks one as trusted for this page. In a check, \
             leave fill_login to the routine's task. In a sub-session, name this in your result.",
        )
    };
    Told::happened(format!(
        "{why} on {origin}, so nothing was filled, and nobody can be asked in a check or a \
         sub-session"
    ))
    .next(next)
    .text()
}

enum Waited {
    Answer(Answer),
    Lapsed,
    Replaced,
}

struct Checked {
    origin: String,
    host: String,
    path: String,
    url: String,
    ticked: Vec<(u64, bool)>,
    once: Vec<u64>,
    account: Option<String>,
    loader: String,
    roles: Vec<(u64, Role)>,
    nodes: Vec<(u64, i64)>,
    window: Arc<Window>,
}

#[derive(Debug, Default)]
pub(super) struct Looked {
    /// Whether the window closed once its button was pressed, as a window that a page opened
    /// for a login does when the login went through.
    pub(super) closed: bool,
    pub(super) origin: Option<String>,
    pub(super) href: String,
    pub(super) loader: Option<String>,
    pub(super) asks: Option<bool>,
}

struct Ran {
    page: String,
    login: Option<Login>,
}

enum Step {
    Type(u64, Secret<String>, bool),
    Set(u64, bool),
    Click(u64),
}

pub(super) const CHOOSE: &str = "(x, y, chosen) => {
  const el = document.elementFromPoint(x, y);
  const select = el && el.closest('select');
  const input = el && el.closest('input');
  if (select && typeof chosen === 'number') select.selectedIndex = chosen;
  else if (input && typeof chosen === 'string') input.value = chosen;
  else return false;
  const target = select || input;
  target.dispatchEvent(new Event('input', { bubbles: true }));
  target.dispatchEvent(new Event('change', { bubbles: true }));
  return true;
}";

fn ticket_of(arguments: &Value) -> Value {
    arguments
        .get("ticket")
        .and_then(Value::as_u64)
        .map_or(Value::Null, Value::from)
}
