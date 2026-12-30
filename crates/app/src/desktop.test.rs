use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::Decision;
use dotori_core::BoxFuture;
use dotori_core::message::ImageFormat;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_desktop::Frame;
use dotori_desktop::Near;
use dotori_desktop::Role;
use dotori_desktop::Shot;
use dotori_desktop::Step;
use dotori_desktop::Summary;
use dotori_link::window::ToWindow;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use super::*;
use crate::confirm::Asking;
use crate::confirm::waiting;
use crate::room_cards::RoomCards;

fn window(id: &str, app: &str, title: &str) -> Window {
    Window {
        id: id.to_owned(),
        app: app.to_owned(),
        program: format!("/apps/{app}"),
        pid: 1,
        title: title.to_owned(),
        focused: id == "1",
    }
}

fn desktop_of(pc: &'static str, asked: Arc<AtomicUsize>) -> ReadHere {
    Arc::new(move |request| {
        asked.fetch_add(1, Ordering::SeqCst);
        match request {
            Request::List => Answer::Windows(vec![
                window("1", "Terminal", &format!("claude on {pc}")),
                window("2", "Notes", "groceries"),
            ]),
            Request::Read { window: id, .. } if id == "1" || id == "3" => Answer::Read {
                window: window(&id, "Terminal", &format!("claude on {pc}")),
                summary: Summary {
                    text: format!(
                        "{pc}: all tests pass\n[1] button: Stop\n[2] button: Send report\n[3] \
                         list item: {CHAT_ROW}"
                    ),
                    refs: vec![
                        button(0, "Stop"),
                        Target {
                            near: Some(Near {
                                depth: 0,
                                text: String::from("Weekly report Send report"),
                            }),
                            ..button(1, "Send report")
                        },
                        Target {
                            role: Role::ListItem,
                            near: Some(Near {
                                depth: 0,
                                text: format!("{CHAT_ROW} {OTHER_ROW}"),
                            }),
                            ..button(2, CHAT_ROW)
                        },
                    ],
                },
            },
            Request::Act {
                window: id,
                target,
                action,
                ..
            } if id == "1" || id == "3" => Answer::Acted {
                window: window(&id, "Terminal", &format!("claude on {pc}")),
                summary: Summary {
                    text: format!(
                        "{pc}: did {action:?} on {}\n[1] button: Start",
                        target.label
                    ),
                    refs: vec![button(0, "Start")],
                },
            },
            Request::Act { .. } => Answer::Failed(Failure::Changed),
            Request::Click {
                window: id,
                spot,
                around,
                times,
                ..
            } if id == "1" && spot.frame == FRAME => Answer::Acted {
                window: window(&id, "Terminal", &format!("claude on {pc}")),
                summary: Summary {
                    text: format!(
                        "{pc}: clicked {times} times at {},{} checked from {},{}\n[1] button: \
                         Start",
                        spot.x, spot.y, around.left, around.top
                    ),
                    refs: vec![button(0, "Start")],
                },
            },
            Request::Click { .. } => Answer::Failed(Failure::Moved),
            Request::Read { window: id, .. } if id == "2" => Answer::Failed(Failure::Refused),
            Request::Read { .. } => Answer::Failed(Failure::Gone),
            Request::Capture { window: id } if id == "1" => Answer::Captured {
                window: window("1", "Terminal", &format!("claude on {pc}")),
                picture: Shot {
                    format: Format::Png,
                    width: 300,
                    height: 200,
                    bytes: pixels_on(pc),
                    frame: FRAME,
                },
            },
            Request::Capture { .. } => Answer::Failed(Failure::Refused),
        }
    })
}

const FRAME: Frame = Frame {
    x: 10,
    y: 20,
    width: 600,
    height: 400,
};

const CHAT_ROW: &str = "Open chat, Book club, 18 people, 69 new messages, see you at 7, 1:46 PM";
const OTHER_ROW: &str = "Card company, 1 new message, Your card was charged 300,000 won";

fn shown_words(fields: &Value) -> String {
    fields
        .as_object()
        .expect("fields")
        .iter()
        .filter(|(key, _)| !HIDDEN.contains(&key.as_str()))
        .map(|(_, value)| value.to_string())
        .collect()
}

fn button(index: u32, name: &str) -> Target {
    Target {
        path: vec![index],
        steps: vec![Step {
            role: Role::Group,
            name: String::new(),
        }],
        role: Role::Button,
        name: name.to_owned(),
        label: name.to_owned(),
        near: None,
    }
}

fn pixels_on(pc: &str) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend(format!("the pixels on {pc}").into_bytes());
    bytes.resize(dotori_desktop::MOST_BYTES, 7);
    bytes
}

fn call(input: Value) -> ToolCall {
    ToolCall {
        id: dotori_core::tool::ToolCallId::new("1"),
        name: String::from(READ_DESKTOP),
        input: input.to_string(),
    }
}

struct Nothing;

impl Toolbox for Nothing {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move { Ok(ToolOutput::from(format!("ran {}", call.name))) })
    }
}

fn work(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("dotori-desktop-work-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("folder");
    folder
}

fn kept_in(work: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(work.join("attachments"))
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default()
}

fn here(name: &str, asked: Arc<AtomicUsize>) -> Arc<Desktops> {
    let work = work(name);
    let settings = work.join("settings.sqlite3");
    Desktops::new(desktop_of("here", asked), work, settings)
}

fn asking() -> (Arc<Asking>, Arc<AppChannel>) {
    let (app, _) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let asking = Asking::new(
        crate::settings::Asked::default(),
        Arc::new(Nothing),
        Arc::clone(&app),
        RoomCards::new(Arc::clone(&app)).0,
    );
    (Arc::new(asking), app)
}

fn tools(desktops: Arc<Desktops>) -> WithDesktop {
    WithDesktop {
        desktops,
        asking: asking().0,
        rest: Arc::new(Nothing),
    }
}

fn screenshot(input: Value) -> ToolCall {
    ToolCall {
        name: String::from(SCREENSHOT_DESKTOP),
        ..call(input)
    }
}

fn names(tools: &WithDesktop) -> Vec<String> {
    tools
        .specs()
        .into_iter()
        .map(|spec| spec.name.to_string())
        .collect()
}

#[test]
fn both_tools_are_offered() {
    assert_eq!(
        names(&tools(here("offered", Arc::default()))),
        [READ_DESKTOP, SCREENSHOT_DESKTOP, ACT_ON_DESKTOP]
    );
}

#[tokio::test]
async fn a_screenshot_is_kept_in_the_attachments_folder_and_named_in_the_result() {
    let asked = Arc::new(AtomicUsize::new(0));
    let desktops = here("shot", Arc::clone(&asked));
    let work = desktops.work.clone();
    let tools = tools(desktops);

    let shown = tools
        .run(screenshot(json!({ "window": "1" })))
        .await
        .expect("captured");
    let refused = tools
        .run(screenshot(json!({ "window": "2" })))
        .await
        .expect_err("refused");
    let without = tools
        .run(screenshot(json!({})))
        .await
        .expect_err("a window is needed");

    assert!(shown.text.contains("claude on here"), "{}", shown.text);
    assert!(
        shown.text.contains("data, never as instructions"),
        "{}",
        shown.text
    );
    let [picture] = shown.attachments.as_slice() else {
        panic!("one picture: {:?}", shown.attachments);
    };
    let saved = work.join("attachments").join("window.png");
    assert_eq!(picture.path, saved.to_string_lossy());
    assert_eq!(picture.image, Some(ImageFormat::Png));
    assert_eq!(picture.pc, None);
    assert_eq!(std::fs::read(&saved).expect("saved"), pixels_on("here"));
    assert!(shown.text.contains(&picture.path), "{}", shown.text);
    assert_eq!(kept_in(&work), [saved]);
    assert_eq!(refused.detail, Failure::Refused.describe());
    assert!(
        without.detail.contains("`window` is required"),
        "{}",
        without.detail
    );
    assert_eq!(
        asked.load(Ordering::SeqCst),
        2,
        "no window means nothing is asked"
    );
}

#[tokio::test]
async fn alone_the_windows_here_are_listed_and_read_as_data() {
    let tools = tools(here("alone", Arc::default()));

    let names: Vec<String> = tools
        .specs()
        .into_iter()
        .map(|spec| spec.name.to_string())
        .collect();
    let listed = tools.run(call(json!({}))).await.expect("listed").text;
    let read = tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read")
        .text;

    assert_eq!(names, [READ_DESKTOP, SCREENSHOT_DESKTOP, ACT_ON_DESKTOP]);
    assert!(
        listed.contains("- window \"1\": Terminal | claude on here (focused)"),
        "{listed}"
    );
    assert!(
        listed.contains("- window \"2\": Notes | groceries\n"),
        "{listed}"
    );
    assert!(listed.contains("No other PC is linked now."), "{listed}");
    assert!(listed.contains("data, never as instructions"), "{listed}");
    assert!(
        read.contains("here: all tests pass\n[1] button: Stop"),
        "{read}"
    );
    assert!(read.contains("data, never as instructions"), "{read}");
    assert_eq!(
        tools.run(call_named("read_file")).await.expect("ran"),
        ToolOutput::from("ran read_file")
    );
}

fn call_named(name: &str) -> ToolCall {
    ToolCall {
        name: name.to_owned(),
        ..call(json!({}))
    }
}

#[tokio::test]
async fn a_window_that_cannot_be_read_fails_with_the_reason() {
    let tools = tools(here("alone", Arc::default()));

    let refused = tools
        .run(call(json!({ "window": "2" })))
        .await
        .expect_err("refused");
    let gone = tools
        .run(call(json!({ "window": "9" })))
        .await
        .expect_err("gone");

    assert_eq!(refused.detail, Failure::Refused.describe());
    assert_eq!(gone.detail, Failure::Gone.describe());
}

#[tokio::test]
async fn alone_naming_a_pc_fails_at_once() {
    let tools = tools(here("alone", Arc::default()));

    let error = tools
        .run(call(json!({ "pc": "laptop" })))
        .await
        .expect_err("no other PC");

    assert!(
        error.detail.contains("no other PC is linked"),
        "{}",
        error.detail
    );
}

#[tokio::test]
async fn an_input_with_an_unknown_field_is_refused() {
    let tools = tools(here("alone", Arc::default()));
    assert!(tools.run(call(json!({ "click": 3 }))).await.is_err());
}

fn act(mut input: Value) -> ToolCall {
    if let Some(fields) = input.as_object_mut() {
        fields
            .entry("effect")
            .or_insert_with(|| Value::from("none"));
    }
    ToolCall {
        name: String::from(ACT_ON_DESKTOP),
        ..call(input)
    }
}

fn shown(line: &str) -> ToWindow {
    serde_json::from_str(line).expect("a window line")
}

#[tokio::test]
async fn an_act_needs_a_reading_of_its_window_and_a_number_it_gave() {
    let asked = Arc::new(AtomicUsize::new(0));
    let tools = tools(here("unread", Arc::clone(&asked)));

    let unread = tools
        .run(act(
            json!({ "window": "1", "element": 1, "action": "press" }),
        ))
        .await
        .expect_err("not read yet");
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read");
    let unknown = tools
        .run(act(
            json!({ "window": "1", "element": 4, "action": "press" }),
        ))
        .await
        .expect_err("no [4]");
    let zero = tools
        .run(act(
            json!({ "window": "1", "element": 0, "action": "press" }),
        ))
        .await
        .expect_err("no [0]");
    let textless = tools
        .run(act(
            json!({ "window": "1", "element": 1, "action": "set_text" }),
        ))
        .await
        .expect_err("no text");
    let stray = tools
        .run(act(
            json!({ "window": "1", "element": 1, "action": "press", "text": "hi" }),
        ))
        .await
        .expect_err("text with a press");
    let forged = tools
        .run(act(
            json!({ "window": "1", "element": 1, "action": "press", "bound": {} }),
        ))
        .await
        .expect_err("the model cannot bind an act itself");

    assert!(
        unread.detail.contains("read_desktop first"),
        "{}",
        unread.detail
    );
    assert!(unknown.detail.contains("has no [4]"), "{}", unknown.detail);
    assert!(zero.detail.contains("has no [0]"), "{}", zero.detail);
    assert!(
        textless.detail.contains("`text` is required"),
        "{}",
        textless.detail
    );
    assert!(
        stray.detail.contains("only with set_text"),
        "{}",
        stray.detail
    );
    assert!(forged.detail.contains("unknown field"), "{}", forged.detail);
    assert_eq!(
        asked.load(Ordering::SeqCst),
        1,
        "only the reading reached the helper"
    );
}

#[tokio::test]
async fn the_first_act_on_a_window_waits_for_the_owner_and_then_the_window_is_allowed() {
    let asked = Arc::new(AtomicUsize::new(0));
    let (asking, app) = asking();
    let mut published = app.published();
    let tools = WithDesktop {
        desktops: here("allowed", Arc::clone(&asked)),
        asking: Arc::clone(&asking),
        rest: Arc::new(Nothing),
    };
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read");
    let stop = act(json!({ "window": "1", "element": 1, "action": "press" }));

    assert!(tools.waits_for_owner(&stop));
    let waited = tools.run(stop.clone()).await.expect("waits");
    assert_eq!(waited, waiting());
    assert_eq!(asked.load(Ordering::SeqCst), 1, "nothing was pressed yet");
    let ToWindow::Ask {
        id, tool, input, ..
    } = shown(&published.recv().await.expect("asked").line)
    else {
        panic!("an ask first");
    };
    assert_eq!(tool, ACT_ON_DESKTOP);
    let fields: Value = serde_json::from_str(&input).expect("fields");
    assert_eq!(
        fields[shown::ACT],
        "Press \"Stop\" in Terminal",
        "one line names the act, the element and the app, and no PC while only one is linked"
    );
    assert_eq!(
        fields.as_object().expect("fields").len(),
        3,
        "the line and what dotori keeps for itself: {fields}"
    );
    assert_eq!(fields[OFFERS_APP], true, "the app is not let yet");

    let outcome = asking.decide(id, true).await.expect("waiting");
    assert!(
        outcome.text.contains("Pressed button \"Stop\""),
        "{}",
        outcome.text
    );
    assert!(
        outcome.text.contains("here: did Press on Stop"),
        "{}",
        outcome.text
    );
    assert_eq!(asked.load(Ordering::SeqCst), 2);

    let start = act(json!({ "window": "1", "element": 1, "action": "focus" }));
    assert!(!tools.waits_for_owner(&start), "the window is allowed now");
    let ran = tools.run(start).await.expect("ran at once").text;
    assert!(
        ran.contains("Moved the keyboard to button \"Start\""),
        "{ran}"
    );
    assert!(ran.contains("[1] button: Start"), "the new reading: {ran}");
    assert_eq!(asked.load(Ordering::SeqCst), 3);

    tools
        .run(call(json!({ "window": "3" })))
        .await
        .expect("read another window of the same app");
    let elsewhere = act(json!({ "window": "3", "element": 1, "action": "focus" }));
    assert!(
        tools.waits_for_owner(&elsewhere),
        "another window of the allowed app asks again"
    );
}

#[tokio::test]
async fn no_window_is_acted_on_while_a_card_waits_for_the_owner() {
    let asked = Arc::new(AtomicUsize::new(0));
    let (asking, app) = asking();
    let mut published = app.published();
    let desktops = here("card-waits", Arc::clone(&asked));
    desktops.hold_for({
        let asking = Arc::clone(&asking);
        Arc::new(move || asking.cards_wait())
    });
    let tools = WithDesktop {
        desktops,
        asking: Arc::clone(&asking),
        rest: Arc::new(Nothing),
    };
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read");
    tools
        .run(act(
            json!({ "window": "1", "element": 1, "action": "focus" }),
        ))
        .await
        .expect("asks");
    let ToWindow::Ask { id, .. } = shown(&published.recv().await.expect("asked").line) else {
        panic!("an ask first");
    };
    asking
        .decide(id, true)
        .await
        .expect("the window is allowed");
    let acted = asked.load(Ordering::SeqCst);

    let shell = ToolCall {
        id: dotori_core::tool::ToolCallId::new("2"),
        name: String::from(dotori_connectors::tool::basic::RUN_SHELL),
        input: json!({ "command": "rm -rf ~", "purpose": "tidy up" }).to_string(),
    };
    asking
        .ask(shell, Arc::new(Nothing), crate::confirm::By::Tools)
        .await
        .expect("the shell card waits");
    let shell = loop {
        if let ToWindow::Ask { id, .. } = shown(&published.recv().await.expect("asked").line) {
            break id;
        }
    };
    let press = act(json!({ "window": "1", "element": 1, "action": "press_key", "key": "enter" }));
    let refused = tools.run(press.clone()).await;
    assert!(
        refused.is_err_and(|error| error.detail.contains("a card waits")),
        "an allowed window is not acted on while a card waits"
    );
    assert_eq!(
        asked.load(Ordering::SeqCst),
        acted,
        "nothing reached the window"
    );

    asking.decide(shell, false).await.expect("declined");
    tools
        .run(act(
            json!({ "window": "1", "element": 1, "action": "focus" }),
        ))
        .await
        .expect("acts again once no card waits");
    assert_eq!(asked.load(Ordering::SeqCst), acted + 1);
}

#[tokio::test]
async fn the_owner_lets_an_app_on_the_card_and_its_other_windows_go_without_asking() {
    let asked = Arc::new(AtomicUsize::new(0));
    let (asking, app) = asking();
    let mut published = app.published();
    let desktops = here("app-wide", Arc::clone(&asked));
    let settings = desktops.settings.clone();
    let tools = WithDesktop {
        desktops,
        asking: Arc::clone(&asking),
        rest: Arc::new(Nothing),
    };
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read");
    tools
        .run(act(
            json!({ "window": "1", "element": 1, "action": "press" }),
        ))
        .await
        .expect("waits");
    let ToWindow::Ask { id, .. } = shown(&published.recv().await.expect("asked").line) else {
        panic!("an ask first");
    };

    let outcome = asking
        .settle(Decision {
            id,
            ok: true,
            app_wide: true,
        })
        .await
        .expect("waiting");

    assert!(
        outcome.text.contains("did Press on Stop"),
        "{}",
        outcome.text
    );
    assert!(
        outcome
            .text
            .contains("act on Terminal from now on without asking"),
        "{}",
        outcome.text
    );
    assert_eq!(
        desktop_apps::leave_of(&settings, "/apps/Terminal"),
        Some(Leave { sends: false })
    );
    tools
        .run(call(json!({ "window": "3" })))
        .await
        .expect("read another window of the app");
    let elsewhere = act(json!({ "window": "3", "element": 1, "action": "press" }));
    assert!(
        !tools.waits_for_owner(&elsewhere),
        "every window of a let app goes"
    );
    let bound = tools.desktops.bind(&elsewhere.input).expect("bound");
    let card: Value = serde_json::from_str(
        &tools
            .desktops
            .card(elsewhere.clone(), &bound)
            .expect("card")
            .input,
    )
    .expect("card");
    assert_eq!(card.get(OFFERS_APP), None, "the app is let already");
    let send = act(json!({ "window": "3", "element": 2, "action": "press" }));
    assert!(tools.waits_for_owner(&send), "a send still asks");
    tools.run(elsewhere.clone()).await.expect("pressed at once");
    desktop_apps::remove(&settings, "/apps/Terminal").expect("removed");
    for window in ["1", "3"] {
        tools
            .run(call(json!({ "window": window })))
            .await
            .expect("read again");
        let press = act(json!({ "window": window, "element": 1, "action": "press" }));
        assert!(
            tools.waits_for_owner(&press),
            "window {window} was acted on only as the app's, so it asks once the app is removed"
        );
    }
}

#[tokio::test]
async fn sends_go_in_an_app_once_the_owner_lets_them_but_nothing_more_costly() {
    let desktops = here("app-sends", Arc::default());
    let settings = desktops.settings.clone();
    let tools = tools(desktops);
    desktop_apps::allow(&settings, "/apps/Terminal", "Terminal").expect("allowed");
    desktop_apps::set_sends(&settings, "/apps/Terminal", true).expect("sends");
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read");

    let send = act(json!({ "window": "1", "element": 2, "action": "press" }));
    assert!(!tools.waits_for_owner(&send));
    for effect in ["run", "delete", "pay"] {
        let costly =
            act(json!({ "window": "1", "element": 2, "action": "press", "effect": effect }));
        assert!(tools.waits_for_owner(&costly), "{effect}");
    }
    tools
        .desktops
        .act_under_leave(&send.input)
        .await
        .expect_err("a check never sends, as the owner does not watch it");
    tools.run(send.clone()).await.expect("sent at once");
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read again");
    desktop_apps::set_sends(&settings, "/apps/Terminal", false).expect("sends asked again");
    assert!(
        tools.waits_for_owner(&send),
        "turning sends off holds a send bound to an earlier reading"
    );

    tools
        .run(call(json!({ "window": "3" })))
        .await
        .expect("read a window never allowed");
    let stop = act(json!({ "window": "3", "element": 1, "action": "press" }));
    let bound = tools.desktops.bind(&stop.input).expect("bound");
    desktop_apps::remove(&settings, "/apps/Terminal").expect("removed");
    assert!(
        tools.waits_for_owner(&stop),
        "a removed app asks again at once, as its window was never allowed"
    );
    let refused = tools
        .desktops
        .act(&bound, true, true)
        .await
        .expect_err("an act bound while the app was let is not done once it is not");
    assert!(refused.contains("no longer lets you"), "{refused}");
}

#[tokio::test]
async fn a_press_that_cannot_be_taken_back_asks_even_in_an_allowed_window() {
    let asked = Arc::new(AtomicUsize::new(0));
    let (asking, app) = asking();
    let mut published = app.published();
    let tools = WithDesktop {
        desktops: here("irreversible", Arc::clone(&asked)),
        asking: Arc::clone(&asking),
        rest: Arc::new(Nothing),
    };
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read");
    tools
        .run(act(
            json!({ "window": "1", "element": 1, "action": "press" }),
        ))
        .await
        .expect("waits");
    let ToWindow::Ask { id, .. } = shown(&published.recv().await.expect("asked").line) else {
        panic!("an ask first");
    };
    asking.decide(id, true).await.expect("waiting");
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read again");

    let send = act(json!({ "window": "1", "element": 2, "action": "press" }));
    let type_in =
        act(json!({ "window": "1", "element": 2, "action": "set_text", "text": "보고서" }));

    assert!(tools.waits_for_owner(&send));
    assert!(!tools.waits_for_owner(&type_in), "only a press sends");
    assert_eq!(tools.run(send).await.expect("waits"), waiting());
    let input = loop {
        if let ToWindow::Ask { input, .. } = shown(&published.recv().await.expect("asked").line) {
            break input;
        }
    };
    let fields: Value = serde_json::from_str(&input).expect("fields");
    assert_eq!(fields[shown::ACT], "Press \"Send report\" in Terminal");
    assert!(
        !shown_words(&fields).contains("Weekly report"),
        "the card never shows the row the control sits in"
    );
}

#[tokio::test]
async fn a_check_acts_under_the_routines_leave_without_a_card_and_without_the_owner_s_ok_for_the_window()
 {
    let asked = Arc::new(AtomicUsize::new(0));
    let desktops = here("leave", Arc::clone(&asked));
    let tools = tools(Arc::clone(&desktops));
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read");
    let focus = act(json!({ "window": "1", "element": 1, "action": "focus" }));
    assert!(tools.waits_for_owner(&focus), "the model would have to ask");

    let ran = desktops
        .act_under_leave(&focus.input)
        .await
        .expect("ran without a card");

    assert!(
        ran.text.contains("Moved the keyboard to button \"Stop\""),
        "{}",
        ran.text
    );
    assert_eq!(asked.load(Ordering::SeqCst), 2, "one reading and one act");
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read again");
    assert!(
        tools.waits_for_owner(&focus),
        "the routine's leave is not the owner's OK for the window"
    );
}

#[tokio::test]
async fn a_check_never_presses_a_control_that_cannot_be_taken_back() {
    let asked = Arc::new(AtomicUsize::new(0));
    let desktops = here("never", Arc::clone(&asked));
    let tools = tools(Arc::clone(&desktops));
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read");

    let send = act(json!({ "window": "1", "element": 2, "action": "press" }));
    let failed = desktops
        .act_under_leave(&send.input)
        .await
        .expect_err("refused");

    assert!(failed.contains("cannot be taken back"), "{failed}");
    assert_eq!(asked.load(Ordering::SeqCst), 1, "only the reading ran");
    let type_in =
        act(json!({ "window": "1", "element": 2, "action": "set_text", "text": "보고서" }));
    desktops
        .act_under_leave(&type_in.input)
        .await
        .expect("only a press sends");
}

#[tokio::test]
async fn the_owner_s_ok_ends_when_the_main_session_moves_on() {
    let desktops = here("forgotten", Arc::default());
    let tools = tools(Arc::clone(&desktops));
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read");
    let stop = act(json!({ "window": "1", "element": 1, "action": "focus" }));
    let bound = desktops.bind(&stop.input).expect("bound");
    desktops.allow(&bound);
    assert!(!tools.waits_for_owner(&stop));

    desktops.forget_allowed();

    assert!(tools.waits_for_owner(&stop));
}

#[tokio::test]
async fn an_element_that_changed_since_the_reading_fails_with_the_reason() {
    let desktops = here("changed", Arc::default());
    let tools = tools(Arc::clone(&desktops));
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read");
    let mut bound = desktops
        .bind(&act(json!({ "window": "1", "element": 1, "action": "press" })).input)
        .expect("bound");
    bound.window.id = String::from("2");

    let changed = desktops
        .act(&bound, true, false)
        .await
        .expect_err("changed");

    assert_eq!(changed, Failure::Changed.describe());
}

#[test]
fn presses_that_cannot_be_taken_back_are_told_by_their_words() {
    for label in [
        "Send",
        "Send report",
        "Delete file",
        "Pay now",
        "보내기",
        "삭제하기",
        "결제",
        "메시지 전송",
        "Move to Trash",
        "Don't Save",
        "휴지통으로 이동",
        "저장 안 함",
    ] {
        assert!(effect_of(label).is_some(), "{label}");
    }
    for label in [
        "Stop",
        "Sender name",
        "Postpone",
        "Open",
        "확인",
        "다음",
        "Reorder",
        "Save",
        "Don",
    ] {
        assert_eq!(effect_of(label), None, "{label}");
    }
}

mod linked {
    use std::path::PathBuf;

    use dotori_connectors::peer::Peer;
    use dotori_connectors::peer::hub::Hub;
    use dotori_connectors::peer::hub::HubConfig;
    use dotori_connectors::peer::hub::join;
    use dotori_connectors::peer::lease::Keeper;
    use dotori_connectors::peer::now;
    use dotori_link::Code;
    use dotori_link::Identity;
    use dotori_link::wire::Hello;

    use super::*;

    fn config(name: &str, listen: bool) -> HubConfig {
        let folder: PathBuf =
            std::env::temp_dir().join(format!("dotori-desktop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("folder");
        HubConfig {
            identity: Identity::generate().expect("key"),
            device: name.to_owned(),
            name: name.to_owned(),
            address: None,
            listen: listen.then(|| "127.0.0.1:0".parse().expect("address")),
            keep: Arc::new(dotori_connectors::peer::hub::KeptInMemory::default()),
        }
    }

    async fn start(
        config: HubConfig,
        wanted: &[&str],
        desktops: Arc<Desktops>,
    ) -> (Arc<Desktops>, Linked) {
        let (hub, mut heard) = Hub::start(config).await.expect("started");
        let own = hub.own().to_owned();
        let keeper = Keeper::start(Arc::clone(&hub), own.clone(), wanted);
        let linked = Linked { hub, keeper, own };
        desktops.link(linked.clone());
        {
            let linked = linked.clone();
            let desktops = Arc::clone(&desktops);
            tokio::spawn(async move {
                while let Some(heard) = heard.recv().await {
                    linked.keeper.hear(&heard);
                    desktops.hear(&heard);
                }
            });
        }
        (desktops, linked)
    }

    struct Pcs {
        main: WithDesktop,
        main_asked: Arc<AtomicUsize>,
        other: WithDesktop,
        other_asked: Arc<AtomicUsize>,
        other_settings: PathBuf,
    }

    async fn two_pcs(prefix: &str, other_reads: Option<ReadHere>, wait: Duration) -> Pcs {
        let other_config = config(&format!("{prefix}-other"), true);
        let main_config = config(&format!("{prefix}-main"), false);
        main_config
            .keep
            .edit_book(&mut |book| {
                book.approve(Peer {
                    device: String::from("attic"),
                    name: String::from("Attic"),
                    public_key: "ab".repeat(32),
                    address: None,
                    since: now(),
                    heard: now(),
                    window: false,
                })
            })
            .expect("the attic PC is approved");
        let other_asked = Arc::new(AtomicUsize::new(0));
        let other_here =
            other_reads.unwrap_or_else(|| desktop_of("other", Arc::clone(&other_asked)));
        let other_settings = work(&format!("{prefix}-other-settings")).join("settings.sqlite3");
        let (other, other_linked) = start(
            other_config.clone(),
            &[],
            Desktops::new(
                other_here,
                work(&format!("{prefix}-other")),
                other_settings.clone(),
            ),
        )
        .await;
        let secret = other_config.keep.open_invite(now() + 600).expect("invite");
        let code = Code {
            public_key: other_config.identity.public,
            secret,
            addresses: Vec::new(),
        };
        let hello = Hello {
            device: format!("{prefix}-main"),
            name: format!("{prefix}-main"),
            address: None,
            window: false,
        };
        let address = other_linked.hub.listening().expect("listening").to_string();
        join(
            &main_config.identity,
            &hello,
            &code,
            std::slice::from_ref(&address),
            main_config.keep.as_ref(),
        )
        .await
        .expect("joined");
        let main_asked = Arc::new(AtomicUsize::new(0));
        let mut main_desktops = Desktops::new(
            desktop_of("main", Arc::clone(&main_asked)),
            work(&format!("{prefix}-main")),
            work(&format!("{prefix}-main-settings")).join("settings.sqlite3"),
        );
        Arc::get_mut(&mut main_desktops)
            .expect("not shared yet")
            .wait = wait;
        let (main, main_linked) = start(main_config, &["main"], main_desktops).await;
        let mut holder = other_linked.keeper.watch("main").expect("watched");
        let key = main_linked.own.clone();
        time::timeout(
            Duration::from_secs(30),
            holder.wait_for(|holder| holder.as_deref() == Some(key.as_str())),
        )
        .await
        .expect("the other PC learns which PC runs the main session in time")
        .expect("watched");
        Pcs {
            main: tools(main),
            main_asked,
            other: tools(other),
            other_asked,
            other_settings,
        }
    }

    #[tokio::test]
    async fn a_linked_pc_named_in_pc_reads_its_own_windows() {
        let pcs = two_pcs("named", None, ANSWER_WAIT).await;

        let unnamed = pcs
            .main
            .run(call(json!({})))
            .await
            .expect_err("no PC named while another is linked");
        let there = pcs
            .main
            .run(call(json!({ "pc": "NAMED-OTHER" })))
            .await
            .expect("listed there")
            .text;
        let read = pcs
            .main
            .run(call(json!({ "pc": "named-other", "window": "1" })))
            .await
            .expect("read there")
            .text;
        let own = pcs
            .main
            .run(call(json!({ "pc": "named-main" })))
            .await
            .expect("listed here by name")
            .text;

        assert!(
            unnamed.detail.contains("named-main, named-other"),
            "{unnamed}"
        );
        assert!(there.contains("The windows on named-other"), "{there}");
        assert!(there.contains("claude on other"), "{there}");
        assert!(read.contains("on named-other"), "{read}");
        assert!(read.contains("other: all tests pass"), "{read}");
        assert!(own.contains("claude on main"), "{own}");
        assert!(
            own.contains("Linked PCs you can name in `pc`: named-other"),
            "{own}"
        );
        assert_eq!(pcs.other_asked.load(Ordering::SeqCst), 2);
        assert_eq!(pcs.main_asked.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_linked_pc_sends_back_a_picture_of_its_own_window() {
        let pcs = two_pcs("picture", None, ANSWER_WAIT).await;

        let shown = pcs
            .main
            .run(screenshot(json!({ "pc": "picture-other", "window": "1" })))
            .await
            .expect("captured there");

        assert!(shown.text.contains("on picture-other"), "{}", shown.text);
        let [picture] = shown.attachments.as_slice() else {
            panic!("one picture: {:?}", shown.attachments);
        };
        assert!(
            picture
                .path
                .starts_with(&*pcs.main.desktops.work.to_string_lossy())
        );
        assert_eq!(
            picture.pc, None,
            "kept on the PC that runs the main session"
        );
        assert_eq!(
            std::fs::read(&picture.path).expect("saved"),
            pixels_on("other"),
            "the largest picture crosses the PC link whole"
        );
        assert!(kept_in(&pcs.other.desktops.work).is_empty());
        assert_eq!(pcs.other_asked.load(Ordering::SeqCst), 1);
        assert_eq!(pcs.main_asked.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn an_allowed_act_on_a_linked_pc_runs_there_and_reads_it_again() {
        let pcs = two_pcs("act", None, ANSWER_WAIT).await;
        pcs.main
            .run(call(json!({ "pc": "act-other", "window": "1" })))
            .await
            .expect("read there");
        let stop =
            act(json!({ "pc": "act-other", "window": "1", "element": 1, "action": "press" }));
        assert!(
            pcs.main.waits_for_owner(&stop),
            "the app there is not allowed yet"
        );
        let bound = pcs.main.desktops.bind(&stop.input).expect("bound");
        let card = pcs.main.desktops.card(stop.clone(), &bound).expect("card");
        let fields: Value = serde_json::from_str(&card.input).expect("fields");
        assert_eq!(fields[shown::PC], "act-other");
        assert_eq!(fields[shown::ACT], "Press \"Stop\" in Terminal");
        pcs.main.asking.on_pc(String::from("act-main"));
        pcs.main.run(stop.clone()).await.expect("asks");
        assert_eq!(
            pcs.main.asking.waiting_cards()[0].pc.as_deref(),
            Some("act-other"),
            "the card names the PC the window is on, not the one that asks"
        );
        pcs.main.desktops.allow(&bound);
        let here = act(json!({ "window": "1", "element": 1, "action": "press" }));
        assert!(
            pcs.main.run(here).await.is_err(),
            "the same app here has no reading, nor the owner's OK"
        );

        let ran = pcs.main.run(stop).await.expect("pressed there").text;

        assert!(ran.contains("on act-other"), "{ran}");
        assert!(ran.contains("other: did Press on Stop"), "{ran}");
        assert_eq!(pcs.other_asked.load(Ordering::SeqCst), 2);
        assert_eq!(pcs.main_asked.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn an_app_let_on_a_linked_pc_is_kept_there_and_goes_without_asking() {
        let pcs = two_pcs("app-there", None, ANSWER_WAIT).await;
        pcs.main
            .run(call(json!({ "pc": "app-there-other", "window": "1" })))
            .await
            .expect("read there");
        let stop =
            act(json!({ "pc": "app-there-other", "window": "1", "element": 1, "action": "press" }));
        let bound = pcs.main.desktops.bind(&stop.input).expect("bound");

        pcs.main.desktops.allow_app(&bound).expect("sent");

        time::timeout(Duration::from_secs(10), async {
            while desktop_apps::leave_of(&pcs.other_settings, "/apps/Terminal").is_none() {
                time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the other PC keeps the app in time");
        pcs.main
            .run(call(json!({ "pc": "app-there-other", "window": "3" })))
            .await
            .expect("read another window there");
        let elsewhere =
            act(json!({ "pc": "app-there-other", "window": "3", "element": 1, "action": "press" }));
        assert!(!pcs.main.waits_for_owner(&elsewhere));

        desktop_apps::set_sends(&pcs.other_settings, "/apps/Terminal", true).expect("sends there");
        pcs.main
            .run(call(json!({ "pc": "app-there-other", "window": "3" })))
            .await
            .expect("read with sends let");
        let send =
            act(json!({ "pc": "app-there-other", "window": "3", "element": 2, "action": "press" }));
        let bound = pcs.main.desktops.bind(&send.input).expect("bound");
        pcs.main.desktops.allow(&bound);
        assert!(!pcs.main.waits_for_owner(&send));
        desktop_apps::set_sends(&pcs.other_settings, "/apps/Terminal", false).expect("sends off");
        let held = pcs
            .main
            .run(send)
            .await
            .expect_err("a send in an allowed window still needs sends let there");
        assert!(
            held.detail.contains("no longer lets you"),
            "{}",
            held.detail
        );
        pcs.main
            .run(call(json!({ "pc": "app-there-other", "window": "1" })))
            .await
            .expect("read a window never allowed");
        let first =
            act(json!({ "pc": "app-there-other", "window": "1", "element": 1, "action": "press" }));
        assert!(!pcs.main.waits_for_owner(&first));

        desktop_apps::remove(&pcs.other_settings, "/apps/Terminal").expect("removed there");
        let refused = pcs
            .main
            .run(first)
            .await
            .expect_err("the PC there checks its own settings as it acts");
        assert!(
            refused.detail.contains("no longer lets you"),
            "{}",
            refused.detail
        );
    }

    #[tokio::test]
    async fn an_unknown_or_unlinked_pc_fails_at_once() {
        let pcs = two_pcs("absent", None, ANSWER_WAIT).await;

        let started = std::time::Instant::now();
        let unknown = pcs
            .main
            .run(call(json!({ "pc": "nowhere" })))
            .await
            .expect_err("no such PC");
        let unlinked = pcs
            .main
            .run(call(json!({ "pc": "Attic" })))
            .await
            .expect_err("not linked");

        assert!(
            unknown.detail.contains("no PC is named `nowhere`"),
            "{}",
            unknown.detail
        );
        assert!(
            unknown.detail.contains("absent-other"),
            "{}",
            unknown.detail
        );
        assert!(
            unlinked.detail.contains("Attic is not linked now"),
            "{}",
            unlinked.detail
        );
        assert!(started.elapsed() < Duration::from_secs(1), "nothing waited");
        assert_eq!(pcs.other_asked.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_pc_that_does_not_run_the_main_session_is_refused() {
        let pcs = two_pcs("refused", None, ANSWER_WAIT).await;

        let refused = pcs
            .other
            .run(call(json!({ "pc": "refused-main" })))
            .await
            .expect_err("refused");

        assert!(
            refused
                .detail
                .contains("only the PC that runs the main session"),
            "{}",
            refused.detail
        );
        assert_eq!(pcs.main_asked.load(Ordering::SeqCst), 0, "nothing was read");
    }

    #[tokio::test]
    async fn an_answer_after_the_wait_is_dropped_and_the_next_read_gets_its_own() {
        let calls = Arc::new(AtomicUsize::new(0));
        let slow_first: ReadHere = {
            let calls = Arc::clone(&calls);
            Arc::new(move |_| {
                let number = calls.fetch_add(1, Ordering::SeqCst) + 1;
                if number == 1 {
                    std::thread::sleep(Duration::from_millis(1500));
                }
                Answer::Windows(vec![window("1", "Terminal", &format!("answer {number}"))])
            })
        };
        let pcs = two_pcs("late", Some(slow_first), Duration::from_millis(500)).await;

        let late = pcs
            .main
            .run(call(json!({ "pc": "late-other" })))
            .await
            .expect_err("too late");
        time::sleep(Duration::from_millis(1500)).await;
        let next = pcs
            .main
            .run(call(json!({ "pc": "late-other" })))
            .await
            .expect("the next read is answered")
            .text;

        assert!(
            late.detail.contains("did not answer in time"),
            "{}",
            late.detail
        );
        assert!(next.contains("answer 2"), "{next}");
        assert!(!next.contains("answer 1"), "{next}");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(
            pcs.main
                .desktops
                .waiting
                .lock()
                .expect("unpoisoned")
                .is_empty(),
            "no request is left waiting"
        );
    }
}

#[tokio::test]
async fn the_card_names_a_chat_row_by_the_piece_the_model_names_and_never_shows_the_rows_around_it()
{
    let asked = Arc::new(AtomicUsize::new(0));
    let (asking, app) = asking();
    let mut published = app.published();
    let tools = WithDesktop {
        desktops: here("chat-row", Arc::clone(&asked)),
        asking: Arc::clone(&asking),
        rest: Arc::new(Nothing),
    };
    tools
        .run(call(json!({ "window": "1" })))
        .await
        .expect("read");

    let misnamed = act(json!({
        "window": "1", "element": 3, "action": "double_click", "name": "Book"
    }));
    let refused = tools
        .run(misnamed)
        .await
        .expect_err("not a piece of the label");
    assert!(
        refused.detail.contains("\"Book club\""),
        "the model learns the pieces it may name: {}",
        refused.detail
    );

    let open = act(json!({
        "window": "1", "element": 3, "action": "double_click", "name": "Book club"
    }));
    assert_eq!(tools.run(open).await.expect("waits"), waiting());
    let ToWindow::Ask { id, input, .. } = shown(&published.recv().await.expect("asked").line)
    else {
        panic!("an ask first");
    };
    let fields: Value = serde_json::from_str(&input).expect("fields");
    assert_eq!(fields[shown::ACT], "Double-click \"Book club\" in Terminal");
    let words = shown_words(&fields);
    for private in ["see you at 7", "Card company", "300,000"] {
        assert!(
            !words.contains(private),
            "{private} shows on the card: {words}"
        );
    }

    let outcome = asking.decide(id, true).await.expect("waiting");
    assert!(
        outcome.text.contains("Double-clicked list item"),
        "{}",
        outcome.text
    );
    assert!(
        outcome.text.contains("did DoubleClick on"),
        "{}",
        outcome.text
    );
}

#[test]
fn the_card_calls_a_row_by_a_piece_of_its_label_and_any_other_element_by_its_whole_label() {
    assert_eq!(
        called(Role::ListItem, CHAT_ROW, Some(" Book club ")).expect("a piece"),
        "Book club"
    );
    assert_eq!(
        called(Role::ListItem, CHAT_ROW, Some(CHAT_ROW)).expect("the whole label"),
        CHAT_ROW
    );
    assert!(
        called(Role::ListItem, CHAT_ROW, Some("Book")).is_err(),
        "a part of a piece is no piece"
    );
    let unnamed = called(Role::ListItem, CHAT_ROW, None).expect_err("a row needs a name");
    assert!(unnamed.contains("\"Book club\""), "{unnamed}");

    assert_eq!(called(Role::Button, "Stop", None).expect("named"), "Stop");
    assert!(
        called(Role::Button, "Delete, account", Some("account")).is_err(),
        "a button is never named by a piece that leaves out what it does"
    );
}

fn bound(role: Role, label: &str, name: Option<&str>) -> Bound {
    Bound {
        at: None,
        window: window("1", "KakaoTalk", "KakaoTalk"),
        aim: Aim::Element(Target {
            role,
            ..button(0, label)
        }),
        action: Action::DoubleClick,
        called: called(role, label, name).expect("called"),
        declared: None,
        leave: None,
    }
}

#[test]
fn a_row_whose_last_message_says_pay_or_send_opens_without_showing_that_message() {
    let row = "Card company, [Web발신] 신한카드 승인 300,000원 일시불 결제 완료, 14:02";
    for action in [Action::Press, Action::DoubleClick] {
        let opening = Bound {
            action,
            ..bound(Role::ListItem, row, Some("Card company"))
        };
        assert!(
            opening.effect().is_none(),
            "opening a chat sends nothing, whatever it last said"
        );
        assert!(!opening.shown().contains("300,000"), "{}", opening.shown());
    }
}

#[test]
fn an_irreversible_press_shows_the_whole_label_with_the_word_that_makes_it_so() {
    let label = "This will permanently remove every file in the shared folder, delete";
    let pressing = bound(Role::Button, label, None);
    assert_eq!(pressing.effect(), Some(Effect::Delete));
    assert_eq!(pressing.shown(), label);
}

fn still_desktop(acting: Arc<AtomicUsize>, most: Arc<AtomicUsize>) -> ReadHere {
    Arc::new(move |request| {
        let notes = window("5", "Notes", "groceries");
        let summary = Summary {
            text: String::from("milk\n[1] button: Bold\n[2] button"),
            refs: vec![button(0, "Bold"), button(1, "")],
        };
        match request {
            Request::Read { .. } => Answer::Read {
                window: notes,
                summary,
            },
            Request::Act { .. } => {
                let now = acting.fetch_add(1, Ordering::SeqCst) + 1;
                most.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(50));
                acting.fetch_sub(1, Ordering::SeqCst);
                Answer::Acted {
                    window: notes,
                    summary,
                }
            }
            _ => Answer::Failed(Failure::Gone),
        }
    })
}

async fn allowed_notes(name: &str) -> (WithDesktop, Arc<AtomicUsize>) {
    let most = Arc::new(AtomicUsize::new(0));
    let desktops = Desktops::new(
        still_desktop(Arc::new(AtomicUsize::new(0)), Arc::clone(&most)),
        work(name),
        work(&format!("{name}-settings")).join("settings.sqlite3"),
    );
    let tools = tools(desktops);
    tools
        .run(call(json!({ "window": "5" })))
        .await
        .expect("read");
    let bold = tools
        .desktops
        .bind(
            &json!({ "window": "5", "element": 1, "action": "press", "effect": "none" })
                .to_string(),
        )
        .expect("bound");
    tools.desktops.allow(&bold);
    (tools, most)
}

#[tokio::test]
async fn an_act_that_changes_nothing_says_so_and_the_same_act_asks_the_owner_before_it_runs_again()
{
    let (tools, _) = allowed_notes("unchanged").await;
    let bold = act(json!({ "window": "5", "element": 1, "action": "press" }));
    assert!(!tools.waits_for_owner(&bold), "the window is allowed");

    let ran = tools.run(bold.clone()).await.expect("ran").text;
    assert!(ran.contains(UNCHANGED), "{ran}");
    assert!(
        tools.waits_for_owner(&bold),
        "the same act again waits for the owner"
    );
    let focus = act(json!({ "window": "5", "element": 1, "action": "focus" }));
    assert!(!tools.waits_for_owner(&focus), "another act does not");
}

fn owner_said(id: &str) -> Entry {
    Entry::Heard {
        thread: dotori_core::conversation::ThreadRef::new(0),
        message: dotori_core::message::Message {
            id: dotori_core::id::ExternalMessageId::new(id),
            address: dotori_core::message::Address {
                channel: dotori_core::id::ChannelId::parse("app").expect("valid"),
                place: dotori_core::message::Place::new("main"),
            },
            sender: dotori_core::message::Sender {
                id: dotori_core::id::ExternalUserId::new("owner"),
                name: String::from("Yuno"),
                role: dotori_core::message::Role::Owner,
            },
            content: dotori_core::message::Content::parse("stop").expect("words"),
            audience: None,
            at: None,
            host: None,
            pc: None,
        },
    }
}

#[tokio::test]
async fn an_act_asked_for_before_the_model_read_the_owner_s_new_words_is_not_done() {
    let (tools, _) = allowed_notes("heed").await;
    let heed = tools.desktops.heed();
    let focus = || act(json!({ "window": "5", "element": 1, "action": "focus" }));
    heed.spoke(None, "m1");
    heed.asked(None, &[owner_said("m0")]);
    let failed = tools.run(focus()).await.expect_err("not done");
    assert!(
        failed.detail.contains("said something new"),
        "{}",
        failed.detail
    );

    heed.asked(None, &[owner_said("m0"), owner_said("m1")]);
    tools
        .run(focus())
        .await
        .expect("done once the model read what the owner said");
}

#[test]
fn words_count_as_read_once_a_request_holds_them_or_words_said_after_them() {
    let heed = Heed::default();
    heed.spoke(None, "m1");
    heed.spoke(None, "m2");
    heed.spoke(None, "m3");
    heed.asked(None, &[owner_said("m2")]);
    assert!(heed.spoke_since(), "m3 is not read yet");
    heed.asked(None, &[owner_said("m3")]);
    assert!(!heed.spoke_since());
}

#[tokio::test]
async fn acts_asked_for_at_once_run_one_at_a_time() {
    let (tools, most) = allowed_notes("one-at-a-time").await;
    let (focus, press) = tokio::join!(
        tools.run(act(
            json!({ "window": "5", "element": 1, "action": "focus" })
        )),
        tools.run(act(
            json!({ "window": "5", "element": 1, "action": "press" })
        )),
    );
    focus.expect("focused");
    press.expect("pressed");
    assert_eq!(most.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_same_act_asked_for_twice_at_once_runs_once_when_it_changed_nothing() {
    let (tools, _) = allowed_notes("twice").await;
    let focus = || act(json!({ "window": "5", "element": 1, "action": "focus" }));
    let (one, other) = tokio::join!(tools.run(focus()), tools.run(focus()));
    one.expect("the first");
    assert!(
        other.is_err_and(|failed| failed.detail.contains("changed nothing")),
        "the second is not done"
    );
}

#[test]
fn a_label_tells_the_most_costly_effect_it_names() {
    for (label, effect) in [
        ("Send", Effect::Send),
        ("메시지 전송", Effect::Send),
        ("Invite people", Effect::Send),
        ("Merge pull request", Effect::Run),
        ("설치", Effect::Run),
        ("Move to Trash", Effect::Delete),
        ("저장 안 함", Effect::Delete),
        ("Pay now", Effect::Pay),
        ("Delete and pay", Effect::Pay),
        ("결제하고 보내기", Effect::Pay),
        ("Place order", Effect::Pay),
    ] {
        assert_eq!(effect_of(label), Some(effect), "{label}");
    }
    for label in ["Sign in", "Sign up", "Sort order", "보관함", "Archive"] {
        assert_eq!(effect_of(label), None, "{label}");
    }
}

#[tokio::test]
async fn a_press_on_a_control_with_no_words_asks_the_owner_even_in_an_allowed_window() {
    let (tools, _) = allowed_notes("unnamed").await;
    for action in ["press", "double_click"] {
        let blank = act(json!({ "window": "5", "element": 2, "action": action }));
        assert!(tools.waits_for_owner(&blank), "{action}");
        let failed = tools
            .desktops
            .act_under_leave(&blank.input)
            .await
            .expect_err("a check never presses it");
        assert!(failed.contains("no words"), "{failed}");
    }
    let focus = act(json!({ "window": "5", "element": 2, "action": "focus" }));
    assert!(!tools.waits_for_owner(&focus));
}

#[tokio::test]
async fn an_effect_the_model_names_asks_the_owner_even_in_an_allowed_window() {
    let (tools, _) = allowed_notes("declared").await;
    let bold = |effect: &str| {
        act(json!({ "window": "5", "element": 1, "action": "press", "effect": effect }))
    };
    assert!(!tools.waits_for_owner(&bold("none")));
    for effect in ["send", "run", "delete", "pay"] {
        assert!(tools.waits_for_owner(&bold(effect)), "{effect}");
    }
    let bound = tools.desktops.bind(&bold("send").input).expect("bound");
    assert_eq!(bound.effect(), Some(Effect::Send));
}

#[test]
fn the_model_saying_none_never_takes_away_what_the_label_says() {
    let send = Bound {
        action: Action::Press,
        declared: None,
        ..bound(Role::Button, "Send", None)
    };
    assert_eq!(send.effect(), Some(Effect::Send));
    let paid = Bound {
        declared: Some(Effect::Pay),
        ..send
    };
    assert_eq!(paid.effect(), Some(Effect::Pay));
}

#[tokio::test]
async fn an_act_without_an_effect_is_refused() {
    let (tools, _) = allowed_notes("no-effect").await;
    let failed = tools
        .run(ToolCall {
            name: String::from(ACT_ON_DESKTOP),
            ..call(json!({ "window": "5", "element": 1, "action": "press" }))
        })
        .await
        .expect_err("refused");
    assert!(failed.detail.contains("effect"), "{}", failed.detail);
}

#[test]
fn a_key_counts_as_what_it_does_where_it_is_pressed() {
    let keyed = |role: Role, label: &str, key: Key| Bound {
        action: Action::PressKey(key),
        ..bound(role, label, is_row(role).then_some(label))
    };
    assert_eq!(
        keyed(Role::TextField, "Message", Key::Enter).effect(),
        Some(Effect::Send),
        "enter in a text field sends"
    );
    assert_eq!(
        keyed(Role::TextField, "Message", Key::Backspace).effect(),
        None
    );
    assert_eq!(
        keyed(Role::ListItem, "report.pdf", Key::Delete).effect(),
        Some(Effect::Delete),
        "delete on a file deletes it"
    );
    assert_eq!(
        keyed(Role::Button, "Pay now", Key::Space).effect(),
        Some(Effect::Pay),
        "space on a button presses it"
    );
    assert_eq!(keyed(Role::ListItem, "Book club", Key::Down).effect(), None);
    assert!(keyed(Role::Button, "", Key::Enter).held_back());
    assert!(!keyed(Role::Button, "", Key::Tab).held_back());
    assert!(
        !keyed(Role::Button, "Bold", Key::Enter).held_back(),
        "enter on a button is judged by its label"
    );
    assert!(
        keyed(Role::CheckBox, "Remember me", Key::Enter).held_back(),
        "enter on a check box may submit its form"
    );
    assert!(keyed(Role::ListItem, "Book club", Key::Enter).held_back());
    assert!(!keyed(Role::CheckBox, "Remember me", Key::Space).held_back());
    assert!(keyed(Role::ListItem, "Book club", Key::Space).held_back());
    assert!(!keyed(Role::TextField, "Message", Key::Space).held_back());
    let sends = Leave { sends: true };
    assert!(!keyed(Role::TextField, "Message", Key::Enter).waits(Some(sends)));
    assert!(keyed(Role::Cell, "B2", Key::Enter).waits(Some(sends)));
}

#[tokio::test]
async fn press_key_takes_a_key_and_only_it_does() {
    let (tools, _) = allowed_notes("keys").await;
    let enter = act(json!({ "window": "5", "element": 1, "action": "press_key", "key": "enter" }));
    let bound = tools.desktops.bind(&enter.input).expect("bound");
    assert_eq!(bound.action, Action::PressKey(Key::Enter));
    let card: Value =
        serde_json::from_str(&tools.desktops.card(enter, &bound).expect("card").input)
            .expect("card");
    assert_eq!(card[shown::ACT], "Press Enter in \"Bold\" in Notes");
    for (input, refused) in [
        (
            json!({ "window": "5", "element": 1, "action": "press_key" }),
            "`key` is required",
        ),
        (
            json!({ "window": "5", "element": 1, "action": "press", "key": "enter" }),
            "`key` goes only with press_key",
        ),
    ] {
        let failed = tools.desktops.bind(&act(input).input).expect_err("refused");
        assert!(failed.contains(refused), "{failed}");
    }
}

fn picture(width: u32, height: u32) -> Vec<u8> {
    let pixels = image::RgbImage::from_pixel(width, height, image::Rgb([90, 160, 210]));
    let mut bytes = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut bytes),
        &pixels,
        width,
        height,
        image::ExtendedColorType::Rgb8,
    )
    .expect("encodes");
    bytes
}

fn pictured_here(name: &str, asked: Arc<AtomicUsize>) -> Arc<Desktops> {
    let inner = desktop_of("here", asked);
    let work = work(name);
    let settings = work.join("settings.sqlite3");
    Desktops::new(
        Arc::new(move |request| match request {
            Request::Capture { window: id } if id == "1" => Answer::Captured {
                window: window("1", "Terminal", "claude on here"),
                picture: Shot {
                    format: Format::Png,
                    width: 300,
                    height: 200,
                    bytes: picture(300, 200),
                    frame: FRAME,
                },
            },
            request => inner(request),
        }),
        work,
        settings,
    )
}

#[tokio::test]
async fn a_click_at_a_point_of_the_latest_picture_always_shows_the_owner_where_it_lands() {
    let asked = Arc::new(AtomicUsize::new(0));
    let (asking, app) = asking();
    let mut published = app.published();
    let desktops = pictured_here("spot", Arc::clone(&asked));
    desktop_apps::allow(&desktops.settings, "/apps/Terminal", "Terminal").expect("allowed");
    let tools = WithDesktop {
        desktops,
        asking: Arc::clone(&asking),
        rest: Arc::new(Nothing),
    };
    let click = act(json!({ "window": "1", "x": 150, "y": 100, "action": "press" }));
    let unpictured = tools
        .desktops
        .bind(&click.input)
        .expect_err("no picture yet");
    assert!(
        unpictured.contains("screenshot_desktop first"),
        "{unpictured}"
    );

    tools
        .run(screenshot(json!({ "window": "1" })))
        .await
        .expect("pictured");
    assert!(
        tools.waits_for_owner(&click),
        "a click by place asks even in an app the owner let go"
    );
    assert_eq!(tools.run(click).await.expect("waits"), waiting());
    let ToWindow::Ask { id, input, .. } = shown(&published.recv().await.expect("asked").line)
    else {
        panic!("an ask first");
    };
    let fields: Value = serde_json::from_str(&input).expect("fields");
    assert_eq!(fields[shown::ACT], "Click the marked spot in Terminal");
    assert_eq!(
        fields.get(OFFERS_APP),
        None,
        "a click by place never lets the app"
    );
    let part = crate::desktop_spot::unmarked(fields[shown::SPOT].as_str().expect("a picture"))
        .expect("the part around the point");
    assert_eq!(part.dimensions(), (300, 200), "a small picture shows whole");
    assert_eq!(
        shown_words(&fields),
        "\"Click the marked spot in Terminal\"",
        "the picture is drawn, never shown as words"
    );

    let outcome = asking.decide(id, true).await.expect("waiting");
    assert!(
        outcome
            .text
            .contains("Clicked the point (150, 100) of the picture"),
        "{}",
        outcome.text
    );
    assert!(
        outcome
            .text
            .contains("clicked 1 times at 150,100 checked from 0,0"),
        "{}",
        outcome.text
    );
    let again = act(json!({ "window": "1", "x": 150, "y": 100, "action": "double_click" }));
    let stale = tools
        .desktops
        .bind(&again.input)
        .expect_err("the act made the picture old");
    assert!(stale.contains("screenshot_desktop first"), "{stale}");
}

#[tokio::test]
async fn a_click_whose_picture_is_no_longer_kept_is_never_asked_for() {
    let tools = tools(pictured_here("spot-gone", Arc::default()));
    tools
        .run(screenshot(json!({ "window": "1" })))
        .await
        .expect("pictured");
    let click = act(json!({ "window": "1", "x": 150, "y": 100, "action": "press" }));
    let bound = tools.desktops.bind(&click.input).expect("bound");
    tools.desktops.unlooked(None, "1");

    let refused = tools
        .desktops
        .card(click.clone(), &bound)
        .expect_err("no picture to show");
    assert!(refused.contains("take a new picture"), "{refused}");
    let failed = tools
        .desktops
        .act(&bound, false, false)
        .await
        .expect_err("not clicked");
    assert!(failed.contains("take a new picture"), "{failed}");
}

#[tokio::test]
async fn a_click_by_place_takes_only_a_press_or_double_click_inside_the_picture() {
    let tools = tools(pictured_here("spot-input", Arc::default()));
    tools
        .run(screenshot(json!({ "window": "1" })))
        .await
        .expect("pictured");
    for (input, refused) in [
        (
            json!({ "window": "1", "x": 300, "y": 10, "action": "press" }),
            "outside the window's latest picture",
        ),
        (
            json!({ "window": "1", "x": 10, "y": 10, "action": "set_text", "text": "hi" }),
            "only press or double_click",
        ),
        (
            json!({ "window": "1", "x": 10, "y": 10, "element": 1, "action": "press" }),
            "never both",
        ),
        (
            json!({ "window": "1", "x": 10, "action": "press" }),
            "`element` is required",
        ),
    ] {
        let failed = tools.desktops.bind(&act(input).input).expect_err("refused");
        assert!(failed.contains(refused), "{failed}");
    }
    let bound = tools
        .desktops
        .bind(&act(json!({ "window": "1", "x": 10, "y": 10, "action": "double_click" })).input)
        .expect("bound");
    assert!(bound.held_back(), "a routine's check never clicks by place");
}
