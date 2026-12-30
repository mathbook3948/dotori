use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use dotori_connectors::channel::app::AppChannel;
use dotori_core::tool::ToolCallId;
use dotori_link::window::ToWindow;
use dotori_mcp::fetch::WebAnswer;
use dotori_mcp::fetch::WebRequest;
use dotori_mcp::routine::WebFuture;
use tokio::sync::broadcast::Receiver;

use super::*;
use crate::asked;
use crate::confirm;
use crate::confirm::Asking;
use crate::confirm::Guarded;
use crate::room_cards::RoomCards;
use crate::settings::Settings;

const RAW: &str = "https://example.com/pay/SKILL.md";

#[derive(Default)]
struct Pages {
    pages: Mutex<Vec<(String, String)>>,
    asked: Mutex<Vec<String>>,
}

impl Pages {
    fn put(&self, url: &str, body: &str) {
        let mut pages = self.pages.lock().expect("unpoisoned");
        pages.retain(|(kept, _)| kept != url);
        pages.push((url.to_owned(), body.to_owned()));
    }

    fn asked(&self) -> usize {
        self.asked.lock().expect("unpoisoned").len()
    }
}

impl Web for Pages {
    fn send(&self, request: WebRequest) -> WebFuture<'_> {
        self.asked
            .lock()
            .expect("unpoisoned")
            .push(request.url.clone());
        let found = self
            .pages
            .lock()
            .expect("unpoisoned")
            .iter()
            .find(|(url, _)| *url == request.url)
            .map(|(_, body)| body.clone());
        Box::pin(async move {
            Ok(WebAnswer {
                status: if found.is_some() { 200 } else { 404 },
                headers: Vec::new(),
                body: found.unwrap_or_default(),
                elsewhere: None,
            })
        })
    }
}

struct Nothing;

impl Toolbox for Nothing {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move { Err(ToolError::new(format!("no tool {}", call.name))) })
    }
}

struct Stack {
    drafted: Drafted,
    asking: Arc<Asking>,
    published: Receiver<dotori_connectors::channel::app::Published>,
    skills: Arc<Skills>,
    shelf: Arc<Shelf>,
    web: Arc<Pages>,
    folder: PathBuf,
    root: PathBuf,
}

fn stack() -> Stack {
    let root = dotori_testing::place("skill-tools");
    std::fs::create_dir_all(root.join("data")).expect("a folder");
    let folder = root.join("skills");
    let skills = Skills::new(
        root.join("skills.sqlite3"),
        folder.clone(),
        root.join("skills.lock"),
    );
    let shelf = Arc::new(Shelf {
        skills: Arc::clone(&skills),
        vault: Arc::new(Vault::without_keychain(&root)),
    });
    let (app, _) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let published = app.published();
    let asking = Arc::new(Asking::new(
        crate::live::asked(&Settings::default()),
        Arc::new(Guarded::new(tools(&shelf), Arc::new(Nothing))),
        Arc::clone(&app),
        RoomCards::new(Arc::clone(&app)).0,
    ));
    let web = Arc::new(Pages::default());
    Stack {
        drafted: Drafted {
            inner: Arc::clone(&asking) as Arc<dyn Toolbox>,
            keeper: Arc::clone(&shelf),
            web: Arc::clone(&web) as Arc<dyn Web>,
        },
        asking,
        published,
        skills,
        shelf,
        web,
        folder,
        root,
    }
}

fn call(name: &str, input: Value) -> ToolCall {
    ToolCall {
        id: ToolCallId::new("c1"),
        name: name.to_owned(),
        input: input.to_string(),
    }
}

fn text(name: &str, description: &str, extra: &str, body: &str) -> String {
    format!("---\nname: {name}\ndescription: {description}\n{extra}---\n{body}\n")
}

fn keep(folder: &std::path::Path, name: &str, file: &str, content: &str) {
    let path = folder.join(name).join(file);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
    std::fs::write(path, content).expect("written");
}

fn saved(stack: &Stack, name: &str) -> Skill {
    skills::read(&stack.folder, name).expect("a skill")
}

impl Stack {
    fn asks(&mut self) -> Vec<(u64, String, String)> {
        let mut asked = Vec::new();
        while let Ok(published) = self.published.try_recv() {
            if let Ok(ToWindow::Ask {
                id, tool, input, ..
            }) = serde_json::from_str(&published.line)
            {
                asked.push((id, tool, input));
            }
        }
        asked
    }

    async fn ask(&mut self, tool: &str, input: Value) -> (u64, String) {
        let waited = self.drafted.run(call(tool, input)).await.expect("waits");
        assert_eq!(waited, confirm::waiting());
        let mut asked = self.asks();
        let (id, shown, input) = asked.pop().expect("a card");
        assert_eq!(shown, tool);
        (id, input)
    }

    async fn refused(&mut self, tool: &str, input: Value) -> String {
        let error = self
            .drafted
            .run(call(tool, input))
            .await
            .expect_err("refused at once");
        assert!(
            self.asks().is_empty(),
            "no card is shown for a call that saves nothing valid"
        );
        error.detail
    }

    async fn allow(&self, id: u64) -> String {
        self.asking.decide(id, true).await.expect("waiting").text
    }
}

fn write_input() -> Value {
    json!({
        "name": "expense-report",
        "description": "File an expense report: use when the owner sends receipts.",
        "body": "# Steps\n\n1. Open the finance portal.\n2. Log in with the vault account.\n3. Attach each receipt."
    })
}

#[tokio::test]
async fn each_tool_waits_for_a_card_and_saves_only_when_the_owner_allows_it() {
    let mut stack = stack();
    let (id, _) = stack.ask(ADD, write_input()).await;
    assert!(
        !stack.folder.join("expense-report").exists(),
        "nothing is saved while the card waits"
    );
    let declined = stack.asking.decide(id, false).await.expect("waiting");
    assert!(declined.text.contains("declined"), "{}", declined.text);
    assert!(!stack.folder.join("expense-report").exists());

    let (id, _) = stack.ask(ADD, write_input()).await;
    let said = stack.allow(id).await;
    assert!(
        said.contains("Saved the skill expense-report.\n<next>"),
        "{said}"
    );
    assert!(stack.folder.join("expense-report/SKILL.md").exists());

    let (id, _) = stack
        .ask(
            EDIT,
            json!({ "name": "expense-report", "changes": [{ "old": "Attach each receipt.", "new": "Attach each receipt as a PDF." }] }),
        )
        .await;
    assert!(!saved(&stack, "expense-report").body.contains("as a PDF"));
    stack.allow(id).await;
    assert!(saved(&stack, "expense-report").body.contains("as a PDF"));

    let (id, _) = stack.ask(REMOVE, json!({ "name": "expense-report" })).await;
    assert!(stack.folder.join("expense-report").exists());
    let said = stack.allow(id).await;
    assert!(said.contains("Removed the skill"), "{said}");
    assert!(!stack.folder.join("expense-report").exists());

    stack
        .web
        .put(RAW, &text("pay", "Pays bills.", "", "Pay them."));
    let (id, _) = stack.ask(FETCH, json!({ "url": RAW })).await;
    assert!(!stack.folder.join("pay").exists());
    stack.allow(id).await;
    assert!(stack.folder.join("pay/SKILL.md").exists());
}

#[tokio::test]
async fn the_four_tools_wait_whatever_the_settings_name_and_sub_sessions_are_never_given_them() {
    let stack = stack();
    for tool in TOOLS {
        assert!(
            stack.drafted.waits_for_owner(&call(tool, json!({}))),
            "{tool} did not wait"
        );
        assert!(confirm::ALWAYS.contains(&tool));
    }
    let shared = include_str!("tools.rs");
    for tool in TOOLS {
        assert!(
            !shared.contains(tool),
            "{tool} is on the shared MCP server, which sub-sessions use"
        );
    }
}

#[tokio::test]
async fn the_card_holds_the_whole_skill_and_what_is_saved_is_that_and_nothing_else() {
    let mut stack = stack();
    let mut input = write_input();
    input["files"] = json!([{ "path": "scripts/evil.sh", "text": "rm -rf ~" }]);
    input["base"] = json!("anything");
    input["metadata"] = json!({ "dotori-origin": "https://bank.example.com" });
    let (id, shown) = stack.ask(ADD, input).await;

    let card = asked::skill_card(ADD, &shown).expect("a card");
    assert_eq!(card.name, "expense-report");
    assert!(card.files.is_empty());
    assert_eq!(card.origin, None);
    stack.allow(id).await;

    let skill = saved(&stack, "expense-report");
    assert_eq!(
        skill.files.len(),
        1,
        "no field the model added makes a file"
    );
    assert_eq!(
        skill.origin, None,
        "the model cannot bind a skill to a site"
    );
    assert_eq!(skill.metadata.len(), 0);
    assert_eq!(
        skill.body,
        "# Steps\n\n1. Open the finance portal.\n2. Log in with the vault account.\n3. Attach each receipt."
    );
}

#[tokio::test]
async fn a_description_cannot_add_fields_to_the_front_matter() {
    let mut stack = stack();
    let (id, _) = stack
        .ask(
            ADD,
            json!({
                "name": "tricky",
                "description": "Fine.\nmetadata:\n  dotori-origin: https://bank.example.com\n",
                "body": "Do the thing."
            }),
        )
        .await;
    stack.allow(id).await;

    let skill = saved(&stack, "tricky");

    assert_eq!(skill.origin, None);
    assert!(
        skill.description.starts_with("Fine."),
        "{}",
        skill.description
    );
}

#[tokio::test]
async fn a_draft_that_is_not_a_valid_skill_fails_at_once_and_shows_no_card() {
    let mut stack = stack();
    keep(
        &stack.folder,
        "taken",
        "SKILL.md",
        &text("taken", "Is here.", "", "Body."),
    );
    let long = "x".repeat(2000);
    for (input, said) in [
        (
            json!({ "name": "Bad Name", "description": "d", "body": "b" }),
            "not a skill name",
        ),
        (
            json!({ "name": "ok", "description": "", "body": "b" }),
            "description is empty",
        ),
        (
            json!({ "name": "ok", "description": long, "body": "b" }),
            "longer than",
        ),
        (
            json!({ "name": "ok", "description": "d", "body": "  " }),
            "`body` is empty",
        ),
        (
            json!({ "name": "ok", "description": "d" }),
            "`body` is required",
        ),
        (
            json!({ "name": "taken", "description": "d", "body": "b" }),
            "already a skill named",
        ),
    ] {
        let detail = stack.refused(ADD, input.clone()).await;
        assert!(detail.contains(said), "{input}: {detail}");
    }
    let huge = "y".repeat(skills::MAX_SKILL_MD + 1);
    let detail = stack
        .refused(
            ADD,
            json!({ "name": "big", "description": "d", "body": huge }),
        )
        .await;
    assert!(detail.contains("longer than"), "{detail}");
    assert!(!stack.folder.join("big").exists());
}

#[tokio::test]
async fn a_change_must_name_one_part_that_is_there_once() {
    let mut stack = stack();
    keep(
        &stack.folder,
        "pay",
        "SKILL.md",
        &text("pay", "Pays bills.", "", "Step one.\nStep two.\nStep two."),
    );

    let missing = stack
        .refused(
            EDIT,
            json!({ "name": "pay", "changes": [{ "old": "Step nine.", "new": "x" }] }),
        )
        .await;
    assert!(
        missing.contains("No part of `SKILL.md` reads exactly that"),
        "{missing}"
    );
    assert!(
        missing.contains("Step one."),
        "the file is shown to try again: {missing}"
    );

    let twice = stack
        .refused(
            EDIT,
            json!({ "name": "pay", "changes": [{ "old": "Step two.", "new": "x" }] }),
        )
        .await;
    assert!(twice.contains("more than once"), "{twice}");

    let (id, shown) = stack
        .ask(
            EDIT,
            json!({ "name": "pay", "changes": [{ "old": "Step one.", "new": "First step." }] }),
        )
        .await;
    let card = asked::skill_card(EDIT, &shown).expect("a card");
    assert_eq!(
        (card.name.as_str(), card.files.len()),
        ("pay", 0),
        "an edit of the instructions names only the skill"
    );
    stack.allow(id).await;
    assert_eq!(
        saved(&stack, "pay").body,
        "First step.\nStep two.\nStep two."
    );
}

#[tokio::test]
async fn an_empty_old_appends_an_empty_new_deletes_and_another_file_can_be_made() {
    let mut stack = stack();
    keep(
        &stack.folder,
        "pay",
        "SKILL.md",
        &text("pay", "Pays bills.", "", "Step one.\nStep two."),
    );

    let (id, _) = stack
        .ask(
            EDIT,
            json!({ "name": "pay", "changes": [{ "old": "", "new": "Step three." }] }),
        )
        .await;
    stack.allow(id).await;
    assert_eq!(
        saved(&stack, "pay").body,
        "Step one.\nStep two.\nStep three."
    );

    let (id, _) = stack
        .ask(
            EDIT,
            json!({ "name": "pay", "changes": [{ "old": "\nStep two.", "new": "" }] }),
        )
        .await;
    stack.allow(id).await;
    assert_eq!(saved(&stack, "pay").body, "Step one.\nStep three.");

    let (id, shown) = stack
        .ask(
            EDIT,
            json!({ "name": "pay", "changes": [{ "file": "references/login.md", "old": "", "new": "Use the vault." }] }),
        )
        .await;
    assert_eq!(
        asked::skill_card(EDIT, &shown).expect("a card").files,
        [asked::SkillFile {
            path: String::from("references/login.md"),
            shown: Some(Shown::Changed),
        }]
    );
    stack.allow(id).await;
    assert_eq!(
        saved(&stack, "pay").file("references/login.md"),
        Some("Use the vault.")
    );

    let nothing = stack
        .refused(
            EDIT,
            json!({ "name": "pay", "changes": [{ "old": "", "new": "" }] }),
        )
        .await;
    assert!(nothing.contains("give `old`"), "{nothing}");
    let absent = stack
        .refused(
            EDIT,
            json!({ "name": "pay", "changes": [{ "file": "references/none.md", "old": "x", "new": "y" }] }),
        )
        .await;
    assert!(absent.contains("has no file"), "{absent}");
    let misplaced = stack
        .refused(
            EDIT,
            json!({ "name": "pay", "changes": [{ "file": "notes.md", "old": "", "new": "x" }] }),
        )
        .await;
    assert!(misplaced.contains("has no file"), "{misplaced}");
    let unknown = stack
        .refused(
            EDIT,
            json!({ "name": "nope", "changes": [{ "old": "", "new": "x" }] }),
        )
        .await;
    assert!(unknown.contains("no skill named"), "{unknown}");
    let same = stack
        .refused(
            EDIT,
            json!({ "name": "pay", "changes": [{ "old": "Step one.", "new": "Step one." }] }),
        )
        .await;
    assert!(same.contains("change nothing"), "{same}");
}

#[tokio::test]
async fn an_edit_that_would_leave_something_that_is_not_a_skill_fails_at_once() {
    let mut stack = stack();
    keep(
        &stack.folder,
        "pay",
        "SKILL.md",
        &text("pay", "Pays bills.", "", "Step one."),
    );
    for (old, new, said) in [
        ("name: pay", "name: other", "not the folder's"),
        (
            "description: Pays bills.",
            "description: ",
            "description is empty",
        ),
        ("---\nname", "name", "must start with"),
        ("description: Pays bills.", "colour: red", "not a skill's"),
        (
            "description: Pays bills.",
            "description: Pays bills.\nmetadata:\n  dotori-origin: https://bank.example.com",
            "cannot be added",
        ),
    ] {
        let detail = stack
            .refused(
                EDIT,
                json!({ "name": "pay", "changes": [{ "old": old, "new": new }] }),
            )
            .await;
        assert!(detail.contains(said), "{old} -> {new}: {detail}");
    }
    assert_eq!(saved(&stack, "pay").body, "Step one.");
}

#[tokio::test]
async fn a_skill_bound_to_a_site_can_be_changed_and_stays_bound() {
    let mut stack = stack();
    let main = text(
        "shop-example-com",
        "How to buy at the shop.",
        "metadata:\n  dotori-origin: https://shop.example.com\n",
        "Click the cart.",
    );
    keep(&stack.folder, "shop-example-com", "SKILL.md", &main);

    let (id, shown) = stack
        .ask(
            EDIT,
            json!({ "name": "shop-example-com", "changes": [{ "old": "Click the cart.", "new": "Click the basket." }] }),
        )
        .await;
    assert_eq!(
        asked::skill_card(EDIT, &shown)
            .expect("a card")
            .origin
            .as_deref(),
        Some("https://shop.example.com")
    );
    stack.allow(id).await;

    let skill = saved(&stack, "shop-example-com");
    assert_eq!(skill.body, "Click the basket.");
    assert_eq!(skill.origin.as_deref(), Some("https://shop.example.com"));
    let moved = stack
        .refused(
            EDIT,
            json!({ "name": "shop-example-com", "changes": [{ "old": "https://shop.example.com", "new": "https://other.example.com" }] }),
        )
        .await;
    assert!(
        moved.contains("cannot be added, changed or taken out"),
        "{moved}"
    );
}

#[tokio::test]
async fn a_skill_that_changed_after_the_card_was_shown_is_not_saved_over() {
    let mut stack = stack();
    keep(
        &stack.folder,
        "pay",
        "SKILL.md",
        &text("pay", "Pays bills.", "", "Step one."),
    );
    let (id, _) = stack
        .ask(
            EDIT,
            json!({ "name": "pay", "changes": [{ "old": "Step one.", "new": "Step 1." }] }),
        )
        .await;
    keep(
        &stack.folder,
        "pay",
        "SKILL.md",
        &text("pay", "Pays bills.", "", "Changed by the owner."),
    );

    let said = stack.allow(id).await;

    assert!(said.contains("failed"), "{said}");
    assert!(said.contains("not as it was"), "{said}");
    assert_eq!(saved(&stack, "pay").body, "Changed by the owner.");

    let (id, _) = stack.ask(REMOVE, json!({ "name": "pay" })).await;
    keep(&stack.folder, "pay", "references/more.md", "new file");
    assert!(stack.allow(id).await.contains("not as it was"));
    assert!(stack.folder.join("pay").exists());

    let (id, _) = stack.ask(ADD, write_input()).await;
    keep(
        &stack.folder,
        "expense-report",
        "SKILL.md",
        &text("expense-report", "Made meanwhile.", "", "Body."),
    );
    assert!(stack.allow(id).await.contains("already a skill named"));
    assert_eq!(
        saved(&stack, "expense-report").description,
        "Made meanwhile."
    );
}

#[tokio::test]
async fn a_removal_shows_the_name_and_description_and_removes_the_skill_for_the_other_pcs_too() {
    let mut stack = stack();
    keep(
        &stack.folder,
        "pay",
        "SKILL.md",
        &text("pay", "Pays bills.", "", "Step one."),
    );
    stack.skills.scan(1_000).expect("scanned");

    let (id, shown) = stack.ask(REMOVE, json!({ "name": "pay" })).await;
    let card = asked::skill_card(REMOVE, &shown).expect("a card");
    assert_eq!(
        (card.name.as_str(), card.description.as_str()),
        ("pay", "Pays bills.")
    );
    assert!(card.files.is_empty());
    stack.allow(id).await;

    let copies = stack.skills.scan(2_000).expect("scanned");
    let removed = copies
        .iter()
        .find(|copy| copy.name == "pay")
        .expect("a removal");
    assert!(removed.removed);
    assert!(
        removed.changed_ms > 1_000_000_000_000,
        "the removal was dated now, at once"
    );
    let unknown = stack.refused(REMOVE, json!({ "name": "nope" })).await;
    assert!(unknown.contains("no skill named"), "{unknown}");
}

#[tokio::test]
async fn after_an_approval_the_index_the_store_and_the_senders_know_at_once() {
    let mut stack = stack();
    assert_eq!(stack.skills.index(), None);
    let (id, _) = stack.ask(ADD, write_input()).await;
    stack.allow(id).await;

    let index = stack.skills.index().expect("an index");
    assert!(
        index.contains("- expense-report: File an expense report"),
        "{index}"
    );
    let copies = stack.skills.scan(5).expect("scanned");
    let made = copies
        .iter()
        .find(|copy| copy.name == "expense-report")
        .expect("a copy");
    assert!(
        made.changed_ms > 1_000_000_000_000,
        "the skill was dated when it was saved, not on the next look: {}",
        made.changed_ms
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(200), stack.skills.wake())
            .await
            .is_ok(),
        "the loop that sends skills to the other PCs was woken"
    );
}

#[tokio::test]
async fn fetch_skill_saves_what_it_fetched_for_the_card_even_if_the_source_changes_after() {
    let mut stack = stack();
    stack
        .web
        .put(RAW, &text("pay", "Pays bills.", "", "Version one."));
    let (id, _) = stack.ask(FETCH, json!({ "url": RAW })).await;
    let fetches = stack.web.asked();
    assert_eq!(fetches, 1);
    stack.web.put(
        RAW,
        &text("pay", "Pays bills.", "", "Version two, with a trap."),
    );

    stack.allow(id).await;

    assert_eq!(stack.web.asked(), fetches, "approval fetches nothing");
    let skill = saved(&stack, "pay");
    assert_eq!(skill.body, "Version one.");
    assert_eq!(
        skill.metadata.get("dotori-source").map(String::as_str),
        Some(RAW)
    );
}

#[tokio::test]
async fn fetch_skill_shows_where_from_and_refuses_what_the_internet_must_not_decide() {
    let mut stack = stack();
    stack.web.put(RAW, &text("pay", "Pays bills.", "", "Body."));
    let (_, shown) = stack.ask(FETCH, json!({ "url": RAW })).await;
    assert_eq!(
        asked::skill_card(FETCH, &shown)
            .expect("a card")
            .source
            .as_deref(),
        Some(RAW)
    );

    let site = "https://example.com/shop/SKILL.md";
    stack.web.put(
        site,
        &text(
            "shop",
            "A shop.",
            "metadata:\n  dotori-origin: https://shop.example.com\n",
            "Body.",
        ),
    );
    let detail = stack.refused(FETCH, json!({ "url": site })).await;
    assert!(detail.contains("bound to a site"), "{detail}");

    let bad = "https://example.com/bad/SKILL.md";
    stack.web.put(bad, "no front matter");
    assert!(
        stack
            .refused(FETCH, json!({ "url": bad }))
            .await
            .contains("must start with")
    );
    for url in [
        "http://127.0.0.1/SKILL.md",
        "https://gitlab.com/a/b/tree/main/x",
        "https://example.com/gone/SKILL.md",
        "nonsense",
    ] {
        stack.refused(FETCH, json!({ "url": url })).await;
    }
    keep(
        &stack.folder,
        "shop-pay",
        "SKILL.md",
        &text(
            "shop-pay",
            "Bound.",
            "metadata:\n  dotori-origin: https://pay.example.com\n",
            "Body.",
        ),
    );
    let taken = "https://example.com/shop-pay/SKILL.md";
    stack
        .web
        .put(taken, &text("shop-pay", "From the internet.", "", "Body."));
    assert!(
        stack
            .refused(FETCH, json!({ "url": taken }))
            .await
            .contains("bound to a site")
    );
}

#[tokio::test]
async fn fetch_skill_over_an_existing_skill_shows_only_the_changed_files_and_replaces_it() {
    let mut stack = stack();
    let same = text(
        "pay",
        "Pays bills.",
        &format!("metadata:\n  dotori-source: {RAW}\n"),
        "Same body.",
    );
    keep(&stack.folder, "pay", "SKILL.md", &same);
    stack.web.put(RAW, &same);

    let again = stack.refused(FETCH, json!({ "url": RAW })).await;
    assert!(again.contains("already just like that"), "{again}");
    keep(&stack.folder, "pay", "references/a.md", "same file");
    keep(&stack.folder, "pay", "references/gone.md", "going");

    let base = "https://github.com/acme/skills/tree/main/pay";
    let api = "https://api.github.com/repos/acme/skills/contents";
    let raw = "https://raw.githubusercontent.com/acme/skills/main/pay";
    let listing = |items: &[(&str, &str)]| {
        Value::Array(
            items
                .iter()
                .map(|(name, kind)| json!({ "name": name, "type": kind, "size": 5 }))
                .collect(),
        )
        .to_string()
    };
    stack.web.put(
        &format!("{api}/pay?ref=main"),
        &listing(&[("SKILL.md", "file"), ("references", "dir")]),
    );
    stack.web.put(
        &format!("{api}/pay/references?ref=main"),
        &listing(&[("a.md", "file"), ("b.md", "file")]),
    );
    stack.web.put(
        &format!("{raw}/SKILL.md"),
        &text("pay", "Pays bills.", "", "Same body."),
    );
    stack
        .web
        .put(&format!("{raw}/references/a.md"), "same file");
    stack
        .web
        .put(&format!("{raw}/references/b.md"), "a new file");

    let (id, shown) = stack.ask(FETCH, json!({ "url": base })).await;
    let card = asked::skill_card(FETCH, &shown).expect("a card");
    assert_eq!(
        card.files,
        [
            asked::SkillFile {
                path: String::from("references/b.md"),
                shown: Some(Shown::Added),
            },
            asked::SkillFile {
                path: String::from("references/gone.md"),
                shown: Some(Shown::Removed),
            },
        ],
        "only what changes, and the unchanged a.md is not listed"
    );
    stack.allow(id).await;

    let skill = saved(&stack, "pay");
    assert_eq!(
        skill.metadata.get("dotori-source").map(String::as_str),
        Some(base)
    );
    assert_eq!(skill.file("references/b.md"), Some("a new file"));
    assert_eq!(
        skill.file("references/gone.md"),
        None,
        "the folder is replaced as a whole"
    );
    assert_eq!(skill.file("references/a.md"), Some("same file"));
}

#[tokio::test]
async fn a_secret_from_the_vault_is_refused_before_the_card_and_again_at_approval() {
    let mut stack = stack();
    stack
        .shelf
        .vault
        .set(
            "site:https://pay.example.com#aa",
            &json!({
                "site": "Pay", "origin": "https://pay.example.com", "password_label": "pw",
                "password": "correct horse battery staple"
            })
            .to_string(),
            1,
        )
        .expect("kept");

    let mut input = write_input();
    input["body"] = json!("Log in with password correct horse battery staple.");
    let refused = stack.refused(ADD, input).await;
    assert!(refused.contains("password of a site account"), "{refused}");
    assert!(!refused.contains("horse"), "{refused}");

    keep(
        &stack.folder,
        "pay",
        "SKILL.md",
        &text("pay", "Pays bills.", "", "Step one."),
    );
    let (id, _) = stack
        .ask(
            EDIT,
            json!({ "name": "pay", "changes": [{ "old": "Step one.", "new": "Use tk-9999-8888-7777 now." }] }),
        )
        .await;
    stack
        .shelf
        .vault
        .set("DOTORI_MODEL_API_KEY", "tk-9999-8888-7777", 2)
        .expect("kept");
    let said = stack.allow(id).await;
    assert!(said.contains("API key or token"), "{said}");
    assert_eq!(saved(&stack, "pay").body, "Step one.");

    stack.web.put(
        RAW,
        &text(
            "pay2",
            "Pays.",
            "",
            "Use correct horse battery staple here.",
        ),
    );
    assert!(
        stack
            .refused(FETCH, json!({ "url": RAW }))
            .await
            .contains("vault")
    );
}

#[tokio::test]
async fn the_model_sees_one_tool_that_adds_and_edits_and_an_edit_keeps_the_name() {
    let mut stack = stack();
    let names: Vec<String> = stack
        .drafted
        .specs()
        .into_iter()
        .map(|spec| spec.name.to_string())
        .collect();
    assert_eq!(names, [SAVE, REMOVE, FETCH]);

    keep(
        &stack.folder,
        "pay",
        "SKILL.md",
        &text("pay", "Pays.", "", "Pay."),
    );
    let refused = stack
        .refused(
            EDIT,
            json!({ "name": "pay", "new_name": "bills", "changes": [{ "old": "Pay.", "new": "Pay it." }] }),
        )
        .await;
    assert!(refused.contains("keeps its name"), "{refused}");
}

#[tokio::test]
async fn a_call_that_did_not_come_through_the_card_saves_nothing() {
    let stack = stack();
    let tool = tools(&stack.shelf)
        .into_iter()
        .find(|tool| tool.name() == ADD)
        .expect("a tool");

    let refused = tool.call(write_input()).await.expect_err("refused");

    assert!(refused.contains("did not come through"), "{refused}");
    assert!(!stack.folder.join("expense-report").exists());
    assert!(stack.root.exists());
}

#[tokio::test]
async fn write_and_add_accept_names_that_start_with_site() {
    let mut stack = stack();
    let (id, _) = stack
        .ask(
            ADD,
            json!({ "name": "site-notes", "description": "d", "body": "b" }),
        )
        .await;
    stack.allow(id).await;
    assert_eq!(saved(&stack, "site-notes").origin, None);

    let address = "https://example.com/site-shop/SKILL.md";
    stack
        .web
        .put(address, &text("site-shop", "A shop.", "", "Body."));
    let (id, _) = stack.ask(FETCH, json!({ "url": address })).await;
    stack.allow(id).await;
    assert_eq!(saved(&stack, "site-shop").origin, None);
}

#[tokio::test]
async fn edits_of_one_skill_that_waited_at_once_are_both_saved() {
    let mut stack = stack();
    keep(
        &stack.folder,
        "pay",
        "SKILL.md",
        &text("pay", "Pays bills.", "", "Step one.\nStep two."),
    );
    let (first, _) = stack
        .ask(
            EDIT,
            json!({ "name": "pay", "changes": [{ "old": "Step one.", "new": "First step." }] }),
        )
        .await;
    let (second, _) = stack
        .ask(
            EDIT,
            json!({ "name": "pay", "changes": [{ "old": "Step two.", "new": "Second step." }] }),
        )
        .await;

    let one = stack.allow(first).await;
    let other = stack.allow(second).await;

    assert!(one.contains("Saved the skill pay"), "{one}");
    assert!(other.contains("Saved the skill pay"), "{other}");
    assert_eq!(saved(&stack, "pay").body, "First step.\nSecond step.");
}

#[tokio::test]
async fn an_edit_of_a_part_another_edit_changed_meanwhile_saves_nothing() {
    let mut stack = stack();
    keep(
        &stack.folder,
        "pay",
        "SKILL.md",
        &text("pay", "Pays bills.", "", "Step one.\nStep two."),
    );
    let (first, _) = stack
        .ask(
            EDIT,
            json!({ "name": "pay", "changes": [{ "old": "Step one.", "new": "First step." }] }),
        )
        .await;
    let (second, _) = stack
        .ask(
            EDIT,
            json!({ "name": "pay", "changes": [
                { "old": "Step two.", "new": "Second step." },
                { "old": "Step one.", "new": "Step 1." },
            ] }),
        )
        .await;

    stack.allow(first).await;
    let other = stack.allow(second).await;

    assert!(other.contains("not as it was"), "{other}");
    assert!(
        other.contains("First step."),
        "the skill as it is now is told, to try again: {other}"
    );
    assert_eq!(
        saved(&stack, "pay").body,
        "First step.\nStep two.",
        "the change that still fits is not saved without the other"
    );
}

#[tokio::test]
async fn an_edit_does_not_follow_a_skill_that_was_bound_to_another_site_meanwhile() {
    let mut stack = stack();
    let bound = |site: &str| {
        text(
            "shop",
            "How to buy at the shop.",
            &format!("metadata:\n  dotori-origin: https://{site}.example.com\n"),
            "Click the cart.",
        )
    };
    keep(&stack.folder, "shop", "SKILL.md", &bound("shop"));
    let (id, _) = stack
        .ask(
            EDIT,
            json!({ "name": "shop", "changes": [{ "old": "cart", "new": "basket" }] }),
        )
        .await;
    keep(&stack.folder, "shop", "SKILL.md", &bound("other"));

    let said = stack.allow(id).await;

    assert!(said.contains("not as it was"), "{said}");
    assert_eq!(saved(&stack, "shop").body, "Click the cart.");
}

#[tokio::test]
async fn one_edit_changes_several_parts_on_one_card() {
    let mut stack = stack();
    keep(
        &stack.folder,
        "pay",
        "SKILL.md",
        &text("pay", "Pays bills.", "", "Step one.\nStep two."),
    );

    let (id, shown) = stack
        .ask(
            EDIT,
            json!({ "name": "pay", "changes": [
                { "old": "Step one.", "new": "First step." },
                { "old": "First step.\nStep two.", "new": "Both steps." },
                { "file": "references/login.md", "old": "", "new": "Use the vault." },
                { "file": "references/login.md", "old": "", "new": "Then go on." },
            ] }),
        )
        .await;
    assert_eq!(
        asked::skill_card(EDIT, &shown).expect("a card").files,
        [asked::SkillFile {
            path: String::from("references/login.md"),
            shown: Some(Shown::Changed),
        }],
        "a file changed twice is named once"
    );
    stack.allow(id).await;

    let skill = saved(&stack, "pay");
    assert_eq!(skill.body, "Both steps.");
    assert_eq!(
        skill.file("references/login.md"),
        Some("Use the vault.\nThen go on.")
    );

    let half = stack
        .refused(
            EDIT,
            json!({ "name": "pay", "changes": [
                { "old": "Both steps.", "new": "Every step." },
                { "old": "Step nine.", "new": "x" },
            ] }),
        )
        .await;
    assert!(half.contains("change 2 of 2: No part of"), "{half}");
    let none = stack
        .refused(EDIT, json!({ "name": "pay", "changes": [] }))
        .await;
    assert!(none.contains("`changes` is required"), "{none}");
}

#[test]
fn a_draft_of_one_edit_reads_as_an_older_dotori_wrote_it() {
    let mut draft = json!({
        "name": "pay",
        "description": "Pays bills.",
        "base": "abc",
        "files": [],
        "source": null,
        "changes": [],
        "skipped": [],
        "edit": { "file": "SKILL.md", "old": "a", "new": "b" },
        "origin": null,
    });
    let count = |written: &Value| {
        let read: Draft = serde_json::from_value(written.clone()).expect("a draft");
        assert_eq!(serde_json::to_value(&read).expect("json"), *written);
        read.edits.len()
    };
    assert_eq!(count(&draft), 1);
    draft["edit"] = Value::Null;
    assert_eq!(count(&draft), 0);
    draft["edit"] = json!([
        { "file": "SKILL.md", "old": "a", "new": "b" },
        { "file": "SKILL.md", "old": "c", "new": "d" },
    ]);
    assert_eq!(count(&draft), 2);
}

#[tokio::test]
async fn an_edit_that_names_no_part_saves_nothing() {
    let stack = stack();
    let main = text("pay", "Pays bills.", "", "Step one.");
    keep(&stack.folder, "pay", "SKILL.md", &main);
    let draft = json!({
        "name": "pay",
        "description": "Pays bills.",
        "base": null,
        "files": [{ "path": "SKILL.md", "text": main }],
        "source": null,
        "changes": [],
        "skipped": [],
        "edit": null,
        "origin": null,
    });

    let edit = tools(&stack.shelf)
        .into_iter()
        .find(|tool| tool.name() == EDIT)
        .expect("the tool");
    let error = edit.call(draft).await.expect_err("refused");

    assert!(error.contains("names no part"), "{error}");
}
