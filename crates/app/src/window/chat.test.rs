use crate::worded::outcome::Tone;
use crate::worded::outcome::came;
use crate::worded::outcome::ran_face;
use dotori_link::window::RanFace;
use dotori_link::window::RanNote;
use dotori_link::window::RanOutput;
use dotori_link::window::RanTone;
use std::collections::BTreeMap;

use dotori_core::llm::Failure;
use dotori_link::quote::SpeakerForm;
use dotori_link::window::JobEnd;
use dotori_link::window::JobRan;
use dotori_link::window::Spot;
use gpui::Modifiers;
use gpui::MouseButton;
use gpui::TestAppContext;
use gpui::VisualTestContext;
use gpui::point;

use super::page_card::BrowserAsk;
use super::*;
use crate::language::Language;
use crate::link::Update;
use crate::window::motion::HOVER;
use crate::window::parts::COPIED_FOR;
use crate::window::screen::CardShown;
use crate::window::skeleton::Awaited;
use crate::window::tests::click;
use crate::window::tokens::QUOTE;
use crate::window::tokens::QUOTE_LAP;
use crate::words::of;
use crate::words::speak;

pub(super) struct Said(mpsc::UnboundedReceiver<FromWindow>);

impl Said {
    pub(super) fn try_recv(&mut self) -> Result<FromWindow, mpsc::error::TryRecvError> {
        loop {
            match self.0.try_recv()? {
                FromWindow::Watched { .. } => continue,
                said => return Ok(said),
            }
        }
    }

    fn watched(&mut self) -> Vec<bool> {
        let mut said = Vec::new();
        while let Ok(line) = self.0.try_recv() {
            if let FromWindow::Watched { watched, .. } = line {
                said.push(watched);
            }
        }
        said
    }
}

pub(super) struct Wired {
    pub(super) updates: mpsc::UnboundedSender<Update>,
    pub(super) said: Said,
    pub(super) shown: mpsc::UnboundedSender<crate::screen_link::Seen>,
    browser: mpsc::UnboundedReceiver<serde_json::Value>,
}

pub(super) fn open(cx: &mut TestAppContext) -> (Entity<ChatView>, &mut VisualTestContext, Wired) {
    let (updates_tx, updates) = mpsc::unbounded_channel();
    let (say, said) = mpsc::unbounded_channel();
    let (shown, seen) = mpsc::unbounded_channel();
    let (send, browser) = mpsc::unbounded_channel();
    cx.update(|cx| {
        cx.bind_keys(crate::window::input::bindings(cx));
        cx.bind_keys(bindings(cx));
        crate::window::focus::install(cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        ChatView::new(
            Link { updates, say },
            ScreenLink { seen, send },
            None,
            false,
            window,
            cx,
        )
    });
    (
        view,
        cx,
        Wired {
            updates: updates_tx,
            said: Said(said),
            shown,
            browser,
        },
    )
}

fn type_and_send(view: &Entity<ChatView>, cx: &mut VisualTestContext, text: &str) {
    cx.update(|window, cx| {
        let field = view.read(cx).input.focus_handle(cx);
        window.focus(&field, cx);
    });
    cx.simulate_input(text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

#[gpui::test]
fn enter_in_a_field_outside_the_conversation_leaves_the_draft_unsent(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    cx.update(|window, cx| {
        let field = view.read(cx).input.focus_handle(cx);
        window.focus(&field, cx);
    });
    cx.simulate_input("half written");

    cx.update(|window, cx| {
        let outside = view.read(cx).keys.clone();
        window.focus(&outside, cx);
        window.dispatch_action(Box::new(Submit), cx);
    });
    cx.run_until_parked();

    assert!(wired.said.try_recv().is_err(), "the draft was sent");
    assert_eq!(
        view.read_with(cx, |view, cx| view.input.read(cx).text().to_owned()),
        "half written"
    );
}

fn open_settings(cx: &mut VisualTestContext) {
    open_drawer(cx);
    click(cx, "side-settings");
}

fn open_drawer(cx: &mut VisualTestContext) {
    click(cx, "menu");
    settle_drawer(cx);
}

fn settle_drawer(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(crate::window::motion::EXPAND.duration * 2);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

#[gpui::test]
fn enter_sends_what_the_owner_typed_and_clears_the_field(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();

    type_and_send(&view, cx, "안녕");

    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Say {
            quote: None,
            files: Vec::new(),
            carried: Vec::new(),
            text: String::from("안녕"),
            id: None,
            topic: None,
        })
    );
    view.read_with(cx, |view, cx| assert_eq!(view.input.read(cx).text(), ""));
}

#[gpui::test]
fn nothing_is_sent_before_the_window_reaches_dotori(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);

    type_and_send(&view, cx, "안녕");
    wired
        .updates
        .send(Update::Down(String::from("dotori closed the connection")))
        .expect("sent");
    cx.run_until_parked();
    type_and_send(&view, cx, "안녕");

    assert!(wired.said.try_recv().is_err());
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.input.read(cx).text(),
            "안녕",
            "what the splash hid took nothing, and what was not sent stays"
        )
    });
}

#[gpui::test]
fn a_command_card_names_its_pc_beside_the_title_also_once_answered(cx: &mut TestAppContext) {
    let (_, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let input = r#"{"command":"ls -la"}"#;
    for (id, pc) in [(7, Some("work")), (8, None)] {
        wired
            .updates
            .send(Update::Event(ToWindow::Ask {
                id,
                tool: String::from("run_shell"),
                input: String::from(input),
                at: 0,
                face: Some(crate::asked::face("run_shell", input, pc)),
            }))
            .expect("sent");
    }
    for answered in [false, true] {
        if answered {
            wired
                .updates
                .send(Update::Event(ToWindow::Decided { id: 7, ok: false }))
                .expect("sent");
        }
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let title = cx.debug_bounds("ask-title-7").expect("the title");
        let pc = cx.debug_bounds("ask-pc-7").expect("the PC");
        assert_eq!(pc.center().y, title.center().y);
        assert!(pc.left() >= title.right());
    }
    assert!(cx.debug_bounds("ask-pc-8").is_none(), "no PC is guessed");
}

#[gpui::test]
fn the_owner_lets_an_app_from_a_desktop_card_that_offers_it(cx: &mut TestAppContext) {
    let (_, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for (id, offers) in [(7, true), (8, false)] {
        wired
            .updates
            .send(Update::Event(ToWindow::Ask {
                id,
                tool: String::from(crate::desktop::ACT_ON_DESKTOP),
                input: serde_json::json!({
                    crate::desktop::shown::ACT: "KakaoTalk에서 '보내기' 누르기",
                    crate::desktop::OFFERS_APP: offers,
                })
                .to_string(),
                at: 0,
                face: None,
            }))
            .expect("sent");
    }
    cx.run_until_parked();

    click(cx, "allow-app-7");

    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Decide {
            id: 7,
            ok: true,
            app_wide: true
        })
    );
    assert!(
        cx.debug_bounds("allow-app-8").is_none(),
        "a card for an app let already offers no more"
    );
}

#[gpui::test]
fn a_card_for_a_click_by_place_draws_the_marked_part_of_the_picture(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let pixels = image::RgbImage::from_pixel(120, 80, image::Rgb([90, 160, 210]));
    let mut png = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        &pixels,
        120,
        80,
        image::ExtendedColorType::Rgb8,
    )
    .expect("encodes");
    let picture = dotori_desktop::Shot {
        format: dotori_desktop::Format::Png,
        width: 120,
        height: 80,
        bytes: png,
        frame: dotori_desktop::Frame::default(),
    };
    let marked = crate::desktop_spot::marked(&picture, 60, 40).expect("marked");
    for (id, spot) in [(9, marked.as_str()), (10, "not a picture")] {
        wired
            .updates
            .send(Update::Event(ToWindow::Ask {
                id,
                tool: String::from(crate::desktop::ACT_ON_DESKTOP),
                input: serde_json::json!({
                    crate::desktop::shown::ACT: "KakaoTalk에서 사진에 표시한 곳 누르기",
                    crate::desktop::shown::SPOT: spot,
                })
                .to_string(),
                at: 0,
                face: None,
            }))
            .expect("sent");
    }
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        let Some(attach::Thumb::Ready(drawn)) = view.spots.get(&9) else {
            panic!("the part is drawn");
        };
        assert_eq!((drawn.size(0).width.0, drawn.size(0).height.0), (120, 80));
        assert!(
            matches!(view.spots.get(&10), Some(attach::Thumb::Unreadable)),
            "what is not a picture draws nothing"
        );
    });
    assert!(cx.debug_bounds("spot-9").is_some());
}

#[gpui::test]
fn the_owner_allows_or_declines_a_call_from_its_card(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for id in [7, 8] {
        wired
            .updates
            .send(Update::Event(ToWindow::Ask {
                id,
                tool: String::from("run_shell"),
                input: String::from(r#"{"command":"ls"}"#),
                at: 0,
                face: None,
            }))
            .expect("sent");
    }
    cx.run_until_parked();

    click(cx, "allow-7");
    click(cx, "decline-8");

    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Decide {
            id: 7,
            ok: true,
            app_wide: false
        })
    );
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Decide {
            id: 8,
            ok: false,
            app_wide: false
        })
    );
    wired
        .updates
        .send(Update::Event(ToWindow::Decided { id: 7, ok: true }))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.decided.get(&7), Some(&Some(true)));
    });
}

#[gpui::test]
fn what_the_owner_types_on_a_form_card_goes_to_the_daemon_and_leaves_the_card(
    cx: &mut TestAppContext,
) {
    use dotori_link::form::Closed;
    use dotori_link::form::Form;

    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for (id, login) in [(5, false), (6, true)] {
        wired
            .updates
            .send(Update::Event(ToWindow::Form {
                id,
                form: Form::Secret {
                    name: String::from("todoist"),
                    hosts: vec![String::from("api.todoist.com")],
                    login,
                    commands: false,
                    replaces: None,
                },
                at: 0,
                face: None,
            }))
            .expect("sent");
    }
    cx.run_until_parked();
    let token = view.read_with(cx, |view, _| {
        assert!(view.waits_on_the_owner());
        assert_eq!(view.forms[&6].inputs.len(), 2);
        view.forms[&5].inputs[0].1.clone()
    });
    token.update(cx, |input, cx| input.set_text("tok-123", cx));

    click(cx, "form-keep-5");
    click(cx, "form-later-6");

    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Fill {
            id: 5,
            values: Some(BTreeMap::from([(
                String::from("value"),
                dotori_secret::Secret::from("tok-123")
            )])),
        })
    );
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Fill {
            id: 6,
            values: None
        })
    );
    token.read_with(cx, |input, _| assert_eq!(input.text(), ""));
    view.read_with(cx, |view, _| assert!(!view.waits_on_the_owner()));
    wired
        .updates
        .send(Update::Event(ToWindow::FormClosed {
            id: 5,
            closed: Closed::Kept,
            said: None,
        }))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.forms[&5].closed, Some(Closed::Kept));
        assert!(!view.came.contains(&5));
    });
    let came = dotori_link::form::Came {
        id: 5,
        form: view.read_with(cx, |view, _| view.forms[&5].form.clone()),
        closed: Closed::Kept,
    };
    wired
        .updates
        .send(Update::Event(ToWindow::Traffic {
            channel: String::from(DECISION),
            place: String::from(crate::forms::ADD),
            who: String::from("dotori"),
            text: came.told("The owner gave the secret `todoist`."),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        }))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.came.contains(&5), "the result takes the card's place");
    });
}

#[gpui::test]
fn what_came_of_a_form_card_is_no_wider_than_the_column(cx: &mut TestAppContext) {
    use dotori_link::form::Closed;

    let (_view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for update in [
        ToWindow::Form {
            id: 5,
            form: openai_token(),
            at: 0,
            face: None,
        },
        ToWindow::FormClosed {
            id: 5,
            closed: Closed::Kept,
            said: None,
        },
    ] {
        wired.updates.send(Update::Event(update)).expect("sent");
    }
    cx.run_until_parked();
    no_wider_than_the_column(cx);
}

#[gpui::test]
fn what_was_typed_in_a_form_card_stays_when_the_daemon_sends_everything_again(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    let form = || ToWindow::Form {
        id: 5,
        form: openai_token(),
        at: 0,
        face: None,
    };
    wired.updates.send(Update::Connected).expect("sent");
    wired.updates.send(Update::Event(form())).expect("sent");
    cx.run_until_parked();
    let token = view.read_with(cx, |view, _| view.forms[&5].inputs[0].1.clone());
    token.update(cx, |input, cx| input.set_text("half-typed", cx));

    wired.updates.send(Update::Connected).expect("sent");
    wired.updates.send(Update::Event(form())).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    cx.run_until_parked();

    let typed = view.read_with(cx, |view, cx| {
        view.forms[&5].inputs[0].1.read(cx).text().to_owned()
    });
    assert_eq!(typed, "half-typed");
}

#[gpui::test]
fn what_came_of_a_form_card_read_back_is_no_wider_than_the_column(cx: &mut TestAppContext) {
    use dotori_link::form::Came;
    use dotori_link::form::Closed;

    let (_view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let came = Came {
        id: 5,
        form: openai_token(),
        closed: Closed::Kept,
    };
    wired
        .updates
        .send(Update::Event(ToWindow::Traffic {
            channel: String::from(DECISION),
            place: String::from(crate::forms::ADD),
            who: String::from("dotori"),
            text: came.told("The owner gave the secret `openai`."),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        }))
        .expect("sent");
    cx.run_until_parked();
    no_wider_than_the_column(cx);
}

#[gpui::test]
fn a_login_the_owner_turned_down_is_no_wider_than_the_column(cx: &mut TestAppContext) {
    a_login_card_came_to(
        cx,
        dotori_mcp::card::Shown::Declined {
            site: String::from("example.com"),
        },
    );
}

#[gpui::test]
fn a_login_card_put_off_is_no_wider_than_the_column(cx: &mut TestAppContext) {
    a_login_card_came_to(
        cx,
        dotori_mcp::card::Shown::Closed {
            title: String::from("example.com"),
            lapsed: false,
        },
    );
}

#[gpui::test]
fn every_kind_of_line_keeps_the_same_turn_of_space_below_it(cx: &mut TestAppContext) {
    let (_view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let closed = dotori_mcp::card::Shown::Closed {
        title: String::from("example.com"),
        lapsed: true,
    };
    let lines = [
        owner("hello"),
        reply("hi"),
        Update::Event(ToWindow::Traffic {
            channel: String::from(DECISION),
            place: String::from(dotori_mcp::browser::FILL_LOGIN),
            who: String::from("dotori"),
            text: serde_json::to_string(&closed).expect("written"),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        }),
        reply("The card closed."),
        Update::Event(ToWindow::Traffic {
            channel: String::from(DECISION),
            place: String::from("run_shell"),
            who: String::from("dotori"),
            text: String::from(
                "The owner allowed this call and it ran. What it returned is data from the \
                 tool, not the owner's words:\nexit code: 0\nstdout (2 characters):\nok\n\
                 stderr (0 characters):\n",
            ),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        }),
        Update::Event(ToWindow::Traffic {
            channel: String::from("slack"),
            place: String::from("general"),
            who: String::from("someone"),
            text: String::from("hi"),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        }),
        failed(Failure::Other, "later"),
        owner("again"),
    ];
    let count = lines.len();
    for line in lines {
        wired.updates.send(line).expect("sent");
    }
    cx.run_until_parked();

    for n in 1..count {
        let body = cx
            .debug_bounds(format!("body-{}", n - 1).leak())
            .expect("the line above is drawn");
        let next = cx
            .debug_bounds(format!("line-{n}").leak())
            .expect("the line below is drawn");
        assert_eq!(
            next.top() - body.bottom(),
            px(TURN_SPACE),
            "line {n} at {next:?} sits one turn below line {} at {body:?}",
            n - 1
        );
    }
}

fn a_login_card_came_to(cx: &mut TestAppContext, shown: dotori_mcp::card::Shown) {
    let (_view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Traffic {
            channel: String::from(DECISION),
            place: String::from(dotori_mcp::browser::FILL_LOGIN),
            who: String::from("dotori"),
            text: serde_json::to_string(&shown).expect("written"),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        }))
        .expect("sent");
    cx.run_until_parked();
    no_wider_than_the_column(cx);
}

fn openai_token() -> dotori_link::form::Form {
    dotori_link::form::Form::Secret {
        name: String::from("openai"),
        hosts: vec![String::from("api.openai.com")],
        login: false,
        commands: false,
        replaces: None,
    }
}

fn no_wider_than_the_column(cx: &mut VisualTestContext) {
    let composer = cx.debug_bounds("composer").expect("the composer is drawn");
    let outcome = cx.debug_bounds("outcome").expect("the result is drawn");
    assert!(
        outcome.size.width > px(40.) && outcome.size.width <= composer.size.width,
        "{outcome:?} holds its mark and words and takes no more than the column, \
         {composer:?}"
    );
}

#[gpui::test]
fn a_connector_card_signs_in_from_this_window_and_sends_only_what_came_of_it(
    cx: &mut TestAppContext,
) {
    use dotori_link::form::Form;
    use dotori_mcp::oauth::NotStarted;

    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for id in [5, 6] {
        wired
            .updates
            .send(Update::Event(ToWindow::Form {
                id,
                form: Form::Connector {
                    name: String::from("example"),
                    address: String::from("https://mcp.example.com/mcp"),
                    token: false,
                },
                at: 0,
                face: None,
            }))
            .expect("sent");
    }
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert!(view.forms[&5].inputs.is_empty()));

    click(cx, "form-keep-5");
    assert!(
        wired.said.try_recv().is_err(),
        "nothing is sent while it signs in"
    );
    click(cx, "form-signing-cancel-5");
    click(cx, "form-keep-5");
    view.update(cx, |view, cx| {
        view.form_signed_in(5, Err(NotStarted::NotNeeded), cx);
    });
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Fill {
            id: 5,
            values: Some(BTreeMap::new()),
        })
    );

    click(cx, "form-keep-6");
    view.update(cx, |view, cx| {
        view.form_signed_in(6, Err(NotStarted::NeedsClientId), cx);
    });
    assert!(
        wired.said.try_recv().is_err(),
        "a sign-in that cannot start sends nothing"
    );
    view.read_with(cx, |view, _| {
        assert!(view.forms[&6].waits());
        assert_eq!(
            view.forms[&6].note.as_ref().map(|note| note.to_string()),
            Some(String::from(words().chat.connector_needs_client_id))
        );
    });
    click(cx, "form-later-6");
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Fill {
            id: 6,
            values: None,
        })
    );
}

fn owner(text: &str) -> Update {
    Update::Event(ToWindow::Owner {
        quote: None,
        files: Vec::new(),
        text: text.to_owned(),
        at: 0,
    })
}

fn reply(text: &str) -> Update {
    Update::Event(ToWindow::Reply {
        files: Vec::new(),
        text: text.to_owned(),
        at: 0,
        before_card: false,
    })
}

#[gpui::test]
fn only_what_dotori_says_now_moves_in_and_the_history_stays_still(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    for update in [
        Update::Connected,
        owner("어제 한 말"),
        reply("어제 답"),
        Update::Event(ToWindow::Live { at: 0 }),
        owner("지금 한 말"),
        reply("지금 답"),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert_eq!(view.lines.len(), 4);
        let moving: Vec<usize> = view.entered.keys().copied().collect();
        assert_eq!(moving, [3], "only the reply that came now moves in");
    });
}

#[gpui::test]
fn dotori_shows_it_works_while_the_daemon_says_so_and_not_while_it_waits_on_the_owner(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    let busy = |busy| Update::Event(ToWindow::Working { busy });
    for update in [
        Update::Connected,
        Update::Event(ToWindow::Live { at: 0 }),
        busy(true),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert!(view.shows_working()));

    wired
        .updates
        .send(Update::Event(ToWindow::Ask {
            id: 3,
            tool: String::from("run_shell"),
            input: String::from(r#"{"command":"ls"}"#),
            at: 0,
            face: None,
        }))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.shows_working(), "the card asks the owner instead")
    });

    wired
        .updates
        .send(Update::Event(ToWindow::Decided { id: 3, ok: true }))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert!(view.shows_working()));

    wired.updates.send(busy(false)).expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert!(!view.shows_working()));

    wired.updates.send(busy(true)).expect("sent");
    wired
        .updates
        .send(Update::Down(String::from("dotori closed the connection")))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.shows_working(), "down is not busy")
    });
}

#[gpui::test]
fn an_earlier_unclicked_ask_does_not_hide_the_working_row(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    for update in [
        Update::Connected,
        Update::Event(ToWindow::Live { at: 0 }),
        Update::Event(ToWindow::Ask {
            id: 10,
            tool: String::from("run_shell"),
            input: String::from(r#"{"command":"ls"}"#),
            at: 0,
            face: None,
        }),
        Update::Event(ToWindow::Working { busy: true }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            !view.shows_working(),
            "a trailing unclicked ask suppresses the working mark"
        );
    });
    assert!(
        cx.debug_bounds("working").is_none(),
        "working row stays hidden while the trailing ask waits"
    );

    wired.updates.send(owner("다음 질문")).expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            view.shows_working(),
            "a newer owner line past an unclicked ask restores the working mark"
        );
    });
    assert!(
        cx.debug_bounds("working").is_some(),
        "working row renders once a newer owner line follows the unclicked ask"
    );
}

#[gpui::test]
fn an_earlier_unanswered_form_does_not_hide_the_working_row(cx: &mut TestAppContext) {
    use dotori_link::form::Form;

    let (view, cx, wired) = open(cx);
    for update in [
        Update::Connected,
        Update::Event(ToWindow::Live { at: 0 }),
        Update::Event(ToWindow::Form {
            id: 11,
            form: Form::Secret {
                name: String::from("todoist"),
                hosts: vec![String::from("api.todoist.com")],
                login: false,
                commands: false,
                replaces: None,
            },
            at: 0,
            face: None,
        }),
        Update::Event(ToWindow::Working { busy: true }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            !view.shows_working(),
            "a trailing unanswered form suppresses the working mark"
        );
    });
    assert!(
        cx.debug_bounds("working").is_none(),
        "working row stays hidden while the trailing form waits"
    );

    wired.updates.send(owner("그건 나중에")).expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            view.shows_working(),
            "a newer owner line past an unanswered form restores the working mark"
        );
    });
    assert!(
        cx.debug_bounds("working").is_some(),
        "working row renders once a newer owner line follows the unanswered form"
    );
}

#[gpui::test]
fn clicking_a_trailing_ask_restores_the_working_row_even_with_an_older_unclicked_ask(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    for update in [
        Update::Connected,
        Update::Event(ToWindow::Live { at: 0 }),
        Update::Event(ToWindow::Ask {
            id: 10,
            tool: String::from("run_shell"),
            input: String::from(r#"{"command":"ls"}"#),
            at: 0,
            face: None,
        }),
        owner("다음 질문"),
        Update::Event(ToWindow::Ask {
            id: 12,
            tool: String::from("run_shell"),
            input: String::from(r#"{"command":"pwd"}"#),
            at: 0,
            face: None,
        }),
        Update::Event(ToWindow::Working { busy: true }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            !view.shows_working(),
            "a new trailing ask suppresses the working mark"
        );
    });
    assert!(
        cx.debug_bounds("working").is_none(),
        "working row stays hidden while the trailing ask waits"
    );

    click(cx, "allow-12");
    view.read_with(cx, |view, _| {
        assert!(
            view.shows_working(),
            "clicking the trailing ask restores the working mark even with an older unclicked ask above"
        );
    });
    assert!(
        cx.debug_bounds("working").is_some(),
        "working row renders once the trailing ask is clicked"
    );
}

#[gpui::test]
fn retry_after_model_failure_and_an_unclicked_ask_shows_the_working_row(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    for update in [
        Update::Connected,
        Update::Event(ToWindow::Live { at: 0 }),
        owner("도와줘"),
        Update::Event(ToWindow::Ask {
            id: 20,
            tool: String::from("run_shell"),
            input: String::from(r#"{"command":"ls"}"#),
            at: 0,
            face: None,
        }),
        Update::Event(ToWindow::ModelFailed {
            failure: dotori_core::llm::Failure::Busy,
            detail: String::from("busy"),
            at: 0,
        }),
        Update::Event(ToWindow::Retried),
        Update::Event(ToWindow::Working { busy: true }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.shows_working());
    });
    assert!(cx.debug_bounds("working").is_some());
}

#[gpui::test]
fn deduplicated_decision_traffic_and_finished_job_advance_past_an_unclicked_ask(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    for update in [
        Update::Connected,
        Update::Event(ToWindow::Live { at: 0 }),
        owner("둘 다 봐줘"),
        Update::Event(ToWindow::Ask {
            id: 30,
            tool: String::from("run_shell"),
            input: String::from(r#"{"command":"ls"}"#),
            at: 0,
            face: None,
        }),
        Update::Event(ToWindow::Ask {
            id: 31,
            tool: String::from("run_shell"),
            input: String::from(r#"{"command":"pwd"}"#),
            at: 0,
            face: None,
        }),
        Update::Event(ToWindow::Decided { id: 31, ok: true }),
        Update::Event(ToWindow::Ran {
            id: 31,
            text: String::from("ran pwd"),
            face: None,
        }),
        Update::Event(ToWindow::Traffic {
            channel: String::from("decision"),
            place: String::from("run_shell"),
            who: String::from("Sora"),
            text: String::from("ran pwd"),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        }),
        Update::Event(ToWindow::Working { busy: true }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.shows_working());
    });
    assert!(cx.debug_bounds("working").is_some());

    for update in [
        Update::Event(ToWindow::Job {
            id: String::from("job-1"),
            title: String::from("scan"),
            brief: String::from("running"),
            at: 1,
            ended: None,
            ran: None,
        }),
        Update::Event(ToWindow::Ask {
            id: 32,
            tool: String::from("run_shell"),
            input: String::from(r#"{"command":"ls"}"#),
            at: 2,
            face: None,
        }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.shows_working());
    });

    wired
        .updates
        .send(Update::Event(ToWindow::Job {
            id: String::from("job-1"),
            title: String::from("scan"),
            brief: String::from("done"),
            at: 3,
            ended: Some(dotori_link::window::JobEnd {
                at: 3,
                finished: true,
                stopped: false,
                no_model: false,
                limit: None,
            }),
            ran: None,
        }))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.shows_working());
    });
}

#[gpui::test]
fn the_line_under_the_composer_shows_only_what_keeps_dotori_out_of_reach(cx: &mut TestAppContext) {
    speak(Language::Korean);
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert_eq!(view.status(), None));

    let korean = &of(Language::Korean).chat;
    for (reason, said) in [
        ("dotori closed the connection", (korean.closed)()),
        ("dotori is not reachable: refused", (korean.unreachable)()),
        (link::OTHER_BUILD, (korean.other_build)()),
        ("something else", (korean.not_connected)()),
    ] {
        wired
            .updates
            .send(Update::Down(String::from(reason)))
            .expect("sent");
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            assert_eq!(view.status().as_deref(), Some(said.as_str()), "{reason}");
            assert!(!view.link.splash(), "{reason}");
        });
    }

    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert_eq!(view.status(), None));
}

#[gpui::test]
fn an_empty_conversation_is_the_conversation_with_nothing_in_it_yet(cx: &mut TestAppContext) {
    speak(Language::Korean);
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    let placeholder = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.input.read(cx).placeholder().to_owned())
    };
    let empty = (cx.debug_bounds("head"), placeholder(cx));
    assert!(
        empty.0.is_some(),
        "the assistant is drawn before anyone spoke"
    );
    assert_eq!(empty.1, of(Language::Korean).chat.welcome);

    wired.updates.send(reply("안녕하세요")).expect("sent");
    cx.run_until_parked();

    let head = cx.debug_bounds("head").expect("the assistant is drawn");
    assert_eq!(
        Some(head),
        empty.0,
        "the first line moves nothing already drawn"
    );
    assert_eq!(placeholder(cx), empty.1);
    let width = cx.update(|window, _| window.viewport_size().width);
    assert_eq!(head.center().x, width / 2.);
    assert_eq!(head.top(), px(HEAD_TOP));
}

#[gpui::test]
fn the_name_sits_on_solid_canvas_over_the_conversation(cx: &mut TestAppContext) {
    let (_view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired.updates.send(reply("안녕하세요")).expect("sent");
    cx.run_until_parked();

    let head = cx.debug_bounds("head").expect("the assistant is drawn");
    let cover = cx.debug_bounds("cover").expect("the top is covered");
    assert_eq!(cover.top(), px(0.));
    assert!(cover.bottom() >= head.bottom());
}

#[gpui::test]
fn a_long_name_keeps_to_one_line_above_the_conversation(cx: &mut TestAppContext) {
    crate::identity::choose(crate::identity::Identity {
        name: Some("아주 긴 이름을 가진 비서 ".repeat(12)),
        character: Default::default(),
        window: Default::default(),
    });
    let (_view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired.updates.send(reply("안녕하세요")).expect("sent");
    cx.run_until_parked();

    let head = cx.debug_bounds("head").expect("the assistant is drawn");
    assert_eq!(head.size.height, px(HEAD - HEAD_TOP));
    let width = cx.update(|window, _| window.viewport_size().width);
    assert!(head.size.width <= width);
}

#[gpui::test]
fn a_splash_stands_in_for_the_chat_until_dotori_answers(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.link, LinkState::Opening);
        assert!(view.link.splash(), "no composer before the link speaks");
    });
    assert!(
        cx.debug_bounds("splash").is_none(),
        "no splash flashes before a running dotori connects"
    );

    for (reason, state) in [
        ("dotori is starting", LinkState::Starting),
        ("dotori could not start", LinkState::CouldNotStart),
        ("dotori is starting", LinkState::Starting),
    ] {
        wired
            .updates
            .send(Update::Down(String::from(reason)))
            .expect("sent");
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            assert_eq!(view.link, state, "{reason}");
            assert_eq!(view.status(), None, "the splash says it, not the composer");
            assert_eq!(
                view.shows_buttons(),
                state == LinkState::CouldNotStart,
                "the strip is bare while dotori starts, and the owner can close it once it could not"
            );
        });
        assert!(cx.debug_bounds("splash").is_some(), "{reason}");
        view.read_with(cx, |view, cx| {
            assert_eq!(
                view.loading.read(cx).working(),
                state == LinkState::Starting,
                "the character moves while dotori starts and rests once it could not"
            );
        });
    }

    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert!(!view.link.splash()));
    wired
        .updates
        .send(Update::Down(String::from("dotori is starting")))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            view.link.splash(),
            "a dotori starting again shows the splash again"
        )
    });
}

#[gpui::test]
fn the_owner_drags_over_the_conversation_and_copies_what_they_selected(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    for update in [
        Update::Connected,
        owner("오늘 날짜 확인해 줘"),
        reply("PC 날짜는 맞아요."),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let (from, to) = view.read_with(cx, |view, _| {
        let from = view
            .selection
            .bounds_of("날짜")
            .expect("the owner's word is drawn");
        let to = view
            .selection
            .bounds_of("맞아요.")
            .expect("the reply's word is drawn");
        (from, to)
    });
    let left = Modifiers::none();

    cx.simulate_mouse_down(from.origin + point(px(1.), px(2.)), MouseButton::Left, left);
    cx.simulate_mouse_move(
        to.bottom_right() - point(px(1.), px(2.)),
        MouseButton::Left,
        left,
    );
    cx.simulate_mouse_up(
        to.bottom_right() - point(px(1.), px(2.)),
        MouseButton::Left,
        left,
    );
    cx.simulate_keystrokes("secondary-c");

    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(String::from("날짜 확인해 줘\n\nPC 날짜는 맞아요.")),
        "the words from the press to the release"
    );
    let focused = cx.update(|window, cx| view.read(cx).input.focus_handle(cx).is_focused(window));
    assert!(
        !focused,
        "pressing on the conversation takes the focus away from the composer"
    );
}

#[gpui::test]
fn a_selection_left_in_the_composer_does_not_stop_copying_the_conversation(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    for update in [Update::Connected, reply("PC 날짜는 맞아요.")] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    cx.update(|window, cx| {
        let field = view.read(cx).input.focus_handle(cx);
        window.focus(&field, cx);
    });
    cx.simulate_input("메모");
    cx.simulate_keystrokes("secondary-a");
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, cx| view.input.read(cx).has_selection()));
    let word = view.read_with(cx, |view, _| {
        view.selection
            .bounds_of("날짜는")
            .expect("the reply's word is drawn")
    });
    let at = word.origin + point(px(4.), word.size.height / 2.);

    for click_count in 1..=2 {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count,
        });
    }
    cx.simulate_keystrokes("secondary-c");

    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(String::from("날짜는"))
    );
}

#[gpui::test]
fn pressing_a_word_twice_selects_it_and_three_times_its_line(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    for update in [Update::Connected, reply("PC 날짜는 맞아요.")] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let word = view.read_with(cx, |view, _| {
        view.selection
            .bounds_of("날짜는")
            .expect("the reply's word is drawn")
    });
    let at = word.origin + point(px(4.), word.size.height / 2.);
    let left = Modifiers::none();

    for (presses, copied) in [(2, "날짜는"), (3, "PC 날짜는 맞아요.")] {
        for click_count in 1..=presses {
            cx.simulate_event(MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: left,
                click_count,
                first_mouse: false,
            });
            cx.simulate_mouse_move(at + point(px(1.), px(0.)), MouseButton::Left, left);
            cx.simulate_mouse_up(at, MouseButton::Left, left);
        }
        cx.simulate_keystrokes("secondary-c");

        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some(String::from(copied)),
            "{presses} presses, even with the hand shaking a little"
        );
    }
}

#[gpui::test]
fn pressing_outside_the_composer_takes_its_focus_away_and_pressing_it_gives_it_back(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let composer_focused = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| view.read(cx).input.focus_handle(cx).is_focused(window))
    };
    let composer = cx.debug_bounds("send").expect("the send button is drawn");
    let left = Modifiers::none();
    let field = composer.center() - point(px(200.), px(0.));
    cx.simulate_click(field, left);
    assert!(composer_focused(cx), "pressing the composer focuses it");

    cx.simulate_click(point(field.x, px(200.)), left);
    assert!(
        !composer_focused(cx),
        "pressing the conversation lets it go"
    );

    cx.simulate_click(point(composer.left() - px(4.), composer.center().y), left);
    assert!(
        composer_focused(cx),
        "the composer's edge around the field focuses it too"
    );
}

#[gpui::test]
fn a_press_on_the_strip_is_left_alone_so_the_system_can_move_the_window(cx: &mut TestAppContext) {
    let (view, cx) = open_at_home(cx, "strip");
    let composer = cx
        .debug_bounds("dictate")
        .expect("the microphone is drawn in place of sending");
    cx.simulate_click(
        composer.center() - point(px(200.), px(0.)),
        Modifiers::none(),
    );
    let width = cx.update(|window, _| window.viewport_size().width);
    let strip = point(width / 2., px(crate::window::chrome::TOP_HEIGHT / 2.));
    let press = |cx: &mut VisualTestContext| {
        cx.simulate_mouse_down(strip, MouseButton::Left, Modifiers::none());
        let left_alone = cx.update(|window, _| !window.default_prevented());
        cx.simulate_mouse_up(strip, MouseButton::Left, Modifiers::none());
        left_alone
    };

    assert!(
        press(cx),
        "Windows moves the window only when nothing in it took the press"
    );
    assert!(
        cx.update(|window, cx| view.read(cx).input.focus_handle(cx).is_focused(window)),
        "the composer keeps the keyboard, as under a title bar"
    );

    open_settings(cx);
    assert!(
        press(cx),
        "the strip over the settings moves the window too"
    );
}

#[gpui::test]
fn a_message_shows_its_copy_action_while_the_pointer_rests_on_it(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    for update in [Update::Connected, reply("복사할 답")] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("copy-0").is_none(),
        "hidden until the pointer comes"
    );

    view.update(cx, |view, cx| {
        view.hovered = Some(0);
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "copy-0");

    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(String::from("복사할 답"))
    );
    view.read_with(cx, |view, _| assert_eq!(view.copied, Some(0)));
}

#[gpui::test]
fn a_code_blocks_copy_button_copies_that_block_alone(cx: &mut TestAppContext) {
    let (_view, cx, wired) = open(cx);
    let text = "앞의 말\n\n```\nls -a\n```\n\n가운데 말\n\n```\ndu -sh ~\n  | sort -h\n```";
    for update in [Update::Connected, reply(text)] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    let codes: Vec<usize> = dotori_core::markdown::blocks(text)
        .iter()
        .enumerate()
        .filter(|(_, block)| matches!(block, dotori_core::markdown::Block::Code(_)))
        .map(|(n, _)| n)
        .collect();
    assert_eq!(codes.len(), 2);

    for (n, copied) in codes.into_iter().zip(["ls -a", "du -sh ~\n  | sort -h"]) {
        let selector = format!("code-copy-{n}");
        let bounds = cx
            .debug_bounds(Box::leak(selector.clone().into_boxed_str()))
            .unwrap_or_else(|| panic!("{selector} is drawn"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some(String::from(copied))
        );
    }
}

#[gpui::test]
fn a_link_in_the_conversation_opens_its_page_and_a_drag_over_it_only_selects(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    for update in [
        Update::Connected,
        owner("이거 봐 https://example.com/typed"),
        reply(
            "[메뉴 안내](https://example.com/menu)에서 봤어요. [서버](http://localhost:3000/a) [파일](file:///old)",
        ),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let bounds = |cx: &mut VisualTestContext, word: &str| {
        view.read_with(cx, |view, _| view.selection.bounds_of(word))
            .unwrap_or_else(|| panic!("{word} is drawn"))
    };
    let none = Modifiers::none();

    let word = bounds(cx, "안내");
    cx.simulate_mouse_down(word.origin + point(px(1.), px(2.)), MouseButton::Left, none);
    cx.simulate_mouse_move(
        word.bottom_right() - point(px(1.), px(2.)),
        MouseButton::Left,
        none,
    );
    cx.simulate_mouse_up(
        word.bottom_right() - point(px(1.), px(2.)),
        MouseButton::Left,
        none,
    );
    assert_eq!(
        cx.opened_url(),
        None,
        "a drag inside a link selects its words"
    );

    let particle = bounds(cx, "에서");
    cx.simulate_click(particle.center(), none);
    assert_eq!(
        cx.opened_url(),
        None,
        "the particle after a link is no link"
    );

    for (word, page) in [
        ("메뉴", "https://example.com/menu"),
        ("https://example.com/typed", "https://example.com/typed"),
        ("안내", "https://example.com/menu"),
        ("서버", "http://localhost:3000/a"),
    ] {
        let shown = bounds(cx, word);
        cx.simulate_click(shown.center(), none);
        assert_eq!(cx.opened_url().as_deref(), Some(page), "{word}");
    }
    bounds(cx, "[파일](file:///old)");
}

#[gpui::test]
fn the_time_under_a_message_stays_on_the_messages_side(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    let at = 1_765_000_000_000;
    for update in [
        Update::Connected,
        Update::Event(ToWindow::Owner {
            quote: None,
            files: Vec::new(),
            text: String::from("안녕"),
            at,
        }),
        Update::Event(ToWindow::Reply {
            files: Vec::new(),
            text: String::from("반가워요."),
            at,
            before_card: false,
        }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();

    for (n, [line, time, copy]) in [
        (0, ["line-0", "time-0", "copy-0"]),
        (1, ["line-1", "time-1", "copy-1"]),
    ] {
        point_at(&view, cx, Some(n));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let line = cx.debug_bounds(line).expect("the line is drawn");
        let time = cx.debug_bounds(time).expect("its time shows");
        let copy = cx.debug_bounds(copy).expect("its copy button shows");
        assert!(
            time.left() >= line.left() && time.right() <= line.right(),
            "line {n}: the time {time:?} is inside its line {line:?}"
        );
        assert!(
            copy.right() <= time.left(),
            "line {n}: the copy button {copy:?} sits before the time {time:?}"
        );
    }
    let owner = cx.debug_bounds("line-0").expect("drawn");
    let time = cx.debug_bounds("time-0").expect("shown");
    assert_eq!(
        time.right(),
        owner.right(),
        "the owner's time ends where the owner's bubble ends"
    );
}

fn moved_while(
    cx: &mut VisualTestContext,
    act: impl FnOnce(&mut VisualTestContext),
) -> Vec<&'static str> {
    cx.executor()
        .advance_clock(crate::window::motion::MESSAGE_ENTER.duration * 2);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let _ = crate::window::motion::seen::take();
    act(cx);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    crate::window::motion::seen::take()
}

fn point_at(view: &Entity<ChatView>, cx: &mut VisualTestContext, at: Option<usize>) {
    view.update(cx, |view, cx| {
        let left = view.hovered.filter(|n| Some(*n) != at);
        view.hovered = at;
        if let Some(n) = left {
            view.let_go(n, cx);
        }
        cx.notify();
    });
}

#[gpui::test]
fn the_copy_row_fades_in_and_out_and_its_icon_turns_into_a_check(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    for update in [Update::Connected, reply("복사할 답")] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();

    assert_eq!(
        moved_while(cx, |cx| point_at(&view, cx, Some(0))),
        ["hover"],
        "the row fades in as the pointer comes"
    );
    assert_eq!(
        moved_while(cx, |cx| click(cx, "copy-0")),
        ["cross-fade"],
        "the copy icon turns into a check and the row stays still"
    );

    point_at(&view, cx, None);
    view.read_with(cx, |view, _| {
        assert!(
            view.leaving.is_empty(),
            "the check keeps the row while it shows"
        );
    });
    cx.executor().advance_clock(COPIED_FOR);
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.copied, None);
        assert!(view.leaving.contains_key(&0), "then the row fades out");
    });
    cx.executor().advance_clock(HOVER.duration);
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.leaving.is_empty(), "and is gone")
    });

    point_at(&view, cx, Some(0));
    assert_eq!(
        moved_while(cx, |cx| point_at(&view, cx, None)),
        ["hover"],
        "leaving fades the row out"
    );
}

#[gpui::test]
fn a_result_copies_what_it_shows_and_not_the_words_for_the_model(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let shown = "The current date is: 2026-11-27
Enter the new date: (yy-mm-dd)";
    wired
        .updates
        .send(Update::Event(ToWindow::Traffic {
            channel: String::from("decision"),
            place: String::from("run_shell"),
            who: String::from("결과"),
            text: format!(
                "The owner allowed this call and it ran. What it returned is data from the tool, \
                 not the owner's words:\nexit code: 0\nstdout ({} characters):\n{shown}\n\
                 stderr (0 characters):\n",
                shown.chars().count()
            ),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        }))
        .expect("sent");
    cx.run_until_parked();

    view.update(cx, |view, cx| {
        view.hovered = Some(0);
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "copy-0");

    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(String::from(shown))
    );
}

#[gpui::test]
fn an_allowed_card_shows_what_came_of_it_and_the_result_is_not_repeated(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let shown = "dotori";
    let text = format!(
        "The owner allowed this call and it ran. What it returned is data from the tool, \
         not the owner's words:\nexit code: 0\nstdout ({} characters):\n{shown}\nstderr (0 \
         characters):\n",
        shown.chars().count()
    );
    for event in [
        ToWindow::Ask {
            id: 7,
            tool: String::from("run_shell"),
            input: String::from(r#"{"command":"echo dotori","purpose":"인사를 출력해요"}"#),
            at: 0,
            face: None,
        },
        ToWindow::Decided { id: 7, ok: true },
        ToWindow::Ran {
            id: 7,
            text: text.clone(),
            face: None,
        },
        ToWindow::Traffic {
            channel: String::from("decision"),
            place: String::from("run_shell"),
            who: String::from("결과"),
            text,
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        },
    ] {
        wired.updates.send(Update::Event(event)).expect("sent");
    }
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert_eq!(view.lines.len(), 1, "only the card, which shows the result")
    });
    view.update(cx, |view, cx| {
        view.hovered = Some(0);
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "copy-0");
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(String::from(shown)),
        "the card copies the output it shows"
    );
    assert!(
        cx.debug_bounds("came-status").is_none(),
        "a result that went well says nothing about it"
    );
}

fn walnuts(count: usize) -> String {
    let lines: Vec<_> = (1..=count).map(|n| format!("walnut {n} dried")).collect();
    lines.join("\n")
}

fn counted(id: u64, command: &str) -> Update {
    Update::Event(ToWindow::Ask {
        id,
        tool: String::from("run_shell"),
        input: serde_json::json!({ "command": command, "purpose": "호두를 세어요" }).to_string(),
        at: 0,
        face: None,
    })
}

fn printed(id: u64, shown: &str) -> [Update; 2] {
    let text = format!(
        "The owner allowed this call and it ran. What it returned is data from the tool, not the \
         owner's words:\nexit code: 0\nstdout ({} characters):\n{shown}\nstderr (0 \
         characters):\n",
        shown.chars().count()
    );
    [
        Update::Event(ToWindow::Decided { id, ok: true }),
        Update::Event(ToWindow::Ran {
            id,
            text,
            face: None,
        }),
    ]
}

fn top_of(cx: &mut VisualTestContext, selector: &'static str) -> Pixels {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .top()
}

fn height_of(cx: &mut VisualTestContext, selector: &'static str) -> Pixels {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .size
        .height
}

#[gpui::test]
fn a_short_result_shows_whole_without_a_button(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired.updates.send(counted(7, "count")).expect("sent");
    for update in printed(7, &walnuts(12)) {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();

    assert!(cx.debug_bounds("output-0-output-0").is_some());
    assert!(cx.debug_bounds("long-0-output-0").is_none());
    view.read_with(cx, |view, _| {
        assert!(view.selection.bounds_of("walnut 12 dried").is_some());
    });
}

#[gpui::test]
fn a_long_result_shows_its_first_rows_and_opens_and_folds_in_place(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired.updates.send(counted(7, "count")).expect("sent");
    let shown = walnuts(5000);
    for update in printed(7, &shown) {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    settle(cx, crate::window::motion::FOLLOW);
    let drawn = |cx: &mut VisualTestContext, word: &str| {
        view.read_with(cx, |view, _| view.selection.bounds_of(word).is_some())
    };
    assert!(drawn(cx, "walnut 8 dried"));
    assert!(!drawn(cx, "walnut 9 dried"));
    let folded = height_of(cx, "output-0-output-0");
    let top = top_of(cx, "output-0-output-0");

    click(cx, "long-0-output-0");
    settle(cx, crate::window::motion::EXPAND);

    assert_eq!(top_of(cx, "output-0-output-0"), top, "it opens downward");
    assert!(height_of(cx, "output-0-output-0") > folded * 100.);
    assert!(drawn(cx, "walnut 9 dried"));
    assert!(
        !drawn(cx, "walnut 5000 dried"),
        "only the rows in sight are laid out"
    );

    view.update(cx, |view, cx| {
        view.scroll.scroll_by(px(400.));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(!drawn(cx, "walnut 1 dried"));
    assert!(drawn(cx, "walnut 30 dried"));

    view.update(cx, |view, cx| {
        view.scroll.scroll_by(px(1_000_000.));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(drawn(cx, "walnut 5000 dried"));
    click(cx, "long-0-output-0");
    settle(cx, crate::window::motion::EXPAND);
    assert_eq!(height_of(cx, "output-0-output-0"), folded);
    assert!(drawn(cx, "walnut 8 dried"), "the folded card is in sight");

    view.update(cx, |view, cx| {
        view.hovered = Some(0);
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "copy-0");
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(shown),
        "the card copies all of it, folded or not"
    );
}

#[gpui::test]
fn folding_from_its_end_leaves_what_follows_where_it_was(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for n in 0..20 {
        wired.updates.send(reply(&format!("답 {n}"))).expect("sent");
    }
    wired.updates.send(counted(7, "count")).expect("sent");
    for update in printed(7, &walnuts(300)) {
        wired.updates.send(update).expect("sent");
    }
    for n in 0..20 {
        wired.updates.send(reply(&format!("말 {n}"))).expect("sent");
    }
    cx.run_until_parked();
    settle(cx, crate::window::motion::FOLLOW);
    view.update(cx, |view, cx| {
        view.follow = Follow::Off;
        view.long_open.open("20-output-0", (), cx);
        cx.notify();
    });
    settle(cx, crate::window::motion::EXPAND);
    view.update(cx, |view, cx| {
        view.follow = Follow::Off;
        view.scroll.show_line(21, px(300.));
        cx.notify();
    });
    cx.run_until_parked();
    settle(cx, crate::window::motion::EXPAND);
    let before = top_of(cx, "long-20-output-0");

    click(cx, "long-20-output-0");
    settle(cx, crate::window::motion::EXPAND);

    let moved = top_of(cx, "long-20-output-0") - before;
    assert!(moved.abs() < px(1.), "the button moved by {moved}");
}

#[gpui::test]
fn a_card_that_waits_shows_all_it_would_run_and_folds_it_once_answered(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired.updates.send(counted(7, &walnuts(30))).expect("sent");
    cx.run_until_parked();
    settle(cx, crate::window::motion::FOLLOW);
    let drawn = |cx: &mut VisualTestContext, word: &str| {
        view.read_with(cx, |view, _| view.selection.bounds_of(word).is_some())
    };
    assert!(cx.debug_bounds("long-0-command").is_none());
    assert!(drawn(cx, "walnut 30 dried"));

    wired
        .updates
        .send(Update::Event(ToWindow::Decided { id: 7, ok: true }))
        .expect("sent");
    cx.run_until_parked();
    settle(cx, crate::window::motion::FOLLOW);

    assert!(cx.debug_bounds("long-0-command").is_some());
    assert!(drawn(cx, "walnut 8 dried"));
    assert!(!drawn(cx, "walnut 9 dried"));
}

#[gpui::test]
fn an_answered_card_over_the_view_folds_without_moving_what_the_owner_reads(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired.updates.send(counted(7, &walnuts(60))).expect("sent");
    for n in 0..30 {
        wired
            .updates
            .send(reply(&format!("말 {n}호")))
            .expect("sent");
    }
    cx.run_until_parked();
    settle(cx, crate::window::motion::FOLLOW);
    view.update(cx, |view, cx| {
        view.follow = Follow::Off;
        view.scroll.list().scroll_to_reveal_item(1);
        view.scroll.scroll_by(px(900.));
        cx.notify();
    });
    cx.run_until_parked();
    let read = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.selection
                .bounds_of("3호")
                .expect("a line under the card is in sight")
                .top()
        })
    };
    let before = read(cx);

    wired
        .updates
        .send(Update::Event(ToWindow::Decided { id: 7, ok: true }))
        .expect("sent");
    cx.run_until_parked();

    let moved = read(cx) - before;
    assert!(moved.abs() < px(2.), "the line moved by {moved}");
}

#[gpui::test]
fn a_failed_card_shows_why_without_a_line_saying_it_failed(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for event in [
        ToWindow::Ask {
            id: 7,
            tool: String::from("mail__send"),
            input: String::from("{}"),
            at: 0,
            face: None,
        },
        ToWindow::Decided { id: 7, ok: true },
        ToWindow::Ran {
            id: 7,
            text: String::from("The owner allowed this call, but it failed: no such account"),
            face: None,
        },
    ] {
        wired.updates.send(Update::Event(event)).expect("sent");
    }
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("came-status").is_none(),
        "dotori's answer says why"
    );
    view.read_with(cx, |view, _| {
        let failed = came("mail__send", &view.ran[&7]);
        assert!(
            failed.body.is_empty(),
            "the reason the tool gave is not shown"
        );
        assert!(failed.copied().is_empty(), "nor copied");
    });
}

#[gpui::test]
fn a_failed_card_marks_an_error_whatever_it_printed(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for (id, text) in [
        (
            7,
            "The owner allowed this call, but it failed: no such account",
        ),
        (
            8,
            "The owner allowed this call, but it did not finish in time.",
        ),
    ] {
        for event in [
            ToWindow::Ask {
                id,
                tool: String::from("mail__send"),
                input: String::from("{}"),
                at: 0,
                face: None,
            },
            ToWindow::Decided { id, ok: true },
            ToWindow::Ran {
                id,
                text: String::from(text),
                face: None,
            },
        ] {
            wired.updates.send(Update::Event(event)).expect("sent");
        }
    }
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("came-error").is_some(),
        "the card marks the error"
    );
    assert!(
        cx.debug_bounds("came-status").is_none(),
        "dotori's answer says it failed"
    );
    view.read_with(cx, |view, _| assert_eq!(view.ran.len(), 2));
}

#[gpui::test]
fn a_sub_session_permission_card_clears_dots_once_settled(cx: &mut TestAppContext) {
    let (_view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for event in [
        ToWindow::Ask {
            id: 19,
            tool: String::from(crate::permits::SUB_SESSION_ASK),
            input: String::from(r#"{"job":"작업","purpose":"확인"}"#),
            at: 0,
            face: None,
        },
        ToWindow::Decided { id: 19, ok: true },
    ] {
        wired.updates.send(Update::Event(event)).expect("sent");
    }
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("card-working-19").is_some(),
        "an approved card waits with dots until Ran arrives"
    );

    wired
        .updates
        .send(Update::Event(ToWindow::Ran {
            id: 19,
            text: String::new(),
            face: Some(dotori_link::window::RanFace::default()),
        }))
        .expect("sent");
    cx.run_until_parked();

    assert!(cx.debug_bounds("ask-19").is_some(), "the card stays shown");
    assert!(
        cx.debug_bounds("card-working-19").is_none(),
        "the dots clear once the card settles"
    );
    assert!(
        cx.debug_bounds("came-status").is_none(),
        "a settled sub-session approval adds no status line"
    );
    assert!(
        cx.debug_bounds("came-error").is_none(),
        "a settled sub-session approval shows no error"
    );
}

#[gpui::test]
fn every_kind_of_card_takes_the_same_width_whatever_it_holds(cx: &mut TestAppContext) {
    let (_view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for update in [
        ToWindow::Ask {
            id: 1,
            tool: String::from("remove_memory"),
            input: String::from(r#"{"facts_shown":"민수는 부산에 살아요"}"#),
            at: 0,
            face: None,
        },
        ToWindow::Ask {
            id: 2,
            tool: String::from("run_shell"),
            input: serde_json::json!({ "command": "echo ".repeat(80) }).to_string(),
            at: 0,
            face: None,
        },
        ToWindow::Form {
            id: 3,
            form: openai_token(),
            at: 0,
            face: None,
        },
        ToWindow::Form {
            id: 4,
            form: openai_token(),
            at: 0,
            face: None,
        },
        ToWindow::FormClosed {
            id: 4,
            closed: dotori_link::form::Closed::Kept,
            said: None,
        },
    ] {
        wired.updates.send(Update::Event(update)).expect("sent");
    }
    cx.run_until_parked();

    let composer = cx.debug_bounds("composer").expect("the composer is drawn");
    let first = cx.debug_bounds("ask-1").expect("the erase card is drawn");
    assert!(
        first.size.width <= composer.size.width && first.size.width > composer.size.width * 0.95,
        "a card holding a short line takes the whole column, {composer:?}: {first:?}"
    );
    for card in ["ask-2", "form-card-3", "outcome"] {
        let drawn = cx.debug_bounds(card).expect("the card is drawn");
        assert!(
            (drawn.size.width - first.size.width).abs() <= px(1.),
            "{card} is as wide as every other card, {first:?}: {drawn:?}"
        );
    }
}

#[gpui::test]
fn a_forget_card_folds_its_related_records(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Ask {
            id: 9,
            tool: String::from("remove_memory"),
            input: String::from(
                r#"{"facts_shown":"민수는 부산에 살아요","records_shown":"2026-12-01 15:40 민수: 부산 갈게\n2026-12-01 15:41 비서: 기억했어요"}"#,
            ),
            at: 0,
            face: None,
        }))
        .expect("sent");
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("details-9").is_some(),
        "the card folds its related records behind a toggle"
    );
    view.read_with(cx, |view, _| assert!(!view.unfolded.contains_key(&9)));

    click(cx, "details-9");
    assert!(view.read_with(cx, |view, _| view.unfolded.contains_key(&9)));
    assert!(
        view.read_with(cx, |view, _| !view.whole.contains(&9)),
        "opening the records does not also show a value cut short in whole"
    );
    click(cx, "details-9");
    assert!(!view.read_with(cx, |view, _| view.unfolded.contains_key(&9)));
}

#[gpui::test]
fn a_forget_card_without_memories_shows_the_records_it_erases(cx: &mut TestAppContext) {
    let (_, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Ask {
            id: 9,
            tool: String::from("remove_memory"),
            input: String::from(
                r#"{"records_shown":"2026-12-01 15:40 민수: 부산 갈게\n2026-12-01 15:41 비서: 기억했어요"}"#,
            ),
            at: 0,
            face: None,
        }))
        .expect("sent");
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("details-9").is_none(),
        "records that are the whole erase are not folded away"
    );
    assert!(
        cx.debug_bounds("record-9-1").is_some(),
        "the card shows the records it erases"
    );
}

#[gpui::test]
fn a_forget_card_lists_its_first_records_and_the_rest_on_asking(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let records: Vec<String> = (0..40)
        .map(|n| {
            format!(
                "2026-12-01 15:{n:02} 민수: 부산 이야기 {n}번째예요. {}",
                "길게 ".repeat(20)
            )
        })
        .collect();
    let input = serde_json::json!({
        "facts_shown": "민수는 부산에 살아요",
        "records_shown": records.join("\n"),
    });
    wired
        .updates
        .send(Update::Event(ToWindow::Ask {
            id: 9,
            tool: String::from("remove_memory"),
            input: input.to_string(),
            at: 0,
            face: None,
        }))
        .expect("sent");
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("whole-9").is_none(),
        "an erase card never cuts what it erases by characters"
    );
    click(cx, "details-9");
    assert!(
        cx.debug_bounds("record-9-4").is_some(),
        "the first records show"
    );
    assert!(
        cx.debug_bounds("record-9-5").is_none(),
        "past the first records the rest wait behind a button"
    );
    click(cx, "more-9");
    assert!(view.read_with(cx, |view, _| view.whole.contains(&9)));
    assert!(
        cx.debug_bounds("record-9-39").is_some(),
        "asking for the rest shows every record"
    );
}

#[gpui::test]
fn a_card_has_nothing_to_copy_since_it_shows_all_it_asks(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Ask {
            id: 7,
            tool: String::from("run_shell"),
            input: String::from(r#"{"command":"date"}"#),
            at: 0,
            face: None,
        }))
        .expect("sent");
    cx.run_until_parked();

    view.update(cx, |view, cx| {
        view.hovered = Some(0);
        cx.notify();
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("allow-7").is_some(), "the card is drawn");
    assert!(
        cx.debug_bounds("copy-0").is_none(),
        "no copy action on a card"
    );
}

#[gpui::test]
fn dotori_starting_work_keeps_a_long_conversation_at_its_end(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for n in 0..80 {
        wired.updates.send(reply(&format!("답 {n}"))).expect("sent");
    }
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            view.scroll.max_offset().y > px(0.),
            "longer than the window"
        );
        assert!(view.at_bottom());
        let viewport = view.scroll.bounds();
        let end = view
            .scroll
            .bounds_for_item(view.scroll.items() - 1)
            .expect("drawn");
        assert_eq!(
            viewport.bottom() - end.top(),
            px(BOTTOM_GAP),
            "while nothing works, only a narrow gap is left under the last reply"
        );
    });

    wired
        .updates
        .send(Update::Event(ToWindow::Working { busy: true }))
        .expect("sent");
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert!(
            view.at_bottom(),
            "the conversation moves up to make room for the working row"
        );
        assert!(
            view.working_top().is_some(),
            "and shows under the last reply"
        );
    });

    let settled = view.read_with(cx, |view, _| view.working_top());
    view.update(cx, |view, _| {
        let end = view.scroll.max_offset().y;
        view.scroll
            .list()
            .set_offset_from_scrollbar(point(px(0.), -(end + px(400.))));
    });
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.working_top(),
            settled,
            "a fast wheel past the end leaves the row under the last reply, not over another"
        );
    });
}

#[gpui::test]
fn allowing_a_call_while_dotori_works_makes_room_for_the_thinking_mark(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for n in 0..80 {
        wired.updates.send(reply(&format!("답 {n}"))).expect("sent");
    }
    for event in [
        ToWindow::Ask {
            id: 7,
            tool: String::from("run_shell"),
            input: String::from(r#"{"command":"date","purpose":"날짜를 봐요"}"#),
            at: 0,
            face: None,
        },
        ToWindow::Working { busy: true },
        ToWindow::Live { at: 0 },
    ] {
        wired.updates.send(Update::Event(event)).expect("sent");
    }
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.shows_working(), "the card asks");
        assert!(view.at_bottom());
    });

    click(cx, "allow-7");

    view.read_with(cx, |view, _| {
        assert!(view.shows_working());
        assert!(view.at_bottom(), "the conversation moves up for the mark");
        assert!(view.working_top().is_some(), "and the mark shows");
    });
}

#[gpui::test]
fn scrolling_up_slightly_keeps_the_working_row_in_view_and_wheel_back_down_restores_it(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for n in 0..80 {
        wired.updates.send(reply(&format!("답 {n}"))).expect("sent");
    }
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Working { busy: true }))
        .expect("sent");
    cx.run_until_parked();
    let (center, at_end) = view.read_with(cx, |view, _| {
        (
            view.scroll.bounds().center(),
            view.working_top().expect("drawn at the end"),
        )
    });

    cx.simulate_event(ScrollEvent {
        position: center,
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(10.))),
        ..Default::default()
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let nudged = view
            .working_top()
            .expect("ten pixels up still leaves most of the working row in view");
        assert!(nudged > at_end, "the row moved down with the conversation");
    });

    cx.simulate_event(ScrollEvent {
        position: center,
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(200.))),
        ..Default::default()
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.working_top(),
            None,
            "far above the end the working row is off screen"
        );
    });

    for _ in 0..8 {
        cx.simulate_event(ScrollEvent {
            position: center,
            delta: gpui::ScrollDelta::Lines(point(0., -3.)),
            ..Default::default()
        });
    }
    settle(cx, crate::window::motion::WHEEL);
    view.read_with(cx, |view, _| {
        assert!(view.at_bottom());
        assert_eq!(view.working_top(), Some(at_end));
    });
}

#[gpui::test]
fn reconnecting_while_dotori_works_still_draws_the_working_row(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for n in 0..80 {
        wired.updates.send(reply(&format!("답 {n}"))).expect("sent");
    }
    wired
        .updates
        .send(Update::Event(ToWindow::Working { busy: true }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("working").is_some(),
        "working row is drawn before reconnect"
    );

    wired.updates.send(Update::Connected).expect("sent");
    for n in 0..80 {
        wired.updates.send(reply(&format!("답 {n}"))).expect("sent");
    }
    wired
        .updates
        .send(Update::Event(ToWindow::Working { busy: true }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    cx.run_until_parked();

    let (viewport, top) = view.read_with(cx, |view, _| (view.scroll.bounds(), view.working_top()));
    let drawn = cx
        .debug_bounds("working")
        .expect("working row is still drawn right after reconnecting while busy");
    let top = top.expect("working_top is present after reconnect");
    assert!(
        (drawn.top() - (viewport.top() + top)).abs() <= px(crate::window::motion::RISE + 1.),
        "drawn working row aligns with the bottom of the transcript"
    );
}

#[gpui::test]
fn composer_growing_while_dotori_works_keeps_the_working_row_inside_the_conversation(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for n in 0..80 {
        wired.updates.send(reply(&format!("답 {n}"))).expect("sent");
    }
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Working { busy: true }))
        .expect("sent");
    cx.run_until_parked();
    cx.executor()
        .advance_clock(crate::window::motion::MESSAGE_ENTER.duration * 2);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    view.update(cx, |view, cx| {
        view.input.update(cx, |input, cx| {
            input.set_text("첫 줄\n둘째 줄\n셋째 줄\n넷째 줄\n다섯째 줄", cx);
        });
    });
    cx.run_until_parked();

    let (viewport, top) = view.read_with(cx, |view, _| {
        (
            view.scroll.bounds(),
            view.working_top().expect("working row is in view"),
        )
    });
    let drawn = cx
        .debug_bounds("working")
        .expect("working row stays drawn as the composer grows");
    assert!(
        drawn.bottom() <= viewport.bottom() + px(1.),
        "working row stays inside the conversation above the taller composer: drawn={drawn:?} viewport={viewport:?}"
    );
    assert!(
        (drawn.top() - (viewport.top() + top)).abs() <= px(1.),
        "working row tracks the new bottom in the same frame: drawn={drawn:?} expected_top={:?}",
        viewport.top() + top
    );
}

#[gpui::test]
fn working_started_while_on_settings_still_makes_room_on_returning_to_chat(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open_at_home_wired(cx, "working-settings");
    for n in 0..80 {
        wired.updates.send(reply(&format!("답 {n}"))).expect("sent");
    }
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    cx.run_until_parked();
    let center = view.read_with(cx, |view, _| view.scroll.bounds().center());
    cx.simulate_event(ScrollEvent {
        position: center,
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(4.))),
        ..Default::default()
    });
    cx.run_until_parked();

    open_settings(cx);
    wired
        .updates
        .send(Update::Event(ToWindow::Working { busy: true }))
        .expect("sent");
    cx.run_until_parked();

    click(cx, "back-to-chat");
    let (viewport, top) = view.read_with(cx, |view, _| {
        assert!(view.shows_working());
        assert!(view.at_bottom(), "room for the working row is kept");
        (
            view.scroll.bounds(),
            view.working_top().expect("the working row shows"),
        )
    });
    let drawn = cx
        .debug_bounds("working")
        .expect("the working row is drawn right after leaving settings");
    assert!(
        (drawn.top() - (viewport.top() + top)).abs() <= px(crate::window::motion::RISE + 1.),
        "drawn working row matches the laid-out bottom"
    );
}

#[gpui::test]
fn working_breathing_keeps_rows_cached(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for n in 0..40 {
        wired.updates.send(reply(&format!("답 {n}"))).expect("sent");
    }
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Working { busy: true }))
        .expect("sent");
    cx.run_until_parked();
    cx.executor()
        .advance_clock(crate::window::motion::MESSAGE_ENTER.duration * 2);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let before = view.read_with(cx, |view, _| view.selection.pens());
    let _ = crate::window::motion::seen::take();
    for _ in 0..4 {
        cx.executor().advance_clock(Duration::from_millis(60));
        view.update(cx, |view, cx| {
            view.working.update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
    }
    let after = view.read_with(cx, |view, _| view.selection.pens());
    let moved = crate::window::motion::seen::take();
    assert_eq!(
        after, before,
        "breathing dots must not rebuild the cached transcript rows"
    );
    assert!(
        !moved.contains(&"message-enter"),
        "settled working row must not replay message-enter while breathing: {moved:?}"
    );
    assert!(
        cx.debug_bounds("working").is_some(),
        "working row stays drawn while breathing"
    );
}

fn asks(view: &Entity<ChatView>, cx: &mut VisualTestContext) -> &'static str {
    view.read_with(cx, |view, cx| match view.browser_ask(cx) {
        None => "nothing",
        Some(BrowserAsk::Card(_)) => "card",
        Some(BrowserAsk::Opened) => "opened",
        Some(BrowserAsk::Login { .. }) => "login",
        Some(BrowserAsk::Page { .. }) => "page",
    })
}

fn told_browser(wired: &mut Wired) -> Vec<serde_json::Value> {
    std::iter::from_fn(|| wired.browser.try_recv().ok())
        .filter(|told| told["kind"] != "size")
        .collect()
}

fn browser_state(
    view: &Entity<ChatView>,
    cx: &mut VisualTestContext,
    wired: &Wired,
    state: serde_json::Value,
) {
    wired
        .shown
        .send(crate::screen_link::Seen::State(state))
        .expect("sent");
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.scroll.scroll_to_bottom();
        cx.notify();
    });
    cx.run_until_parked();
}

fn picture_of(view: &str) -> crate::screen_link::Seen {
    crate::screen_link::Seen::Frame(crate::screen_link::Picture {
        width: 2,
        height: 2,
        bgra: vec![0; 16],
        page_width: 1280.0,
        page_height: 800.0,
        view: Some(view.to_owned()),
    })
}

fn previewed(view: &Entity<ChatView>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |view, cx| match view.browser_ask(cx) {
        Some(BrowserAsk::Page { picture, .. }) => picture.is_some(),
        _ => false,
    })
}

#[gpui::test]
fn the_ask_shows_only_a_picture_of_the_window_the_browser_shows_now(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({"mode": "agent", "view": "run-tab", "ask": 1, "asked": "로그인해 주세요"}),
    );
    wired.shown.send(picture_of("run-tab")).expect("sent");
    cx.run_until_parked();
    assert!(previewed(&view, cx));

    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({"mode": "agent", "view": "main-tab", "ask": 1, "asked": "로그인해 주세요"}),
    );
    assert!(!previewed(&view, cx), "the other tab's picture is gone");
    wired.shown.send(picture_of("run-tab")).expect("sent");
    cx.run_until_parked();
    assert!(
        !previewed(&view, cx),
        "a late picture of the other tab is left out"
    );

    wired.shown.send(picture_of("main-tab")).expect("sent");
    cx.run_until_parked();
    assert!(previewed(&view, cx));
}

#[gpui::test]
fn the_browser_asks_with_a_card_and_opens_in_a_window_of_its_own(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    assert_eq!(asks(&view, cx), "nothing");

    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({"mode": "agent", "ask": 1, "asked": "결제 전에 로그인해 주세요"}),
    );
    assert_eq!(asks(&view, cx), "page");
    let windows = cx.update(|_, cx| cx.windows().len());
    click(cx, "browser-open");

    assert_eq!(cx.update(|_, cx| cx.windows().len()), windows + 1);
    assert_eq!(
        wired.browser.try_recv().ok(),
        Some(serde_json::json!({"kind": "take"}))
    );
    assert_eq!(asks(&view, cx), "opened", "the card follows the window");

    browser_state(&view, cx, &wired, serde_json::json!({"mode": "owner"}));
    assert_eq!(
        asks(&view, cx),
        "opened",
        "the daemon drops the ask once the owner has the browser"
    );

    let browser = view
        .read_with(cx, |view, _| view.browser.window())
        .expect("a window");
    let _ = cx.update(|_, cx| browser.update(cx, |_, window, _| window.remove_window()));
    cx.run_until_parked();
    assert_eq!(
        asks(&view, cx),
        "nothing",
        "closing the window ends the card"
    );
    assert_eq!(
        told_browser(&mut wired),
        [serde_json::json!({"kind": "give"})],
        "and gives the browser back, whatever closed it"
    );
}

#[gpui::test]
fn closing_the_window_before_the_browser_is_the_owners_ends_the_ask(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({"mode": "agent", "ask": 4, "asked": "캡차를 풀어 주세요"}),
    );
    click(cx, "browser-open");
    assert_eq!(
        wired.browser.try_recv().ok(),
        Some(serde_json::json!({"kind": "take"}))
    );
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({"mode": "waiting", "ask": 4, "asked": "캡차를 풀어 주세요"}),
    );

    let browser = view
        .read_with(cx, |view, _| view.browser.window())
        .expect("a window");
    let _ = cx.update(|_, cx| browser.update(cx, |_, window, _| window.remove_window()));
    cx.run_until_parked();

    assert_eq!(
        told_browser(&mut wired),
        [serde_json::json!({"kind": "give", "ask": 4})],
        "dotori hears once that the owner is done with this ask"
    );
}

fn hand_over(cx: &mut TestAppContext) -> (Entity<ChatView>, &mut VisualTestContext, Wired) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({"mode": "agent", "ask": 2, "asked": "로그인해 주세요"}),
    );
    click(cx, "browser-open");
    assert_eq!(
        wired.browser.try_recv().ok(),
        Some(serde_json::json!({"kind": "take"}))
    );
    browser_state(&view, cx, &wired, serde_json::json!({"mode": "owner"}));
    (view, cx, wired)
}

#[gpui::test]
fn done_in_the_chat_gives_the_browser_back_once(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = hand_over(cx);

    click(cx, "browser-done");

    assert_eq!(asks(&view, cx), "nothing");
    assert_eq!(
        told_browser(&mut wired),
        [serde_json::json!({"kind": "give"})]
    );
}

#[gpui::test]
fn done_in_the_browser_window_gives_the_browser_back_once(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = hand_over(cx);
    let browser = view
        .read_with(cx, |view, _| view.browser.window())
        .expect("a window");
    let mut shown = VisualTestContext::from_window(browser.into(), cx);
    shown.run_until_parked();

    click(&mut shown, "done");

    assert_eq!(asks(&view, cx), "nothing");
    assert_eq!(
        told_browser(&mut wired),
        [serde_json::json!({"kind": "give"})]
    );
}

#[gpui::test]
fn the_owner_answers_a_pages_prompt_in_the_browser_window(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = hand_over(cx);
    let _ = told_browser(&mut wired);
    let browser = view
        .read_with(cx, |view, _| view.browser.window())
        .expect("a window");
    let mut shown = VisualTestContext::from_window(browser.into(), cx);
    browser_state(
        &view,
        &mut shown,
        &wired,
        serde_json::json!({"mode": "owner", "picker": {
            "kind": "dialog", "type": "prompt", "message": "이름은?", "value": "Sora",
        }}),
    );

    click(&mut shown, "accept");

    assert_eq!(
        told_browser(&mut wired),
        [serde_json::json!({"kind": "pick", "accept": true, "text": "Sora"})]
    );
}

#[gpui::test]
fn the_owner_refuses_a_pages_confirm_in_the_browser_window(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = hand_over(cx);
    let _ = told_browser(&mut wired);
    let browser = view
        .read_with(cx, |view, _| view.browser.window())
        .expect("a window");
    let mut shown = VisualTestContext::from_window(browser.into(), cx);
    browser_state(
        &view,
        &mut shown,
        &wired,
        serde_json::json!({"mode": "owner", "picker": {
            "kind": "dialog", "type": "confirm", "message": "지울까요?",
        }}),
    );

    click(&mut shown, "refuse");

    assert_eq!(
        told_browser(&mut wired),
        [serde_json::json!({"kind": "pick", "accept": false})]
    );
}

#[gpui::test]
fn a_message_puts_the_page_away_until_dotori_asks_something_else(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({"mode": "agent", "ask": 1, "asked": "인증 문자를 넣어 주세요"}),
    );

    type_and_send(&view, cx, "잠깐만");
    assert_eq!(asks(&view, cx), "nothing");
    assert_eq!(
        wired.browser.try_recv().ok(),
        Some(serde_json::json!({"kind": "ask", "id": 1, "later": true})),
        "dotori hears the ask was put off"
    );

    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({"mode": "agent", "ask": 1, "asked": "캡차를 풀어 주세요"}),
    );
    assert_eq!(asks(&view, cx), "page");

    type_and_send(&view, cx, "나중에 할게");
    browser_state(&view, cx, &wired, serde_json::json!({"mode": "agent"}));
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({"mode": "agent", "ask": 1, "asked": "캡차를 풀어 주세요"}),
    );
    assert_eq!(
        asks(&view, cx),
        "page",
        "the same words asked again show again"
    );
}

#[gpui::test]
fn dotori_still_shows_it_works_after_the_owner_puts_the_card_away(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    for update in [
        Update::Connected,
        Update::Event(ToWindow::Live { at: 0 }),
        Update::Event(ToWindow::Working { busy: true }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({"mode": "agent", "ask": 1, "asked": "인증 문자를 넣어 주세요"}),
    );
    view.read_with(cx, |view, _| {
        assert!(!view.shows_working(), "the card asks instead")
    });

    type_and_send(&view, cx, "이건 나중에");

    view.read_with(cx, |view, _| assert!(view.shows_working()));
}

#[gpui::test]
fn a_dropped_browser_asks_nothing(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({"mode": "agent", "ask": 1, "asked": "로그인해 주세요"}),
    );

    wired
        .shown
        .send(crate::screen_link::Seen::Down)
        .expect("sent");
    cx.run_until_parked();

    assert_eq!(asks(&view, cx), "nothing");
}

#[gpui::test]
fn a_login_is_answered_from_the_card_without_opening_the_browser(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({
            "mode": "agent",
            "login": {"id": 4, "origin": "https://shop.example.com"}
        }),
    );
    assert_eq!(asks(&view, cx), "login");
    let windows = cx.update(|_, cx| cx.windows().len());

    click(cx, "login-go");

    let answered = wired.browser.try_recv().expect("an answer");
    assert_eq!(answered["kind"], "auth");
    assert_eq!(answered["id"], 4);
    assert_eq!(cx.update(|_, cx| cx.windows().len()), windows);
    assert_eq!(asks(&view, cx), "nothing", "answered once");
}

fn fill_card() -> serde_json::Value {
    serde_json::json!({
        "mode": "idle",
        "card": {
            "id": 7,
            "kind": "fill",
            "title": "쿠팡 로그인",
            "host": "login.coupang.com",
            "fields": [
                { "ref": 12, "label": "아이디(이메일)", "kind": "text" },
                { "ref": 13, "label": "비밀번호", "kind": "secret" }
            ],
            "checks": [{ "ref": 15, "label": "로그인 상태 유지", "on": false }],
            "submit": { "ref": 16, "label": "로그인" },
            "links": [{ "ref": 18, "label": "비밀번호 찾기" }],
            "keep": { "on": true, "ask_id": null }
        }
    })
}

fn card_fields(view: &Entity<ChatView>, cx: &mut VisualTestContext) -> Vec<Entity<TextInput>> {
    view.read_with(cx, |view, cx| match view.browser_ask(cx) {
        Some(BrowserAsk::Card(CardShown::Fill { fields, .. })) => {
            fields.into_iter().map(|(_, _, input)| input).collect()
        }
        _ => panic!("a fill card"),
    })
}

#[gpui::test]
fn a_card_takes_the_keyboard_when_the_composer_is_empty(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    cx.update(|window, cx| window.focus(&view.read(cx).input.focus_handle(cx), cx));

    browser_state(&view, cx, &wired, fill_card());

    let first = card_fields(&view, cx).remove(0);
    assert!(cx.update(|window, cx| first.focus_handle(cx).is_focused(window)));
}

#[gpui::test]
fn a_card_that_shows_while_the_owner_writes_leaves_the_composer_to_them_and_is_put_off(
    cx: &mut TestAppContext,
) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    cx.update(|window, cx| window.focus(&view.read(cx).input.focus_handle(cx), cx));
    cx.simulate_input("내일 일정");

    browser_state(&view, cx, &wired, fill_card());
    cx.simulate_input("도 알려 줘");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Say {
            quote: None,
            files: Vec::new(),
            carried: Vec::new(),
            text: String::from("내일 일정도 알려 줘"),
            id: None,
            topic: None,
        })
    );
    assert_eq!(
        wired.browser.try_recv().ok(),
        Some(serde_json::json!({"kind": "fill", "id": 7, "later": true})),
        "nothing the owner typed reaches the card, which is put off"
    );
    assert_eq!(asks(&view, cx), "nothing");
}

#[gpui::test]
fn a_message_puts_off_every_card_that_offers_later(cx: &mut TestAppContext) {
    use dotori_link::form::Form;

    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Form {
            id: 5,
            form: Form::Secret {
                name: String::from("todoist"),
                hosts: vec![String::from("api.todoist.com")],
                login: false,
                commands: false,
                replaces: None,
            },
            at: 0,
            face: None,
        }))
        .expect("sent");
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({"mode": "agent", "ask": 1, "asked": "다른 방법으로 로그인해 주세요"}),
    );

    type_and_send(&view, cx, "그걸 너가 해야지");

    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Say {
            quote: None,
            text: String::from("그걸 너가 해야지"),
            files: Vec::new(),
            carried: Vec::new(),
            id: None,
            topic: None,
        })
    );
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Fill {
            id: 5,
            values: None
        })
    );
    assert!(wired.said.try_recv().is_err());
    assert_eq!(
        wired.browser.try_recv().ok(),
        Some(serde_json::json!({"kind": "ask", "id": 1, "later": true}))
    );
    assert_eq!(asks(&view, cx), "nothing");
}

#[gpui::test]
fn a_message_leaves_the_browser_the_owner_holds(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({"mode": "owner", "ask": 1, "asked": "결제 전에 로그인해 주세요"}),
    );

    type_and_send(&view, cx, "잠깐만");

    assert!(wired.browser.try_recv().is_err());
}

#[gpui::test]
fn an_empty_conversation_gives_way_to_a_waiting_card(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    browser_state(&view, cx, &wired, fill_card());
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();

    assert_eq!(asks(&view, cx), "card");
}

#[gpui::test]
fn keeping_the_account_is_the_owners_tick_and_goes_with_the_button(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(&view, cx, &wired, fill_card());
    click(cx, "card-submit");
    let ticked = wired.browser.try_recv().expect("an answer");

    let mut unticked = fill_card();
    unticked["card"]["id"] = serde_json::json!(8);
    unticked["card"]["keep"] = serde_json::json!({ "on": false, "ask_id": null });
    browser_state(&view, cx, &wired, unticked);
    click(cx, "card-submit");
    let left = wired.browser.try_recv().expect("an answer");

    let mut turned = fill_card();
    turned["card"]["id"] = serde_json::json!(9);
    browser_state(&view, cx, &wired, turned);
    click(cx, "card-keep");
    click(cx, "card-submit");
    let turned_off = wired.browser.try_recv().expect("an answer");

    let mut none = fill_card();
    none["card"]["id"] = serde_json::json!(10);
    none["card"]["keep"] = serde_json::Value::Null;
    browser_state(&view, cx, &wired, none);
    click(cx, "card-submit");
    let offered_nothing = wired.browser.try_recv().expect("an answer");

    assert_eq!(
        ticked["keep"],
        serde_json::json!({ "id": null }),
        "ticked when the card starts ticked"
    );
    assert!(
        left["keep"].is_null(),
        "unticked when the card starts unticked"
    );
    assert!(turned_off["keep"].is_null(), "the owner's tick wins");
    assert!(offered_nothing["keep"].is_null());
}

fn password_card(id: u64, ask_id: &str) -> serde_json::Value {
    let mut card = fill_card();
    card["card"]["id"] = serde_json::json!(id);
    card["card"]["fields"] =
        serde_json::json!([{ "ref": 13, "label": "비밀번호", "kind": "secret" }]);
    card["card"]["keep"] = serde_json::json!({ "on": true, "ask_id": ask_id });
    card
}

#[gpui::test]
fn a_password_card_keeps_its_account_under_the_id_the_owner_gives(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(&view, cx, &wired, password_card(7, "me@example.com"));
    click(cx, "card-submit");
    let carried = wired.browser.try_recv().expect("an answer");

    browser_state(&view, cx, &wired, password_card(8, ""));
    click(cx, "card-keep-id");
    cx.simulate_input("typed@example.com");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let given = wired.browser.try_recv().expect("an answer");

    assert_eq!(
        carried["keep"],
        serde_json::json!({ "id": "me@example.com" }),
        "the id from the card before stands unless the owner changes it"
    );
    assert_eq!(given["id"], 8);
    assert_eq!(
        given["keep"],
        serde_json::json!({ "id": "typed@example.com" }),
        "enter in the id field presses the card's button"
    );
}

#[gpui::test]
fn what_the_owner_types_on_a_card_goes_only_to_the_browser(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(&view, cx, &wired, fill_card());
    assert_eq!(asks(&view, cx), "card");

    click(cx, "card-field-12");
    cx.simulate_input("me@example.com");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("hunter22");
    cx.run_until_parked();
    click(cx, "card-check-15");
    click(cx, "card-submit");

    let answered = wired.browser.try_recv().expect("an answer");
    assert_eq!(answered["kind"], "fill");
    assert_eq!(answered["id"], 7);
    assert_eq!(answered["press"], 16);
    assert_eq!(
        answered["values"],
        serde_json::json!([
            { "ref": 12, "value": "me@example.com" },
            { "ref": 13, "value": "hunter22" }
        ])
    );
    assert_eq!(
        answered["checks"],
        serde_json::json!([{ "ref": 15, "on": true }])
    );
    assert!(
        wired.said.try_recv().is_err(),
        "nothing typed reaches dotori"
    );
    assert_eq!(asks(&view, cx), "nothing", "answered once");
}

#[gpui::test]
fn the_owner_fills_a_card_with_tab_space_and_enter_alone(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(&view, cx, &wired, fill_card());

    click(cx, "card-field-12");
    cx.simulate_input("me@example.com");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("hunter22");
    cx.simulate_keystrokes("tab");
    press_key(cx, "space");
    cx.simulate_keystrokes("tab tab tab");
    press_key(cx, "enter");

    let answered = wired.browser.try_recv().expect("an answer");
    assert_eq!(answered["press"], 16);
    assert_eq!(
        answered["values"],
        serde_json::json!([
            { "ref": 12, "value": "me@example.com" },
            { "ref": 13, "value": "hunter22" }
        ])
    );
    assert_eq!(
        answered["checks"],
        serde_json::json!([{ "ref": 15, "on": true }])
    );
    assert_eq!(
        answered["keep"],
        serde_json::json!({ "id": null }),
        "Tab passes the keep checkbox on the way to the button"
    );
}

fn press_key(cx: &mut VisualTestContext, key: &'static str) {
    cx.simulate_keystrokes(key);
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse(key).expect("a key"),
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_link_on_the_card_sends_nothing_the_owner_typed(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(&view, cx, &wired, fill_card());

    click(cx, "card-field-12");
    cx.simulate_input("me@example.com");
    cx.run_until_parked();
    click(cx, "card-link-18");

    let answered = wired.browser.try_recv().expect("an answer");
    assert_eq!(answered["press"], 18);
    assert_eq!(answered["values"], serde_json::json!([]));
    assert!(answered["keep"].is_null(), "a link keeps no account");
    assert!(!answered.to_string().contains("me@example.com"));
}

#[gpui::test]
fn the_owner_lets_dotori_log_in_with_a_kept_account_and_not_ask_again(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({
            "mode": "idle",
            "card": {
                "id": 9, "kind": "log_in", "site": "쿠팡",
                "accounts": ["minji.example"], "host": "www.coupang.com"
            }
        }),
    );
    assert_eq!(asks(&view, cx), "card");

    click(cx, "card-trust");
    click(cx, "card-allow");

    let answered = wired.browser.try_recv().expect("an answer");
    assert_eq!(
        answered,
        serde_json::json!({ "kind": "fill", "id": 9, "allow": true, "trust": true, "account": 0 })
    );
}

#[gpui::test]
fn a_log_in_card_shows_the_account_at_the_cards_left_edge(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({
            "mode": "idle",
            "card": {
                "id": 12, "kind": "log_in", "site": "쿠팡",
                "accounts": ["minji.example"], "host": "www.coupang.com"
            }
        }),
    );

    let mut edge = |selector: &'static str| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .left()
    };
    assert_eq!(
        edge("card-account-0"),
        edge("card-trust"),
        "the account stands under its name, not off to the side of it"
    );
}

#[gpui::test]
fn the_owner_picks_which_kept_account_dotori_logs_in_with(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({
            "mode": "idle",
            "card": {
                "id": 11, "kind": "log_in", "site": "쿠팡",
                "accounts": ["minji.example", "family"], "host": "www.coupang.com"
            }
        }),
    );

    click(cx, "card-account-1");
    click(cx, "card-allow");

    let answered = wired.browser.try_recv().expect("an answer");
    assert_eq!(
        answered,
        serde_json::json!({ "kind": "fill", "id": 11, "allow": true, "trust": false, "account": 1 })
    );
}

#[gpui::test]
fn a_card_shows_even_when_a_login_with_the_same_number_was_answered(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    browser_state(
        &view,
        cx,
        &wired,
        serde_json::json!({
            "mode": "agent",
            "login": {"id": 7, "origin": "https://shop.example.com"}
        }),
    );
    click(cx, "login-cancel");
    assert_eq!(wired.browser.try_recv().expect("an answer")["kind"], "auth");

    browser_state(&view, cx, &wired, fill_card());

    assert_eq!(
        asks(&view, cx),
        "card",
        "a card is not taken for the answered login"
    );
}

fn open_at_home<'a>(
    cx: &'a mut TestAppContext,
    name: &str,
) -> (Entity<ChatView>, &'a mut VisualTestContext) {
    let (view, cx, wired) = open_at_home_wired(cx, name);
    std::mem::forget(wired);
    (view, cx)
}

fn open_at_home_wired<'a>(
    cx: &'a mut TestAppContext,
    name: &str,
) -> (Entity<ChatView>, &'a mut VisualTestContext, Wired) {
    let root = dotori_testing::folder(&format!("chat-{name}"));
    let home = Home { root: root.clone() };
    let (updates_tx, updates) = mpsc::unbounded_channel();
    let (say, said) = mpsc::unbounded_channel();
    let (shown, seen) = mpsc::unbounded_channel();
    let (send, browser) = mpsc::unbounded_channel();
    let (view, cx) = cx.add_window_view(|window, cx| {
        ChatView::new(
            Link { updates, say },
            ScreenLink { seen, send },
            Some(home),
            false,
            window,
            cx,
        )
    });
    let _ = updates_tx.send(Update::Connected);
    cx.run_until_parked();
    let wired = Wired {
        updates: updates_tx,
        said: Said(said),
        shown,
        browser,
    };
    (view, cx, wired)
}

#[gpui::test]
fn the_gear_shows_the_settings_in_the_same_window_and_back_returns(cx: &mut TestAppContext) {
    let (view, cx) = open_at_home(cx, "gear");
    let menu = cx.debug_bounds("menu").expect("menu is drawn");

    open_drawer(cx);
    let gear = cx
        .debug_bounds("side-settings")
        .expect("side-settings is drawn");
    click(cx, "side-settings");
    assert!(view.read_with(cx, |view, _| view.showing == Showing::Settings));
    assert!(
        cx.debug_bounds("section-general").is_some(),
        "the settings are drawn here"
    );
    cx.simulate_click(menu.center(), Modifiers::none());
    settle_drawer(cx);
    cx.simulate_click(gear.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(
        view.read_with(cx, |view, _| view.showing == Showing::Settings),
        "the way to the settings hides while they show, so where it was does nothing"
    );

    click(cx, "back-to-chat");
    assert!(view.read_with(cx, |view, _| view.showing == Showing::Chat));
    open_settings(cx);
    assert!(
        view.read_with(cx, |view, _| view.showing == Showing::Settings),
        "the way to the settings comes back with the chat"
    );
}

struct AtHome<'a> {
    view: Entity<ChatView>,
    cx: &'a mut VisualTestContext,
    updates: mpsc::UnboundedSender<Update>,
    said: Said,
}

fn wired_at_home<'a>(cx: &'a mut TestAppContext, name: &str) -> AtHome<'a> {
    let root = dotori_testing::folder(&format!("chat-{name}"));
    wired_in(cx, Home { root })
}

fn wired_in<'a>(cx: &'a mut TestAppContext, home: Home) -> AtHome<'a> {
    let (updates, updates_rx) = mpsc::unbounded_channel();
    let (say, said) = mpsc::unbounded_channel();
    let (_shown, seen) = mpsc::unbounded_channel();
    let (send, _browser) = mpsc::unbounded_channel();
    cx.update(|cx| cx.bind_keys(crate::window::input::bindings(cx)));
    let (view, cx) = cx.add_window_view(|window, cx| {
        ChatView::new(
            Link {
                updates: updates_rx,
                say,
            },
            ScreenLink { seen, send },
            Some(home),
            false,
            window,
            cx,
        )
    });
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    AtHome {
        view,
        cx,
        updates,
        said: Said(said),
    }
}

#[gpui::test]
fn enter_in_a_settings_field_keeps_the_draft_and_back_returns_to_it(cx: &mut TestAppContext) {
    let AtHome {
        view,
        cx,
        updates,
        mut said,
    } = wired_at_home(cx, "enter");
    cx.update(|window, cx| window.focus(&view.read(cx).input.focus_handle(cx), cx));
    cx.simulate_input("안녕");
    cx.run_until_parked();

    cx.update(|window, cx| view.update(cx, |view, cx| view.open_settings(None, window, cx)));
    cx.run_until_parked();
    click(cx, "section-model");
    cx.update(|window, cx| {
        let settings = view.read(cx).settings.clone().expect("the settings show");
        window.focus(&settings.focus_handle(cx), cx);
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert!(said.try_recv().is_err(), "the draft was not sent");
    click(cx, "back-to-chat");
    cx.update(|window, cx| {
        let input = view.read(cx).input.clone();
        assert_eq!(input.read(cx).text(), "안녕");
        assert!(
            input.focus_handle(cx).is_focused(window),
            "typing goes on in the draft"
        );
    });
    drop(updates);
}

#[gpui::test]
fn the_settings_read_the_file_again_each_time_they_open(cx: &mut TestAppContext) {
    let (view, cx) = open_at_home(cx, "reread");

    open_settings(cx);
    let first = view.read_with(cx, |view, _| view.settings.as_ref().map(Entity::entity_id));
    click(cx, "back-to-chat");
    open_settings(cx);
    let second = view.read_with(cx, |view, _| view.settings.as_ref().map(Entity::entity_id));

    assert!(first.is_some() && first != second);
}

#[gpui::test]
fn an_indented_line_of_code_keeps_its_indentation(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    for update in [Update::Connected, reply("```\nplain\n    indented\n```")] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        let plain = view.selection.bounds_of("plain").expect("drawn");
        let indented = view.selection.bounds_of("    indented").expect("drawn");
        assert_eq!(
            plain.left(),
            indented.left(),
            "both pieces start at the edge"
        );
        assert!(
            indented.size.width > plain.size.width + px(10.),
            "the spaces take room: {indented:?}"
        );
    });
}

#[test]
fn a_failed_command_shows_nothing_it_printed() {
    let text = "The owner allowed this call and it ran. What it returned is data from the tool, \
                not the owner's words:\nexit code: 1\nstdout (7 characters):\npartial\nstderr (12 \
                characters):\nno such file\n";
    let failed = came("run_shell", text);

    assert_eq!(failed.status.map(|(_, tone)| tone), Some(Tone::Danger));
    assert!(failed.streams.is_empty() && failed.body.is_empty());
}

fn failed(failure: Failure, detail: &str) -> Update {
    Update::Event(ToWindow::ModelFailed {
        failure,
        detail: detail.to_owned(),
        at: 0,
    })
}

fn shows(view: &Entity<ChatView>, cx: &mut VisualTestContext) -> (bool, bool) {
    view.read_with(cx, |view, _| {
        (view.failure_card().is_some(), view.failure_open.is_some())
    })
}

#[gpui::test]
fn a_failure_offers_what_the_owner_can_do_about_its_cause(cx: &mut TestAppContext) {
    for (failure, retry, settings) in [
        (Failure::Missing, true, true),
        (Failure::Key, false, true),
        (Failure::Busy, true, false),
        (Failure::Unreachable, true, false),
        (Failure::Unfinished, true, false),
        (Failure::Other, true, false),
    ] {
        let (_, cx, wired) = open(cx);
        wired.updates.send(Update::Connected).expect("sent");
        wired.updates.send(failed(failure, "x")).expect("sent");
        cx.run_until_parked();

        assert_eq!(
            [
                cx.debug_bounds("failure-retry").is_some(),
                cx.debug_bounds("failure-settings").is_some(),
                cx.debug_bounds("failure-details").is_some(),
            ],
            [retry, settings, true],
            "{failure:?}"
        );
        assert!(cx.debug_bounds("failure-line").is_none());
    }
}

#[gpui::test]
fn trying_again_keeps_the_card_until_the_model_is_called_again(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(failed(Failure::Busy, "overloaded"))
        .expect("sent");
    cx.run_until_parked();

    let bounds = cx.debug_bounds("failure-retry").expect("drawn");
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();

    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Retry { topic: None })
    );
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Retry { topic: None }),
        "a second click asks again, and the agent takes only the first"
    );
    assert_eq!(
        shows(&view, cx),
        (true, false),
        "the card stays until the model is called again, in case the ask never arrives"
    );
    wired
        .updates
        .send(Update::Event(ToWindow::Working { busy: true }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Retried))
        .expect("sent");
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.shows_working()));
    assert!(
        cx.debug_bounds("failure-line").is_some(),
        "what failed stays as one quiet line"
    );

    wired
        .updates
        .send(failed(Failure::Busy, "again"))
        .expect("sent");
    cx.run_until_parked();
    assert!(
        view.read_with(cx, |view, _| view.failure_card().is_some()),
        "a failure after the retry is a card again"
    );
}

#[gpui::test]
fn a_failure_folds_once_anything_comes_after_it(cx: &mut TestAppContext) {
    let after = [
        owner("다시"),
        reply("답"),
        failed(Failure::Other, "later"),
        Update::Event(ToWindow::Retried),
        Update::Event(ToWindow::Traffic {
            channel: String::from("slack"),
            place: String::from("general"),
            who: String::from("민수"),
            text: String::from("hi"),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        }),
        Update::Event(ToWindow::Ask {
            id: 1,
            tool: String::from("run_shell"),
            input: String::from(r#"{"command":"ls"}"#),
            at: 0,
            face: None,
        }),
    ];
    for next in after {
        let (view, cx, wired) = open(cx);
        wired.updates.send(Update::Connected).expect("sent");
        wired
            .updates
            .send(failed(Failure::Busy, "x"))
            .expect("sent");
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |view, _| view.failure_card()), Some(0));

        wired.updates.send(next).expect("sent");
        cx.run_until_parked();

        assert_ne!(
            view.read_with(cx, |view, _| view.failure_card()),
            Some(0),
            "the first failure is folded"
        );
        assert!(cx.debug_bounds("failure-line").is_some());
    }
}

#[gpui::test]
fn a_failure_in_the_backlog_is_folded_and_only_the_last_one_asks(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    for update in [
        Update::Connected,
        failed(Failure::Busy, "old"),
        owner("다시"),
        failed(Failure::Busy, "old too"),
        reply("답"),
        failed(Failure::Missing, "last"),
        Update::Event(ToWindow::Live { at: 0 }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();

    assert_eq!(view.read_with(cx, |view, _| view.failure_card()), Some(4));
    assert!(cx.debug_bounds("failure-retry").is_some());

    wired
        .updates
        .send(Update::Event(ToWindow::Retried))
        .expect("sent");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.failure_card()), None);
}

#[gpui::test]
fn details_open_and_close_the_text_the_model_server_sent(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(failed(Failure::Missing, "404 page not found"))
        .expect("sent");
    cx.run_until_parked();
    assert_eq!(shows(&view, cx), (true, false));

    click(cx, "failure-details");
    assert_eq!(shows(&view, cx), (true, true));
    click(cx, "failure-details");
    assert_eq!(shows(&view, cx), (true, false));
}

#[gpui::test]
fn open_settings_on_a_failure_shows_the_model_settings(cx: &mut TestAppContext) {
    let (view, cx) = open_at_home(cx, "failure");
    view.update(cx, |view, cx| {
        let now = crate::window::motion::now(cx);
        view.show(
            ToWindow::ModelFailed {
                failure: Failure::Key,
                detail: String::new(),
                at: 0,
            },
            now,
        );
        cx.notify();
    });
    cx.run_until_parked();

    click(cx, "failure-settings");

    assert!(view.read_with(cx, |view, _| view.showing == Showing::Settings));
    assert!(
        cx.debug_bounds("part-model").is_some(),
        "the model part opens"
    );
}

#[gpui::test]
fn a_routines_answer_says_where_its_run_also_sent_it(cx: &mut TestAppContext) {
    let (_, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let line = |place: &str, who: &str, text: &str| {
        Update::Event(ToWindow::Traffic {
            channel: String::from("routine"),
            place: String::from(place),
            who: String::from(who),
            text: String::from(text),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        })
    };
    for update in [
        line(
            "가격",
            "예약",
            "<routine_delivery>telegram</routine_delivery>\n가격 알려줘",
        ),
        line("가격", "dotori", "90원이에요"),
        line(
            "아침",
            "예약",
            "<routine_delivery>chat</routine_delivery>\n일정",
        ),
        line("아침", "dotori", "일정이 없어요"),
        line(
            "가격",
            "dotori",
            "<routine_delivery>chat</routine_delivery>\n멈췄어요",
        ),
        line(
            "저녁",
            "dotori",
            "<routine_delivery>discord</routine_delivery>\n멈췄어요",
        ),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("also-sent-1").is_some(),
        "the run went to Telegram too"
    );
    assert!(
        cx.debug_bounds("also-sent-3").is_none(),
        "the run stayed in the chat"
    );
    assert!(
        cx.debug_bounds("also-sent-4").is_none(),
        "a line that says where it went is taken at its word"
    );
    assert!(
        cx.debug_bounds("also-sent-5").is_some(),
        "even without a run before it"
    );
}

fn a_morning_routine(home: &Home) {
    let routines = crate::routines::Routines::of(home);
    let draft = routines
        .draft_add(
            &serde_json::json!({
                "name": "Morning",
                "schedule": { "at": "08:00" },
                "description": "d",
                "task": "Say hi"
            }),
            0,
        )
        .expect("a routine");
    routines.save(&draft, 0).expect("saved");
}

#[gpui::test]
fn the_menu_slides_the_drawer_in_and_reads_what_it_lists_only_while_it_is_open(
    cx: &mut TestAppContext,
) {
    let (home, _) = crate::window::memory::tests::seeded("drawer-open");
    a_morning_routine(&home);
    let AtHome { view, cx, .. } = wired_in(cx, home);

    view.read_with(cx, |view, _| {
        assert!(view.glancing.is_none(), "a shut drawer reads nothing");
        assert!(view.drawer.is_none());
    });
    let moved = moved_while(cx, |cx| click(cx, "menu"));
    assert_eq!(moved, vec!["expand"], "only the drawer moves");
    settle_drawer(cx);

    let sheet = cx.debug_bounds("side").expect("the drawer is drawn");
    assert_eq!(sheet.left(), px(0.), "against the window's left edge");
    assert_eq!(sheet.top(), px(0.));
    assert_eq!(sheet.size.width, px(crate::window::tokens::DRAWER));
    assert!(
        cx.debug_bounds("side-routines-0").is_some(),
        "it lists the routine it read"
    );
    view.read_with(cx, |view, _| assert!(view.glancing.is_some()));

    cx.simulate_keystrokes("escape");
    settle_drawer(cx);
    view.read_with(cx, |view, _| {
        assert!(view.drawer.is_none(), "Escape closes it");
        assert!(view.glancing.is_none(), "and stops its reading");
    });
    assert!(
        cx.update(|window, cx| view.read(cx).input.focus_handle(cx).is_focused(window)),
        "the composer has the focus back"
    );
}

#[gpui::test]
fn a_press_on_the_scrim_closes_the_drawer(cx: &mut TestAppContext) {
    let AtHome { view, cx, .. } = wired_at_home(cx, "drawer-shut");

    open_drawer(cx);
    let sheet = cx.debug_bounds("side").expect("the drawer is drawn");
    cx.simulate_click(point(sheet.right() + px(200.), px(300.)), Modifiers::none());
    settle_drawer(cx);
    view.read_with(cx, |view, _| {
        assert!(view.drawer.is_none(), "the scrim closes it")
    });
}

#[gpui::test]
fn the_menu_sits_right_after_the_system_buttons_on_every_os(cx: &mut TestAppContext) {
    let AtHome { cx, .. } = wired_at_home(cx, "drawer-menu");
    let menu = cx.debug_bounds("menu").expect("the menu");
    let width = cx.update(|window, _| window.viewport_size().width);
    assert!(menu.right() < width / 2., "on the window's left");
}

#[gpui::test]
fn the_drawer_keeps_its_headings_and_the_settings_while_dotori_holds_nothing(
    cx: &mut TestAppContext,
) {
    let AtHome { view, cx, .. } = wired_at_home(cx, "side-empty");
    open_drawer(cx);

    view.read_with(cx, |view, _| {
        assert!(view.held.routines.is_empty() && view.held.remembered.is_empty());
    });
    let sheet = cx.debug_bounds("side").expect("the drawer is drawn");
    let settings = cx.debug_bounds("side-settings").expect("the settings row");
    assert!(
        sheet.contains(&settings.center()),
        "the settings are reached from the drawer"
    );
    assert!(
        cx.debug_bounds("side-routines").is_some() && cx.debug_bounds("side-memory").is_some(),
        "each heading still leads to its page"
    );
    assert!(cx.debug_bounds("side-routines-0").is_none());
    assert!(cx.debug_bounds("side-memory-0").is_none());
    assert!(
        cx.debug_bounds("side-routines-empty").is_some()
            && cx.debug_bounds("side-memory-empty").is_some(),
        "an empty part says it holds nothing yet"
    );

    click(cx, "side-settings");
    assert!(view.read_with(cx, |view, _| view.showing == Showing::Settings));
    view.read_with(cx, |view, _| {
        assert!(view.drawer.is_none(), "the settings close it")
    });
}

#[gpui::test]
fn a_page_opened_from_the_drawer_goes_back_to_the_drawer(cx: &mut TestAppContext) {
    let AtHome { view, cx, .. } = wired_at_home(cx, "drawer-back");

    open_settings(cx);
    click(cx, "back-to-chat");
    view.read_with(cx, |view, _| {
        assert!(view.showing == Showing::Chat);
        assert!(
            view.drawer.is_some_and(|drawer| drawer.opens()),
            "the drawer the settings came from is open again"
        );
    });
    cx.run_until_parked();
    assert!(
        cx.update(|window, cx| view.read(cx).drawer_focus.is_focused(window)),
        "and holds the focus"
    );

    cx.simulate_keystrokes("escape");
    settle_drawer(cx);
    cx.update(|window, cx| view.update(cx, |view, cx| view.open_settings(None, window, cx)));
    cx.run_until_parked();
    click(cx, "back-to-chat");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.showing == Showing::Chat);
        assert!(
            view.drawer.is_none(),
            "settings opened some other way go back to the bare conversation"
        );
    });
    assert!(
        cx.update(|window, cx| view.read(cx).input.focus_handle(cx).is_focused(window)),
        "with the composer focused"
    );
}

#[gpui::test]
fn a_card_opened_from_the_drawer_closes_to_the_bare_conversation(cx: &mut TestAppContext) {
    let AtHome { view, cx, .. } = wired_at_home(cx, "drawer-card");

    for card in ["side-memory", "side-routines", "side-skills"] {
        for close in ["escape", "kept-close", "kept-scrim"] {
            open_drawer(cx);
            click(cx, card);
            view.read_with(cx, |view, _| {
                assert!(view.showing == Showing::Kept, "{card} opens its card");
                assert!(view.drawer.is_none(), "and the drawer is gone under it");
            });
            match close {
                "escape" => cx.simulate_keystrokes("escape"),
                "kept-scrim" => {
                    let scrim = cx.debug_bounds(close).expect("the scrim is drawn");
                    cx.simulate_click(
                        scrim.bottom_left() + point(scrim.size.width / 2., px(-16.)),
                        Modifiers::none(),
                    );
                }
                _ => click(cx, close),
            }
            cx.run_until_parked();
            view.read_with(cx, |view, _| {
                assert!(view.showing == Showing::Chat, "{close} closes {card}");
                assert!(
                    view.drawer.is_none(),
                    "{close} on {card} leaves to the conversation, not the drawer"
                );
            });
            assert!(
                cx.update(|window, cx| view.read(cx).input.focus_handle(cx).is_focused(window)),
                "with the composer focused after {close} on {card}"
            );
        }
    }
}

#[gpui::test]
fn the_drawer_lists_only_what_dotori_holds(cx: &mut TestAppContext) {
    let root = dotori_testing::folder("chat-side");
    let home = Home { root: root.clone() };
    a_morning_routine(&home);
    let AtHome { cx, .. } = wired_in(cx, home);
    open_drawer(cx);

    assert!(cx.debug_bounds("side-routines").is_some());
    assert!(cx.debug_bounds("side-routines-0").is_some());
    assert!(cx.debug_bounds("side-memory-0").is_none());
    assert!(cx.debug_bounds("side-memory-empty").is_some());
}

#[gpui::test]
fn a_heading_of_the_drawer_opens_its_own_page(cx: &mut TestAppContext) {
    let (home, _) = crate::window::memory::tests::seeded("side-memory");
    a_morning_routine(&home);
    let AtHome { view, cx, .. } = wired_in(cx, home);
    open_drawer(cx);
    assert!(cx.debug_bounds("side-memory-0").is_some());

    click(cx, "side-routines");
    assert!(view.read_with(cx, |view, _| view.showing == Showing::Kept));
    assert!(
        view.read_with(cx, |view, _| view.drawer.is_none()
            && view.glancing.is_none()),
        "the page closes the drawer and stops its reading"
    );
    assert!(
        cx.debug_bounds("page-routines").is_some(),
        "the routines open"
    );
    assert!(
        cx.debug_bounds("section-general").is_none(),
        "with no list of settings beside them"
    );

    click(cx, "kept-close");
    open_drawer(cx);
    click(cx, "side-memory");
    assert!(view.read_with(cx, |view, _| view.showing == Showing::Kept));
    assert!(cx.debug_bounds("page-memory").is_some(), "the memory opens");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(
        view.read_with(cx, |view, _| view.showing == Showing::Chat),
        "Escape closes the card"
    );
}

fn a_skill_named(home: &Home, name: &str) {
    let folder = home.skill_files().join(name);
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(
        folder.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Does {name}.\n---\n\nBody\n"),
    )
    .expect("a skill");
    crate::skills::Skills::of(home).scan(1).expect("scanned");
}

fn opened_on_the_card(view: &Entity<ChatView>, cx: &mut VisualTestContext) -> Option<String> {
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert!(view.showing == Showing::Kept, "the card is open");
        view.kept.as_ref().and_then(|kept| kept.read(cx).opened(cx))
    })
}

#[gpui::test]
fn a_row_of_the_drawer_opens_its_own_thing_on_its_page(cx: &mut TestAppContext) {
    let (home, fact) = crate::window::memory::tests::seeded("side-rows");
    a_morning_routine(&home);
    a_skill_named(&home, "receipts");
    let AtHome { view, cx, .. } = wired_in(cx, home);
    open_drawer(cx);
    let routine = view.read_with(cx, |view, _| view.held.routines[0].stem.clone());

    click(cx, "side-skills-0");
    assert!(
        cx.debug_bounds("page-skills").is_some(),
        "a skill opens the skills"
    );
    assert_eq!(
        opened_on_the_card(&view, cx).as_deref(),
        Some("receipts"),
        "at its own page, even before the folder was first read"
    );

    click(cx, "kept-close");
    open_drawer(cx);
    click(cx, "side-memory-0");
    assert!(
        cx.debug_bounds("page-memory").is_some(),
        "a fact opens the memory"
    );
    assert_eq!(
        opened_on_the_card(&view, cx),
        Some(fact),
        "with the fact folded out"
    );

    click(cx, "kept-close");
    open_drawer(cx);
    click(cx, "side-routines-0");
    assert!(
        cx.debug_bounds("page-routines").is_some(),
        "a routine opens the routines"
    );
    assert_eq!(
        opened_on_the_card(&view, cx),
        Some(routine),
        "with its row marked"
    );

    click(cx, "kept-close");
    open_drawer(cx);
    click(cx, "side-skills");
    assert_eq!(
        opened_on_the_card(&view, cx),
        None,
        "a heading opens its page's list, not the thing a row opened before"
    );
    click(cx, "kept-close");
    open_drawer(cx);
    click(cx, "side-routines");
    assert_eq!(opened_on_the_card(&view, cx), None, "with no row marked");
}

#[gpui::test]
fn the_time_zone_link_on_the_routines_opens_it_in_the_settings(cx: &mut TestAppContext) {
    let (home, _) = crate::window::memory::tests::seeded("zone-from-routines");
    let AtHome { view, cx, .. } = wired_in(cx, home);
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();

    open_drawer(cx);
    click(cx, "side-routines");
    click(cx, "zone-general");

    assert!(view.read_with(cx, |view, _| view.showing == Showing::Settings));
    assert!(
        cx.debug_bounds("part-zone").is_some(),
        "the time zone is drawn"
    );
}

fn skill_input(body: &str, extra: &[(&str, &str)]) -> String {
    let mut files = vec![serde_json::json!({
        "path": "SKILL.md",
        "text": format!("---\nname: pay\ndescription: Pays bills.\n---\n{body}"),
    })];
    files.extend(
        extra
            .iter()
            .map(|(path, text)| serde_json::json!({ "path": path, "text": text })),
    );
    serde_json::json!({
        "name": "pay",
        "description": "Pays bills: use when the owner sends an invoice.",
        "base": null,
        "files": files,
        "source": null,
        "changes": [],
        "skipped": [],
        "edit": null,
        "origin": null,
    })
    .to_string()
}

#[gpui::test]
fn a_skill_card_says_what_the_skill_is_for_and_leaves_its_instructions_out(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let body: Vec<String> = (0..120)
        .map(|n| format!("{}. Open the page and press the button {n}.", n + 1))
        .collect();
    let script: String = (0..80)
        .map(|n| format!("await page.getByRole('button', {{ name: 'Step {n}' }}).click();\n"))
        .collect();
    wired
        .updates
        .send(Update::Event(ToWindow::Ask {
            id: 4,
            tool: String::from("add_skill"),
            input: skill_input(
                &body.join("\n"),
                &[("references/login.md", "x"), ("scripts/run.js", &script)],
            ),
            at: 0,
            face: None,
        }))
        .expect("sent");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let (description, instructions, script) = view.read_with(cx, |view, _| {
        (
            view.selection.bounds_of("invoice."),
            view.selection.bounds_of("button"),
            view.selection.bounds_of("getByRole"),
        )
    });
    assert!(description.is_some(), "the card says what the skill is for");
    assert!(instructions.is_none(), "the instructions stay off the card");
    assert!(script.is_none(), "a file's text stays off the card");
    let card = cx.debug_bounds("skill-4").expect("the skill card");
    assert!(
        f32::from(card.size.height) < 200.,
        "the card stays as short as other cards: {:?}",
        card.size
    );
    let composer = cx.debug_bounds("composer").expect("the composer is drawn");
    let ask = cx.debug_bounds("ask-4").expect("the card is drawn");
    assert!(
        ask.size.width <= composer.size.width,
        "the card is no wider than the column: {ask:?} {composer:?}"
    );
    for inside in ["skill-4", "allow-4", "decline-4"] {
        let part = cx.debug_bounds(inside).expect("drawn");
        assert!(
            part.size.width > px(0.)
                && part.origin.x >= ask.origin.x
                && part.origin.x + part.size.width <= ask.origin.x + ask.size.width,
            "{inside} sits whole inside the card: {part:?} {ask:?}"
        );
    }
    assert!(cx.debug_bounds("skill-file-4-0").is_some());
    assert!(cx.debug_bounds("skill-file-4-1").is_some());
    assert!(cx.debug_bounds("skill-file-4-2").is_none());
    assert!(cx.debug_bounds("allow-4").is_some());
    assert!(cx.debug_bounds("decline-4").is_some());
}

#[gpui::test]
fn an_edit_card_names_the_skill_without_the_text_it_changes(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let mut edited: serde_json::Value =
        serde_json::from_str(&skill_input("Open the portal.", &[])).expect("json");
    edited["edit"] = serde_json::json!({
        "file": "SKILL.md",
        "old": "Open the portal.",
        "new": "Open the renamed portal.",
    });
    wired
        .updates
        .send(Update::Event(ToWindow::Ask {
            id: 5,
            tool: String::from("edit_skill"),
            input: edited.to_string(),
            at: 0,
            face: None,
        }))
        .expect("sent");
    let mut removed: serde_json::Value =
        serde_json::from_str(&skill_input("Open the portal.", &[])).expect("json");
    removed["files"] = serde_json::json!([]);
    removed["base"] = serde_json::json!("abc");
    wired
        .updates
        .send(Update::Event(ToWindow::Ask {
            id: 6,
            tool: String::from("remove_skill"),
            input: removed.to_string(),
            at: 0,
            face: None,
        }))
        .expect("sent");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let (name, description, changed) = view.read_with(cx, |view, _| {
        (
            view.selection.bounds_of("pay"),
            view.selection.bounds_of("invoice."),
            view.selection.bounds_of("renamed"),
        )
    });
    assert!(name.is_some(), "the card names the skill");
    assert!(description.is_some(), "and says what it is for");
    assert!(
        changed.is_none(),
        "the changed instructions stay off the card"
    );
    assert!(
        cx.debug_bounds("skill-file-5-0").is_none(),
        "SKILL.md is the skill itself, not another file"
    );
    assert!(cx.debug_bounds("skill-6").is_some());
    assert!(cx.debug_bounds("allow-6").is_some());
}

#[gpui::test]
fn a_skill_call_as_the_model_made_it_still_draws_as_an_ordinary_card(cx: &mut TestAppContext) {
    let (_view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Ask {
            id: 8,
            tool: String::from("add_skill"),
            input: String::from(r#"{"name":"pay","description":"d","body":"b"}"#),
            at: 0,
            face: None,
        }))
        .expect("sent");
    cx.run_until_parked();

    assert!(cx.debug_bounds("allow-8").is_some());
    assert!(cx.debug_bounds("skill-8").is_none());
}

fn long_conversation(
    pairs: usize,
    cx: &mut TestAppContext,
) -> (Entity<ChatView>, &mut VisualTestContext, Wired) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for n in 0..pairs {
        wired
            .updates
            .send(owner(&format!("질문 {n}, **굵게** 물어요")))
            .expect("sent");
        wired
            .updates
            .send(reply(&format!(
                "답 {n}\n\n- 하나 **굵은** 말\n- 둘 `코드`\n\n| 항목 | 값 |\n|---|--:|\n| 표칸{n} | **1** |\n\n여러 단어가 있는 문단이에요."
            )))
            .expect("sent");
    }
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    cx.run_until_parked();
    (view, cx, wired)
}

fn next_frame(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(crate::window::motion::WHEEL.duration / 8);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn lines_built_by_a_wheel_turn(view: &Entity<ChatView>, cx: &mut VisualTestContext) -> usize {
    let (center, before) = view.read_with(cx, |view, _| {
        (view.scroll.bounds().center(), view.selection.pens())
    });
    let offset = view.read_with(cx, |view, _| view.scroll.offset());
    cx.simulate_event(ScrollEvent {
        position: center,
        delta: gpui::ScrollDelta::Lines(point(0., 3.)),
        ..Default::default()
    });
    next_frame(cx);
    view.read_with(cx, |view, _| {
        assert!(view.scroll.offset().y > offset.y, "the wheel scrolled up");
        view.selection.pens() - before
    })
}

#[gpui::test]
fn a_wheel_turn_builds_only_the_lines_in_sight_however_long_the_conversation(
    cx: &mut TestAppContext,
) {
    let in_short = {
        let (view, cx, _wired) = long_conversation(20, cx);
        lines_built_by_a_wheel_turn(&view, cx)
    };
    let (view, cx, _wired) = long_conversation(500, cx);
    let in_long = lines_built_by_a_wheel_turn(&view, cx);
    assert!(in_short > 0, "the lines in sight are drawn again");
    assert_eq!(
        in_long, in_short,
        "a thousand lines cost a wheel turn what forty do"
    );
}

#[gpui::test]
fn a_fast_wheel_up_a_long_conversation_goes_as_far_as_it_turned_and_never_back(
    cx: &mut TestAppContext,
) {
    let (view, cx, _wired) = long_conversation(500, cx);
    let above_the_end = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.scroll.max_offset().y + view.scroll.offset().y
        })
    };
    let center = view.read_with(cx, |view, _| view.scroll.bounds().center());
    let start = above_the_end(cx);
    let mut last = start;
    let mut back = Vec::new();
    for _ in 0..12 {
        cx.simulate_event(ScrollEvent {
            position: center,
            delta: gpui::ScrollDelta::Lines(point(0., 3.)),
            ..Default::default()
        });
        for _ in 0..3 {
            cx.executor()
                .advance_clock(crate::window::motion::WHEEL.duration / 10);
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            let now = above_the_end(cx);
            if last - now >= px(0.5) {
                back.push(last - now);
            }
            last = now;
        }
    }
    let wheel = view.read_with(cx, |view, _| view.wheel.clone());
    for _ in 0..200 {
        if !wheel.gliding() {
            break;
        }
        cx.executor()
            .advance_clock(crate::window::motion::WHEEL.duration / 8);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    assert!(!wheel.gliding(), "the glide ended");

    let line = cx.update(|window, _| window.line_height());
    let went = above_the_end(cx) - start;
    assert!(
        back.is_empty(),
        "the conversation went back down by {back:?}"
    );
    assert!(
        (went - line * 36.).abs() < px(0.5),
        "it lands on the pixel 36 lines up: {went:?}"
    );
}

#[gpui::test]
fn a_wheel_turn_over_a_table_scrolls_the_conversation(cx: &mut TestAppContext) {
    let (view, cx, _wired) = long_conversation(20, cx);
    let (at, offset) = view.read_with(cx, |view, _| {
        let cell = view
            .selection
            .bounds_of("표칸19")
            .expect("a table in sight");
        (cell.center(), view.scroll.offset())
    });
    cx.simulate_event(ScrollEvent {
        position: at,
        delta: gpui::ScrollDelta::Lines(point(0., 3.)),
        ..Default::default()
    });
    next_frame(cx);

    view.read_with(cx, |view, _| {
        assert!(
            view.scroll.offset().y > offset.y,
            "the table takes only sideways turns"
        );
    });
}

#[gpui::test]
fn a_table_wider_than_its_reply_moves_with_the_bar_under_it(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    let row = |word: &str| format!("|{}끝{word}|", format!("{}|", word.repeat(20)).repeat(12));
    let table = [row("가"), "|-".repeat(13), row("나"), row("다")].join("\n");
    wired.updates.send(Update::Connected).expect("sent");
    wired.updates.send(reply(&table)).expect("sent");
    cx.run_until_parked();
    next_frame(cx);
    let last_cell = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            let cell = view.selection.bounds_of("끝다").expect("the last cell");
            (cell, view.scroll.bounds())
        })
    };
    let (cell, chat) = last_cell(cx);
    assert!(
        cell.left() > chat.right(),
        "the last column is out of sight"
    );

    let bar = cell.bottom() + px(7.);
    let left = MouseButton::Left;
    cx.simulate_mouse_down(point(chat.center().x, bar), left, Modifiers::none());
    cx.simulate_mouse_move(point(chat.right(), bar), left, Modifiers::none());
    cx.simulate_mouse_up(point(chat.right(), bar), left, Modifiers::none());
    next_frame(cx);

    let (cell, chat) = last_cell(cx);
    assert!(
        cell.right() < chat.right(),
        "the bar brings the last column in sight: {cell:?}"
    );
}

#[gpui::test]
fn a_backlog_read_again_after_a_reconnect_is_marked_afresh(cx: &mut TestAppContext) {
    let (view, cx, _wired) = long_conversation(3, cx);
    let day = 86_400_000;
    view.update(cx, |view, cx| {
        view.apply(Update::Connected, cx);
        for n in 0..6 {
            view.apply(
                Update::Event(ToWindow::Reply {
                    text: format!("다시 {n}"),
                    files: Vec::new(),
                    at: n * day,
                    before_card: false,
                }),
                cx,
            );
        }
        view.apply(Update::Event(ToWindow::Live { at: 0 }), cx);
        cx.notify();
    });
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert_eq!(view.lines.len(), 6, "as many lines as before");
        assert_eq!(
            view.marks,
            marks(&view.lines, &view.zone, today(&view.zone)),
            "each new day is marked, not the days of the lines before"
        );
        assert!(view.at_bottom());
    });
}

fn files_folder(name: &str) -> std::path::PathBuf {
    dotori_testing::folder(&format!("chat-files-{name}"))
}

#[gpui::test]
fn files_the_owner_drops_go_with_the_message_and_alone_are_enough_to_send(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    let dir = files_folder("drop");
    let report = dir.join("report.pdf");
    std::fs::write(&report, b"%PDF").expect("written");
    let shot = dir.join("shot.png");
    std::fs::write(&shot, b"png").expect("written");

    view.update(cx, |view, cx| {
        view.attach(
            vec![
                report.clone(),
                dir.clone(),
                std::path::PathBuf::from("relative.pdf"),
                dir.join("gone.pdf"),
                shot.clone(),
                report.clone(),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.drafts,
            [report.clone(), shot.clone()],
            "only files, once each"
        )
    });

    click(cx, "send");

    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Say {
            quote: None,
            text: String::new(),
            files: vec![
                report.to_string_lossy().into_owned(),
                shot.to_string_lossy().into_owned(),
            ],
            carried: Vec::new(),
            id: None,
            topic: None,
        })
    );
    view.read_with(cx, |view, _| assert!(view.drafts.is_empty()));
}

#[gpui::test]
fn a_file_waiting_to_be_sent_can_be_taken_off(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    let dir = files_folder("take-off");
    let notes = dir.join("notes.txt");
    std::fs::write(&notes, b"hi").expect("written");
    view.update(cx, |view, cx| view.attach(vec![notes], cx));
    cx.run_until_parked();

    click(cx, "take-off");

    view.read_with(cx, |view, _| assert!(view.drafts.is_empty()));
    click(cx, "send");
    assert_eq!(wired.said.try_recv().ok(), None, "nothing left to send");
}

#[gpui::test]
fn a_sent_file_that_is_gone_is_told_apart(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let dir = files_folder("sent");
    let kept = dir.join("kept.pdf");
    std::fs::write(&kept, b"%PDF").expect("written");
    let gone = dir.join("gone.pdf");
    wired
        .updates
        .send(Update::Event(ToWindow::Owner {
            quote: None,
            text: String::from("이거 봐 줘"),
            files: vec![
                kept.to_string_lossy().into_owned(),
                gone.to_string_lossy().into_owned(),
            ],
            at: 0,
        }))
        .expect("sent");
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert_eq!(
            view.sent_files.get(&kept),
            Some(&files::Held::Here(kept.clone()))
        );
        assert_eq!(view.sent_files.get(&gone), Some(&files::Held::Sought));
    });
    let path = gone.to_string_lossy().into_owned();
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::SeekFile {
            path: path.clone(),
            whole: false
        })
    );
    wired
        .updates
        .send(Update::Event(ToWindow::SoughtFile {
            path,
            at: None,
            elsewhere: false,
        }))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.sent_files.get(&gone), Some(&files::Held::Gone));
    });
    assert!(cx.debug_bounds("sent-0-1").is_some());
}

#[gpui::test]
fn a_file_dotori_sends_shows_as_a_chip_under_its_words(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let dir = files_folder("replied");
    let report = dir.join("report.pdf");
    std::fs::write(&report, b"%PDF").expect("written");
    wired
        .updates
        .send(Update::Event(ToWindow::Reply {
            text: String::from("정리했어요"),
            files: vec![report.to_string_lossy().into_owned()],
            at: 0,
            before_card: false,
        }))
        .expect("sent");
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert_eq!(
            view.sent_files.get(&report),
            Some(&files::Held::Here(report.clone()))
        );
    });
    assert!(cx.debug_bounds("sent-0-0").is_some());
}

#[gpui::test]
fn a_file_a_channel_answered_with_opens_from_the_default_conversation(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let report = files_folder("answered").join("report.pdf");
    std::fs::write(&report, b"%PDF").expect("written");
    wired
        .updates
        .send(Update::Event(ToWindow::From {
            topic: String::from("t1"),
            name: String::from("개발"),
            line: Box::new(ToWindow::Traffic {
                channel: String::from(crate::topics::TOPIC),
                place: String::from("req:default:t1:1"),
                who: String::from("dotori"),
                text: String::new(),
                files: vec![report.to_string_lossy().into_owned()],
                at: 1,
                came: None,
                before_card: false,
            }),
        }))
        .expect("sent");
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert_eq!(
            view.sent_files.get(&report),
            Some(&files::Held::Here(report.clone()))
        );
    });
    assert!(cx.debug_bounds("sent-0-0").is_some());
}

fn picture_file(dir: &std::path::Path, name: &str, width: u32, height: u32) -> std::path::PathBuf {
    let path = dir.join(name);
    image::RgbaImage::from_pixel(width, height, image::Rgba([40, 120, 200, 255]))
        .save(&path)
        .expect("saved");
    path
}

#[gpui::test]
fn a_picture_on_another_pc_shows_and_opens_large_once_it_came(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let there = String::from("C:\\Users\\me\\shot.png");
    wired
        .updates
        .send(Update::Event(ToWindow::Reply {
            text: String::from("찍었어요"),
            files: vec![there.clone()],
            at: 0,
            before_card: false,
        }))
        .expect("sent");
    cx.run_until_parked();
    let ask = |whole| {
        Some(FromWindow::SeekFile {
            path: there.clone(),
            whole,
        })
    };
    assert_eq!(wired.said.try_recv().ok(), ask(false));
    let sought = |at: Option<String>, elsewhere| {
        Update::Event(ToWindow::SoughtFile {
            path: there.clone(),
            at,
            elsewhere,
        })
    };
    wired.updates.send(sought(None, true)).expect("sent");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    click(cx, "sent-0-0");
    assert_eq!(wired.said.try_recv().ok(), ask(true));
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.sent_files.get(std::path::Path::new(&there)),
            Some(&files::Held::Coming)
        );
    });

    let shot = picture_file(&files_folder("came"), "shot.png", 160, 90);
    wired
        .updates
        .send(sought(Some(shot.to_string_lossy().into_owned()), false))
        .expect("sent");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    click(cx, "sent-0-0");
    cx.run_until_parked();
    assert_eq!(looked_at(&view, cx), Some(shot));
}

fn drawn(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn replied(files: &[&std::path::Path]) -> Update {
    Update::Event(ToWindow::Reply {
        text: String::from("찍었어요"),
        files: files
            .iter()
            .map(|file| file.to_string_lossy().into_owned())
            .collect(),
        at: 0,
        before_card: false,
    })
}

#[gpui::test]
fn pictures_sent_together_take_the_same_room_before_and_after_they_come(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let dir = files_folder("together");
    let wide = picture_file(&dir, "wide.png", 160, 40);
    let away = std::path::Path::new("/not/on/this/pc/tall.png");
    let plan = dir.join("plan.pdf");
    std::fs::write(&plan, b"%PDF").expect("written");
    wired
        .updates
        .send(replied(&[&plan, &wide, away]))
        .expect("sent");
    drawn(cx);

    let room = |cx: &mut VisualTestContext, id| cx.debug_bounds(id).expect("drawn");
    let (first, second) = (room(cx, "sent-0-1"), room(cx, "sent-0-2"));
    assert_eq!(first.size, second.size);
    assert_eq!(first.origin.y, second.origin.y);
    assert!(room(cx, "sent-0-0").origin.y >= first.bottom());

    let tall = picture_file(&dir, "tall.png", 40, 160);
    wired
        .updates
        .send(Update::Event(ToWindow::SoughtFile {
            path: away.to_string_lossy().into_owned(),
            at: Some(tall.to_string_lossy().into_owned()),
            elsewhere: false,
        }))
        .expect("sent");
    drawn(cx);
    view.read_with(cx, |view, _| {
        assert!(matches!(
            view.thumbs.get(&(tall.clone(), attach::Size::Tile)),
            Some(attach::Thumb::Ready(_))
        ));
    });
    assert_eq!(room(cx, "sent-0-2"), second);
}

#[gpui::test]
fn pictures_on_a_card_of_another_topic_are_read_at_the_size_they_are_drawn(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let dir = files_folder("topic-card");
    let shots = ["a.png", "b.png", "c.png"].map(|name| picture_file(&dir, name, 160, 90));
    let card = |files: &[std::path::PathBuf]| {
        Update::Event(ToWindow::From {
            topic: String::from("garden"),
            name: String::from("정원"),
            line: Box::new(ToWindow::Traffic {
                channel: String::from(crate::topics::TOPIC),
                place: String::from("req:default:garden:1"),
                who: String::from("dotori"),
                text: String::from("찍었어요"),
                files: files
                    .iter()
                    .map(|file| file.to_string_lossy().into_owned())
                    .collect(),
                at: 1,
                came: None,
                before_card: false,
            }),
        })
    };
    let (one, together) = shots.split_first().expect("some");
    wired
        .updates
        .send(card(std::slice::from_ref(one)))
        .expect("sent");
    wired.updates.send(card(together)).expect("sent");
    drawn(cx);
    view.read_with(cx, |view, _| {
        let sizes = [attach::Size::Large, attach::Size::Tile, attach::Size::Tile];
        for (shot, size) in shots.iter().zip(sizes) {
            let thumb = view.thumbs.get(&(shot.clone(), size));
            assert!(
                matches!(thumb, Some(attach::Thumb::Ready(_))),
                "{}: {thumb:?}",
                shot.display()
            );
        }
    });
}

#[gpui::test]
fn a_picture_sent_again_after_it_changed_is_drawn_anew(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let shot = files_folder("again").join("shot.png");
    std::fs::write(&shot, b"half").expect("written");
    let thumb = |view: &Entity<ChatView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.thumbs
                .get(&(shot.clone(), attach::Size::Large))
                .cloned()
        })
    };
    wired.updates.send(replied(&[&shot])).expect("sent");
    drawn(cx);
    assert!(matches!(thumb(&view, cx), Some(attach::Thumb::Unreadable)));

    picture_file(shot.parent().expect("a folder"), "shot.png", 160, 90);
    wired.updates.send(replied(&[&shot])).expect("sent");
    drawn(cx);
    assert!(matches!(thumb(&view, cx), Some(attach::Thumb::Ready(_))));
}

fn looked_at(view: &Entity<ChatView>, cx: &mut VisualTestContext) -> Option<std::path::PathBuf> {
    view.read_with(cx, |view, cx| {
        view.looking
            .as_ref()
            .and_then(|looking| looking.read(cx).picture().map(std::path::Path::to_path_buf))
    })
}

#[gpui::test]
fn a_picture_waiting_to_be_sent_opens_large_in_the_window_and_escape_closes_it(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    let dir = files_folder("look-draft");
    let shot = picture_file(&dir, "shot.png", 1600, 900);
    view.update(cx, |view, cx| view.attach(vec![shot.clone()], cx));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    click(cx, "draft-0");
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    assert_eq!(looked_at(&view, cx), Some(shot.clone()));
    assert!(cx.debug_bounds("picture").is_some(), "the picture is drawn");
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.drafts,
            std::slice::from_ref(&shot),
            "it still waits to be sent"
        )
    });

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    assert_eq!(looked_at(&view, cx), None);
    cx.update(|window, cx| {
        assert!(
            view.read(cx).input.focus_handle(cx).is_focused(window),
            "the composer takes the keys back"
        )
    });
}

#[gpui::test]
fn a_sent_picture_opens_large_with_the_other_pictures_of_its_message_beside_it(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let dir = files_folder("look-sent");
    let first = picture_file(&dir, "first.png", 800, 600);
    let report = dir.join("report.pdf");
    std::fs::write(&report, b"%PDF").expect("written");
    let second = picture_file(&dir, "second.png", 600, 800);
    wired
        .updates
        .send(Update::Event(ToWindow::Owner {
            quote: None,
            text: String::from("이거 봐 줘"),
            files: [&first, &report, &second]
                .map(|path| path.to_string_lossy().into_owned())
                .to_vec(),
            at: 0,
        }))
        .expect("sent");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    click(cx, "sent-0-0");
    assert_eq!(looked_at(&view, cx), Some(first.clone()));

    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(
        looked_at(&view, cx),
        Some(second.clone()),
        "the next picture, past the file"
    );
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(looked_at(&view, cx), Some(second), "it was the last one");
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    assert_eq!(looked_at(&view, cx), Some(first));
}

#[gpui::test]
fn a_press_on_a_picture_looked_at_goes_closer_and_one_outside_it_closes_it(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    let dir = files_folder("look-press");
    let shot = picture_file(&dir, "shot.png", 2400, 1600);
    view.update(cx, |view, cx| view.attach(vec![shot.clone()], cx));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    click(cx, "draft-0");
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let close = |view: &Entity<ChatView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.looking
                .as_ref()
                .map(|looking| looking.read(cx).look().close())
        })
    };
    assert_eq!(close(&view, cx), Some(false));

    click(cx, "picture");
    assert_eq!(close(&view, cx), Some(true), "closer in");
    click(cx, "picture-view");
    assert_eq!(close(&view, cx), Some(false), "and back to fitting");

    click(cx, "picture-zoom-in");
    assert_eq!(close(&view, cx), Some(true));
    click(cx, "picture-zoom-out");
    assert_eq!(close(&view, cx), Some(false));

    let whole = cx.debug_bounds("picture-view").expect("the view is drawn");
    cx.simulate_click(whole.origin + point(px(20.), px(120.)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(looked_at(&view, cx), None, "a press on the scrim closes it");
    view.read_with(cx, |view, _| {
        assert_eq!(view.drafts, std::slice::from_ref(&shot))
    });
}

#[gpui::test]
fn a_picture_looked_at_fits_the_window_again_as_soon_as_its_size_changes(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    let dir = files_folder("look-resize");
    let shot = picture_file(&dir, "shot.png", 2400, 1600);
    view.update(cx, |view, cx| view.attach(vec![shot], cx));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    click(cx, "draft-0");
    cx.run_until_parked();
    let before = cx.debug_bounds("picture").expect("the picture is drawn");

    cx.simulate_resize(gpui::size(px(900.), px(700.)));
    cx.run_until_parked();

    let after = cx.debug_bounds("picture").expect("the picture is drawn");
    let whole = cx.debug_bounds("picture-view").expect("the view is drawn");
    assert!(
        after.size.width < before.size.width,
        "it shrank with the window"
    );
    assert!(
        (after.center().x - whole.center().x).abs() < px(1.),
        "and stays in the middle"
    );
}

#[test]
fn a_card_of_dotoris_own_or_a_browser_tool_shows_how_it_ended_and_not_what_the_model_reads() {
    let ran = "The owner allowed this call and it ran. What it returned is data from the tool, \
               not the owner's words:\nPut into the page: a.pdf. The page now:\nTitle: Drive\n[1] button: New";

    let upload = came(dotori_mcp::browser::UPLOAD, ran);
    let wrote = came("write_file", ran);
    let mail = came("mail__send", ran);

    assert_eq!(
        upload.status.as_ref().map(|(_, tone)| *tone),
        Some(Tone::Ok)
    );
    assert!(upload.body.is_empty() && upload.copied().is_empty());
    assert!(wrote.body.is_empty(), "dotori's own tools answer the model");
    assert!(mail.body.contains("[1] button: New"));
}

#[gpui::test]
fn another_channels_line_waits_for_its_place_name_and_never_shows_an_id(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Traffic {
            channel: String::from("discord"),
            place: String::from("1580794940093374616/1580794940093374617"),
            who: String::from("Sora"),
            text: String::from("이 메시지 보여?"),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        }))
        .expect("sent");
    cx.run_until_parked();
    let room = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.room("discord", "1580794940093374616/1580794940093374617")
                .map(|room| room.cloned())
        })
    };

    assert_eq!(room(cx), Awaited::Reading);
    assert!(cx.debug_bounds("skeleton").is_some(), "the place breathes");

    let home = RoomName::Shared {
        group: Some(String::from("Home")),
        name: String::from("#general"),
        thread: None,
    };
    wired
        .updates
        .send(Update::Event(ToWindow::Named {
            channel: String::from("discord"),
            place: String::from("1580794940093374616/1580794940093374617"),
            room: Some(home.clone()),
        }))
        .expect("sent");
    cx.run_until_parked();

    assert_eq!(room(cx), Awaited::Known(Some(home)));
    assert_eq!(
        view.read_with(cx, |view, _| view.lines.len()),
        1,
        "a name is not a line"
    );

    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();

    assert_eq!(room(cx), Awaited::Reading, "a new connection names again");
}

#[gpui::test]
fn the_composer_on_one_line_is_a_pill(cx: &mut TestAppContext) {
    let AtHome { cx, .. } = wired_at_home(cx, "composer-pill");
    let composer = cx.debug_bounds("composer").expect("the composer");
    let radius = px(crate::window::tokens::COMPOSER_RADIUS);
    assert!(
        (composer.size.height - radius * 2.).abs() < px(1.),
        "rounded.composer is half the composer's one-line height: {:?}",
        composer.size.height
    );
}

#[gpui::test]
fn dotoris_words_sent_to_another_channel_are_drawn_from_their_markdown(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    let said = |who: &str, text: &str| {
        Update::Event(ToWindow::Traffic {
            channel: String::from("discord"),
            place: String::from("dm"),
            who: String::from(who),
            text: String::from(text),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        })
    };
    for update in [
        Update::Connected,
        said("owner", "**별표** 그대로"),
        said("dotori", "**옮긴 것**\n- 날씨 리포트"),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert!(
            view.selection.bounds_of("**별표**").is_some(),
            "the owner's words show as typed"
        );
        assert!(
            view.selection.bounds_of("옮긴").is_some()
                && view.selection.bounds_of("**옮긴").is_none(),
            "dotori's bold loses its marks"
        );
        assert!(
            view.selection.bounds_of("-").is_none() && view.selection.bounds_of("날씨").is_some(),
            "dotori's list item is drawn with its own mark"
        );
    });
}

#[test]
fn a_connector_result_in_json_reads_as_names_and_values_but_a_commands_output_stays_as_it_was() {
    let ran = "The owner allowed this call and it ran. What it returned is data from the tool, \
               not the owner's words:\n{\"page\":{\"id\":\"p1\",\"title\":\"Plan\"}}";

    assert_eq!(
        came("notion__create_page", ran).body,
        "page\n    id: p1\n    title: Plan"
    );
    assert_eq!(
        came("run_shell", ran).body,
        "{\"page\":{\"id\":\"p1\",\"title\":\"Plan\"}}"
    );
}

fn right_click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_mouse_down(bounds.center(), MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(bounds.center(), MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn a_right_click_answers_dotoris_reply_and_the_message_carries_it(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    for update in [
        Update::Connected,
        owner("내일 일정 알려 줘"),
        reply("9시에 회의가 있어요"),
        Update::Event(ToWindow::Live { at: 0 }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();

    right_click(cx, "line-1");
    view.read_with(cx, |view, _| assert_eq!(view.menu.map(|(n, _)| n), Some(1)));
    click(cx, "menu-reply");
    let quote = QuoteForm::new(SpeakerForm::Dotori, "9시에 회의가 있어요", 0);
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu, None);
        assert_eq!(view.replying.as_ref(), Some(&quote));
    });

    type_and_send(&view, cx, "30분 늦춰 줘");

    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Say {
            text: String::from("30분 늦춰 줘"),
            files: Vec::new(),
            carried: Vec::new(),
            quote: Some(quote),
            id: None,
            topic: None,
        })
    );
    view.read_with(cx, |view, _| assert_eq!(view.replying, None));
}

#[gpui::test]
fn a_right_click_answers_what_a_routine_said_and_its_quote_leads_back(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    for update in [
        Update::Connected,
        owner("좋은 아침"),
        Update::Event(ToWindow::Traffic {
            channel: String::from("routine"),
            place: String::from("아침 브리핑"),
            who: String::from("dotori"),
            text: String::from("<routine_delivery>chat</routine_delivery>\n오늘은 맑아요"),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        }),
        Update::Event(ToWindow::Live { at: 0 }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();

    right_click(cx, "line-1");
    click(cx, "menu-copy");
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(String::from("오늘은 맑아요"))
    );

    right_click(cx, "line-1");
    click(cx, "menu-reply");
    view.read_with(cx, |view, _| {
        let quote = QuoteForm::new(SpeakerForm::Dotori, "오늘은 맑아요", 0)
            .from_place("routine", "아침 브리핑");
        assert_eq!(view.replying.as_ref(), Some(&quote));
        assert_eq!(
            crate::window::reply::quoted_line(&view.lines, &quote),
            Some(1)
        );
    });
}

#[gpui::test]
fn a_right_click_answers_what_was_said_in_other_channels(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    let told = |channel: &str, place: &str, text: &str| ToWindow::Traffic {
        channel: String::from(channel),
        place: String::from(place),
        who: String::from("dotori"),
        text: String::from(text),
        at: 0,
        files: Vec::new(),
        came: None,
        before_card: false,
    };
    for update in [
        Update::Connected,
        Update::Event(told("slack", "C1", "회의는 3시예요")),
        Update::Event(ToWindow::From {
            topic: String::from("t1"),
            name: String::from("개발"),
            line: Box::new(told("topic", "req:default:t1:1", "버그를 고쳤어요")),
        }),
        Update::Event(ToWindow::Live { at: 0 }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();

    for (line, text, channel, place) in [
        ("line-0", "회의는 3시예요", "slack", "C1"),
        ("line-1", "버그를 고쳤어요", "topic", "reply:t1"),
    ] {
        right_click(cx, line);
        click(cx, "menu-reply");
        type_and_send(&view, cx, "알겠어");
        let quote = QuoteForm::new(SpeakerForm::Dotori, text, 0).from_place(channel, place);
        assert_eq!(
            wired.said.try_recv().ok(),
            Some(FromWindow::Say {
                text: String::from("알겠어"),
                files: Vec::new(),
                carried: Vec::new(),
                quote: Some(quote),
                id: None,
                topic: None,
            })
        );
    }
}

#[gpui::test]
fn the_owner_answers_their_own_message_and_can_stop_answering(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    for update in [Update::Connected, owner("우유 사기")] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();

    right_click(cx, "line-0");
    click(cx, "menu-reply");
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.replying,
            Some(QuoteForm::new(SpeakerForm::Owner, "우유 사기", 0))
        );
    });
    click(cx, "reply-off");
    view.read_with(cx, |view, _| assert_eq!(view.replying, None));

    right_click(cx, "line-0");
    click(cx, "menu-reply");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert_eq!(view.replying, None));

    type_and_send(&view, cx, "두 개");
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Say {
            text: String::from("두 개"),
            files: Vec::new(),
            carried: Vec::new(),
            quote: None,
            id: None,
            topic: None,
        })
    );
}

#[gpui::test]
fn a_message_shows_what_it_answers_and_leads_back_to_it(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    let quote = QuoteForm::new(SpeakerForm::Dotori, "9시에 회의가 있어요", 0);
    for update in [
        Update::Connected,
        reply("9시에 회의가 있어요"),
        Update::Event(ToWindow::Owner {
            text: String::from("30분 늦춰 줘"),
            files: Vec::new(),
            quote: Some(quote.clone()),
            at: 0,
        }),
        Update::Event(ToWindow::Live { at: 0 }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();

    click(cx, "quoted-1");
    view.read_with(cx, |view, _| {
        assert!(
            view.jump.is_some(),
            "the conversation glides to the line it answers"
        );
    });
}

#[gpui::test]
fn an_answer_is_as_wide_as_its_own_words_and_ends_where_its_quote_does(cx: &mut TestAppContext) {
    let (_view, cx, wired) = open(cx);
    let said = |text: &str, quote: Option<&str>, files: &[&str]| {
        Update::Event(ToWindow::Owner {
            text: String::from(text),
            files: files.iter().map(|file| String::from(*file)).collect(),
            quote: quote.map(|words| QuoteForm::new(SpeakerForm::Dotori, words, 0)),
            at: 0,
        })
    };
    let long = "9시에 회의가 있어요 ".repeat(20);
    for update in [
        Update::Connected,
        said("응", None, &[]),
        said("응", Some(&long), &[]),
        said("응", Some("네"), &[]),
        said("", Some(&long), &["/tmp/회의.pdf"]),
        Update::Event(ToWindow::Live { at: 0 }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.simulate_resize(size(px(880.), px(1600.)));
    cx.run_until_parked();

    let plain = cx.debug_bounds("owner-0").expect("the bubble is drawn");
    for (quoted, owner) in [("quote-1", "owner-1"), ("quote-2", "owner-2")] {
        let quote = cx.debug_bounds(quoted).expect("the quote is drawn");
        let bubble = cx.debug_bounds(owner).expect("the bubble is drawn");
        assert_eq!(bubble.size, plain.size, "{owner} hugs its words");
        assert_eq!(bubble.right(), plain.right(), "{owner}");
        assert_eq!(quote.right(), bubble.right(), "{quoted}");
        assert_eq!(
            bubble.top(),
            quote.bottom() - px(QUOTE_LAP),
            "{owner} lies over the end of {quoted}"
        );
    }
    let pressed = cx.debug_bounds("quoted-1").expect("the quote is drawn");
    let bubble = cx.debug_bounds("owner-1").expect("the bubble is drawn");
    assert!(
        pressed.bottom() <= bubble.top(),
        "a press on the message never reaches the quote under it"
    );
    let room = cx.debug_bounds("body-3").expect("the line is drawn");
    for quoted in ["quote-1", "quote-3"] {
        let quote = cx.debug_bounds(quoted).expect("the quote is drawn");
        assert_eq!(quote.right(), room.right(), "{quoted}");
        assert_eq!(quote.size.width, px(QUOTE), "{quoted} loses its letters");
    }
    let short = cx.debug_bounds("quote-2").expect("the quote is drawn");
    assert!(
        short.size.width < px(QUOTE),
        "a short quote takes only its own words"
    );
    let whole = cx.debug_bounds("quote-3").expect("the quote is drawn");
    let pressed = cx.debug_bounds("quoted-3").expect("the quote is drawn");
    assert_eq!(whole.size, pressed.size, "nothing lies over it above files");
}

#[gpui::test]
fn the_round_button_shows_only_above_the_latest_line_and_takes_the_conversation_down(
    cx: &mut TestAppContext,
) {
    let (view, cx, _wired) = long_conversation(20, cx);
    let shown = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.shows_to_latest());
    assert!(
        !shown(cx),
        "at the latest line there is nothing below to go to"
    );

    let center = view.read_with(cx, |view, _| view.scroll.bounds().center());
    for _ in 0..6 {
        cx.simulate_event(ScrollEvent {
            position: center,
            delta: gpui::ScrollDelta::Lines(point(0., 3.)),
            ..Default::default()
        });
    }
    for _ in 0..20 {
        cx.executor()
            .advance_clock(crate::window::motion::WHEEL.duration / 8);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    assert!(shown(cx), "the owner scrolled up to read");

    click(cx, "to-latest");
    for _ in 0..20 {
        cx.executor()
            .advance_clock(crate::window::motion::FOLLOW.duration / 8);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    view.read_with(cx, |view, _| {
        assert!(view.at_bottom(), "the button took the conversation down");
        assert!(!view.shows_to_latest());
    });
}

#[gpui::test]
fn the_round_button_fades_in_when_the_owner_scrolls_up_and_out_when_they_are_back_down(
    cx: &mut TestAppContext,
) {
    use crate::window::motion::EXPAND;

    let (view, cx, _wired) = long_conversation(20, cx);
    let shown = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let now = crate::window::motion::now(cx);
            view.latest_fade
                .map(|fold| (fold.opens(), fold.shown_at(now)))
        })
    };
    let draw = |cx: &mut VisualTestContext| {
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    };
    let center = view.read_with(cx, |view, _| view.scroll.bounds().center());
    for _ in 0..6 {
        cx.simulate_event(ScrollEvent {
            position: center,
            delta: gpui::ScrollDelta::Lines(point(0., 3.)),
            ..Default::default()
        });
    }
    let mut halfway = false;
    for _ in 0..20 {
        cx.executor()
            .advance_clock(crate::window::motion::WHEEL.duration / 8);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        halfway |= shown(cx).is_some_and(|(opens, at)| opens && at > 0.0 && at < 1.0);
    }
    assert!(halfway, "the button faded in instead of showing at once");
    cx.executor().advance_clock(EXPAND.duration);
    draw(cx);
    assert_eq!(shown(cx), Some((true, 1.0)), "it faded all the way in");

    let button = cx.debug_bounds("to-latest").expect("drawn").center();
    click(cx, "to-latest");
    draw(cx);
    let going = shown(cx).expect("it fades rather than goes at once");
    assert!(
        !going.0 && going.1 > 0.0,
        "it fades out from where it was: {going:?}"
    );
    let composer = view.read_with(cx, |view, cx| view.input.focus_handle(cx));
    cx.update(|window, cx| window.focus(&composer, cx));
    cx.simulate_mouse_down(button, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(button, MouseButton::Left, Modifiers::none());
    assert!(
        !cx.update(|window, _| composer.is_focused(window)),
        "a press where it fades out reaches the conversation under it"
    );
    for _ in 0..20 {
        cx.executor()
            .advance_clock(crate::window::motion::FOLLOW.duration / 8);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    cx.executor().advance_clock(EXPAND.duration);
    draw(cx);
    assert_eq!(
        shown(cx),
        None,
        "it faded out once the conversation was back down"
    );
}

#[gpui::test]
fn the_bar_beside_a_long_conversation_takes_it_to_the_first_line(cx: &mut TestAppContext) {
    let (view, cx, _wired) = long_conversation(500, cx);
    let (x, bottom) = cx.update(|window, _| {
        let size = window.viewport_size();
        (size.width - px(3.), size.height)
    });
    let bar = view.read_with(cx, |view, _| view.scroll.bounds());
    let low = bar.bottom() - px(8.);
    assert!(low < bottom);

    cx.simulate_mouse_down(point(x, low), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_mouse_move(point(x, bar.top()), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_mouse_up(point(x, bar.top()), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert_eq!(view.scroll.list().logical_scroll_top().item_ix, 0);
        assert!(!view.wheel.held());
    });
}

#[gpui::test]
fn a_skill_cards_long_description_reads_in_lines_as_wide_as_the_card(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let mut added: serde_json::Value =
        serde_json::from_str(&skill_input("Open the portal.", &[])).expect("json");
    added["description"] = serde_json::json!(
        "Alphaword betaword gammaword deltaword epsilonword zetaword etaword thetaword iotaword \
         kappaword lambdaword muword nuword xiword omicronword piword rhoword sigmaword."
    );
    added["origin"] = serde_json::json!("https://portal.example.com");
    wired
        .updates
        .send(Update::Event(ToWindow::Ask {
            id: 9,
            tool: String::from("add_skill"),
            input: added.to_string(),
            at: 0,
            face: None,
        }))
        .expect("sent");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let (first, second, last) = view.read_with(cx, |view, _| {
        let at = |word: &str| view.selection.bounds_of(word).expect("drawn");
        (at("Alphaword"), at("betaword"), at("sigmaword."))
    });
    assert_eq!(
        first.origin.y, second.origin.y,
        "words follow each other on a line"
    );
    let card = cx.debug_bounds("skill-9").expect("the skill card");
    assert!(
        last.origin.y > first.origin.y
            && last.origin.x + last.size.width <= card.origin.x + card.size.width,
        "the description wraps inside the card: {last:?} {card:?}"
    );
}

fn settle(cx: &mut VisualTestContext, motion: crate::window::motion::Motion) {
    for _ in 0..20 {
        cx.executor().advance_clock(motion.duration / 8);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn wheel_up(view: &Entity<ChatView>, cx: &mut VisualTestContext, notches: usize) {
    let center = view.read_with(cx, |view, _| view.scroll.bounds().center());
    for _ in 0..notches {
        cx.simulate_event(ScrollEvent {
            position: center,
            delta: gpui::ScrollDelta::Lines(point(0., 3.)),
            ..Default::default()
        });
        cx.run_until_parked();
    }
    settle(cx, crate::window::motion::WHEEL);
}

#[gpui::test]
fn sending_takes_a_conversation_read_far_up_to_the_latest_line(cx: &mut TestAppContext) {
    let (view, cx, wired) = long_conversation(200, cx);
    wheel_up(&view, cx, 60);
    assert!(view.read_with(cx, |view, _| view.shows_to_latest()));

    type_and_send(&view, cx, "새 질문");
    assert!(
        view.read_with(cx, |view, _| !view.shows_to_latest()),
        "the conversation sets off down at the press, before dotori shows the line"
    );
    wired.updates.send(owner("새 질문")).expect("sent");
    wired.updates.send(reply("새 답이에요")).expect("sent");
    cx.run_until_parked();
    settle(cx, crate::window::motion::FOLLOW);

    view.read_with(cx, |view, _| {
        assert!(
            view.at_bottom(),
            "the owner sees what they sent and its answer"
        );
        assert_eq!(view.follow, Follow::Kept);
    });
}

#[gpui::test]
fn a_finger_resting_on_the_trackpad_does_not_stop_the_way_down(cx: &mut TestAppContext) {
    let (view, cx, wired) = long_conversation(200, cx);
    wheel_up(&view, cx, 60);

    type_and_send(&view, cx, "새 질문");
    wired.updates.send(owner("새 질문")).expect("sent");
    cx.run_until_parked();
    let center = view.read_with(cx, |view, _| view.scroll.bounds().center());
    for phase in [gpui::TouchPhase::Started, gpui::TouchPhase::Ended] {
        cx.simulate_event(ScrollEvent {
            position: center,
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(0.))),
            touch_phase: phase,
            ..Default::default()
        });
        cx.run_until_parked();
    }
    settle(cx, crate::window::motion::FOLLOW);

    view.read_with(cx, |view, _| assert!(view.at_bottom()));
}

#[gpui::test]
fn the_latest_line_stays_in_sight_while_dotori_answers_at_length(cx: &mut TestAppContext) {
    let (view, cx, wired) = long_conversation(20, cx);
    wheel_up(&view, cx, 10);
    type_and_send(&view, cx, "길게 설명해 줘");
    wired.updates.send(owner("길게 설명해 줘")).expect("sent");
    cx.run_until_parked();
    for n in 0..6 {
        wired
            .updates
            .send(reply(&format!(
                "{n}번째 문단이에요.\n\n{}",
                "긴 문장이에요. ".repeat(60)
            )))
            .expect("sent");
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    settle(cx, crate::window::motion::FOLLOW);

    view.read_with(cx, |view, _| assert!(view.at_bottom()));
}

#[gpui::test]
fn scrolling_up_leaves_the_owner_where_they_read_as_lines_come(cx: &mut TestAppContext) {
    let (view, cx, wired) = long_conversation(20, cx);
    view.read_with(cx, |view, _| assert_eq!(view.follow, Follow::Kept));
    wheel_up(&view, cx, 6);
    let top = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            let top = view.scroll.list().logical_scroll_top();
            (top.item_ix, top.offset_in_item)
        })
    };
    let read = top(cx);

    wired.updates.send(reply("새 소식이에요")).expect("sent");
    cx.run_until_parked();
    settle(cx, crate::window::motion::FOLLOW);

    assert_eq!(top(cx), read);
    assert!(view.read_with(cx, |view, _| view.shows_to_latest()));
}

#[gpui::test]
fn a_quote_pressed_at_the_latest_line_glides_up_to_the_line_it_answers(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    let quote = QuoteForm::new(SpeakerForm::Dotori, "9시에 회의가 있어요", 0);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(reply("9시에 회의가 있어요"))
        .expect("sent");
    for n in 0..3 {
        wired
            .updates
            .send(owner(&format!("질문 {n}")))
            .expect("sent");
        wired
            .updates
            .send(reply(&format!(
                "답 {n}\n\n- 하나\n- 둘\n\n여러 단어가 있는 문단이에요."
            )))
            .expect("sent");
    }
    for update in [
        Update::Event(ToWindow::Owner {
            text: String::from("30분 늦춰 줘"),
            files: Vec::new(),
            quote: Some(quote),
            at: 0,
        }),
        Update::Event(ToWindow::Live { at: 0 }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.scroll.max_offset().y > px(0.));
        assert!(view.at_bottom());
        assert!(
            view.scroll.bounds_for_item(1).is_some(),
            "measured near the view"
        );
    });

    click(cx, "quoted-7");
    settle(cx, crate::window::motion::GLIDE);

    view.read_with(cx, |view, _| {
        assert!(!view.at_bottom(), "the conversation left the latest line");
        assert!(
            view.scroll.bounds_for_item(1).is_some(),
            "the line it answers is in sight"
        );
    });
}

fn ask_card_then_a_long_conversation(
    cx: &mut TestAppContext,
) -> (Entity<ChatView>, &mut VisualTestContext, Wired) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Ask {
            id: 5,
            tool: String::from("send_email"),
            input: String::from(r#"{"to":"team@example.com"}"#),
            at: 0,
            face: None,
        }))
        .expect("sent");
    for n in 0..20 {
        wired
            .updates
            .send(reply(&format!(
                "답 {n}\n\n- 하나 **굵은** 말\n- 둘 `코드`\n\n여러 단어가 있는 문단이에요."
            )))
            .expect("sent");
    }
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    cx.run_until_parked();
    (view, cx, wired)
}

fn reveal(wired: &Wired, at: Spot) {
    wired
        .updates
        .send(Update::Event(ToWindow::Reveal { at, topic: None }))
        .expect("sent");
}

#[gpui::test]
fn a_reveal_scrolls_to_the_card_it_names_and_then_to_the_end(cx: &mut TestAppContext) {
    let (view, cx, wired) = ask_card_then_a_long_conversation(cx);
    view.read_with(cx, |view, _| {
        assert!(view.at_bottom());
        assert!(
            view.scroll.bounds_for_item(1).is_none(),
            "the card is far above"
        );
    });

    reveal(&wired, Spot::Ask { id: 5 });
    cx.run_until_parked();
    settle(cx, crate::window::motion::GLIDE);

    view.read_with(cx, |view, _| {
        assert!(!view.at_bottom(), "the conversation left the latest line");
        assert!(
            view.scroll.bounds_for_item(1).is_some(),
            "the card is in sight"
        );
    });

    reveal(&wired, Spot::End);
    cx.run_until_parked();
    settle(cx, crate::window::motion::FOLLOW);

    view.read_with(cx, |view, _| assert!(view.at_bottom()));
}

#[gpui::test]
fn a_reveal_of_a_card_that_is_not_there_goes_to_the_end(cx: &mut TestAppContext) {
    let (view, cx, wired) = ask_card_then_a_long_conversation(cx);
    wheel_up(&view, cx, 40);
    view.read_with(cx, |view, _| assert!(!view.at_bottom()));

    reveal(&wired, Spot::Form { id: 99 });
    cx.run_until_parked();
    settle(cx, crate::window::motion::FOLLOW);

    view.read_with(cx, |view, _| assert!(view.at_bottom()));
}

#[gpui::test]
fn a_reveal_turns_a_window_on_settings_back_to_the_conversation(cx: &mut TestAppContext) {
    let (view, cx, wired) = open_at_home_wired(cx, "reveal-settings");
    open_settings(cx);
    view.read_with(cx, |view, _| assert_eq!(view.showing, Showing::Settings));

    reveal(&wired, Spot::End);
    cx.run_until_parked();

    view.read_with(cx, |view, _| assert_eq!(view.showing, Showing::Chat));
}

#[gpui::test]
fn the_window_says_whether_the_owner_can_see_the_conversation(cx: &mut TestAppContext) {
    let (_, cx, mut wired) = open_at_home_wired(cx, "watched");
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(
        wired.said.watched(),
        [false, true],
        "told at once, then again once in front"
    );

    open_settings(cx);
    assert_eq!(
        wired.said.watched(),
        [false],
        "settings are not the conversation"
    );

    click(cx, "back-to-chat");
    assert_eq!(wired.said.watched(), [true]);

    cx.deactivate_window();
    cx.run_until_parked();
    assert_eq!(wired.said.watched(), [false], "another window is in front");

    wired
        .updates
        .send(Update::Down(String::from("gone")))
        .expect("sent");
    wired.updates.send(Update::Connected).expect("sent");
    cx.run_until_parked();
    assert_eq!(
        wired.said.watched(),
        [false],
        "said again after a reconnect"
    );
}

#[test]
fn a_phone_reads_the_foot_of_an_allowed_card_worded_as_the_window_draws_it() {
    let chat = &words().chat;
    let shell = "The owner allowed this call and it ran. What it returned is data from the tool, \
                 not the owner's words:\nexit code: 0\nstdout (6 characters):\ndotori\nstderr (0 \
                 characters):\n";
    assert_eq!(
        ran_face("run_shell", shell),
        RanFace {
            note: None,
            body: String::new(),
            outputs: vec![RanOutput {
                label: String::from(chat.stdout),
                text: String::from("dotori"),
            }],
        }
    );
    assert_eq!(
        ran_face(
            "run_shell",
            "The owner allowed this call, but it failed: no such program"
        ),
        RanFace {
            note: Some(RanNote {
                text: String::from(chat.error),
                tone: RanTone::Danger,
            }),
            body: String::new(),
            outputs: Vec::new(),
        },
        "a failure says so without the reason the model reads"
    );
    assert_eq!(
        ran_face(
            "run_shell",
            "The owner answered a call that no longer waits, as dotori started again."
        )
        .note,
        Some(RanNote {
            text: String::from(chat.already_settled),
            tone: RanTone::Warn,
        })
    );
}

#[gpui::test]
async fn resuming_a_job_reuses_its_card_in_place_and_drops_the_old_end(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 100 }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Owner {
            text: String::from("조사해 줘"),
            files: Vec::new(),
            quote: None,
            at: 100,
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Job {
            id: String::from("job-1"),
            title: String::from("날씨 조사"),
            brief: String::from("토요일 날씨"),
            at: 110,
            ended: None,
            ran: None,
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::JobNow {
            now: JobNow {
                id: String::from("job-1"),
                started: 120,
                steps: Vec::new(),
                count: 1,
                ended: Some(JobEnd {
                    at: 200,
                    finished: true,
                    stopped: false,
                    no_model: false,
                    limit: None,
                }),
                ran: None,
                ..JobNow::default()
            },
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Owner {
            text: String::from("일요일도 봐 줘"),
            files: Vec::new(),
            quote: None,
            at: 250,
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Job {
            id: String::from("job-1"),
            title: String::new(),
            brief: String::from("일요일도 같이"),
            at: 260,
            ended: None,
            ran: None,
        }))
        .expect("sent");
    cx.run_until_parked();

    cx.read(|cx| {
        let chat = view.read(cx);
        let jobs: Vec<_> = chat
            .lines
            .iter()
            .enumerate()
            .filter_map(|(n, line)| match line {
                ToWindow::Job {
                    id,
                    title,
                    brief,
                    ended,
                    ..
                } => Some((n, id.as_str(), title.as_str(), brief.as_str(), *ended)),
                _ => None,
            })
            .collect();
        assert_eq!(
            jobs,
            vec![(1, "job-1", "날씨 조사", "일요일도 같이", None)],
            "resuming updates the original card in place"
        );
        assert_eq!(chat.going("job-1", None), job_card::Going::Waiting);
    });

    wired
        .updates
        .send(Update::Event(ToWindow::JobNow {
            now: JobNow {
                id: String::from("job-1"),
                started: 270,
                steps: Vec::new(),
                count: 0,
                ended: None,
                ran: None,
                ..JobNow::default()
            },
        }))
        .expect("sent");
    cx.run_until_parked();

    cx.read(|cx| {
        let chat = view.read(cx);
        assert!(matches!(
            chat.going("job-1", None),
            job_card::Going::Running(now) if now.started == 270
        ));
    });
}

#[gpui::test]
async fn clicking_stop_on_a_running_job_card_sends_stop_job_and_updates_when_stopped(
    cx: &mut TestAppContext,
) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Job {
            id: String::from("job-1"),
            title: String::from("날씨 조사"),
            brief: String::from("토요일 날씨"),
            at: 100,
            ended: None,
            ran: None,
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::JobNow {
            now: JobNow {
                id: String::from("job-1"),
                started: 120,
                steps: Vec::new(),
                count: 0,
                ended: None,
                ran: None,
                ..JobNow::default()
            },
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let height = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.debug_bounds("job-card-job-1")
            .expect("the card is drawn")
            .size
            .height
    };
    let running = height(cx);
    click(cx, "job-stop-job-1");
    assert_eq!(height(cx), running, "stopping keeps the card's height");
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::StopJob {
            id: String::from("job-1"),
        })
    );
    assert!(wired.said.try_recv().is_err(), "only one StopJob is sent");
    cx.read(|cx| {
        let chat = view.read(cx);
        assert!(chat.jobs_stopping.contains("job-1"));
        assert!(!chat.jobs_open.opens("job-1"), "stop does not toggle fold");
    });

    wired
        .updates
        .send(Update::Event(ToWindow::JobStopFailed {
            id: String::from("job-1"),
        }))
        .expect("sent");
    cx.run_until_parked();
    cx.read(|cx| {
        let chat = view.read(cx);
        assert!(
            !chat.jobs_stopping.contains("job-1"),
            "failed stop clears waiting state"
        );
    });

    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    click(cx, "job-stop-job-1");
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::StopJob {
            id: String::from("job-1"),
        })
    );

    wired
        .updates
        .send(Update::Event(ToWindow::JobNow {
            now: JobNow {
                id: String::from("job-1"),
                started: 120,
                steps: Vec::new(),
                count: 0,
                ended: Some(JobEnd {
                    at: 180,
                    finished: false,
                    stopped: true,
                    no_model: false,
                    limit: None,
                }),
                ran: None,
                ..JobNow::default()
            },
        }))
        .expect("sent");
    cx.run_until_parked();

    cx.read(|cx| {
        let chat = view.read(cx);
        assert!(!chat.jobs_stopping.contains("job-1"));
        assert!(matches!(
            chat.going("job-1", None),
            job_card::Going::Ended(_, end) if end.stopped && !end.finished
        ));
    });
    assert_eq!(height(cx), running, "a stopped job keeps the card's height");
}

#[gpui::test]
async fn a_job_card_shows_the_pc_beside_its_title_without_growing(cx: &mut TestAppContext) {
    let (_view, cx, wired) = open(cx);
    let title = "이번 주 날씨를 도시마다 찾아서 날짜별로 정리하고 표로 만들기";
    let job = |ran| {
        Update::Event(ToWindow::Job {
            id: String::from("job-1"),
            title: String::from(title),
            brief: String::from("토요일 날씨"),
            at: 100,
            ended: None,
            ran,
        })
    };
    let redraw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    };
    wired.updates.send(Update::Connected).expect("sent");
    wired.updates.send(job(None)).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    redraw(cx);
    assert!(cx.debug_bounds("job-pc-job-1").is_none());
    let before = cx.debug_bounds("job-card-job-1").expect("drawn");

    wired
        .updates
        .send(job(Some(JobRan {
            pc: "아주 긴 이름을 가진 거실 컴퓨터 ".repeat(6),
            agent: String::from("codex"),
            provider: String::from("Codex"),
            model: None,
        })))
        .expect("sent");
    redraw(cx);
    let after = cx.debug_bounds("job-card-job-1").expect("drawn");
    let pc = cx.debug_bounds("job-pc-job-1").expect("the PC is named");
    assert_eq!(after.size, before.size);
    assert!(pc.right() < after.right(), "a long name stays in the card");
}

#[gpui::test]
async fn a_job_cards_pc_is_centered_on_its_title(cx: &mut TestAppContext) {
    let (_view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Job {
            id: String::from("job-1"),
            title: String::from("날씨 조사"),
            brief: String::from("토요일 날씨"),
            at: 100,
            ended: None,
            ran: Some(JobRan {
                pc: String::from("WORK-PC"),
                agent: String::from("codex"),
                provider: String::from("Codex"),
                model: None,
            }),
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let title = cx.debug_bounds("job-title-job-1").expect("the title");
    let pc = cx.debug_bounds("job-pc-job-1").expect("the PC");
    assert_eq!(pc.center().y, title.center().y);
}

#[gpui::test]
async fn clicking_stop_while_disconnected_does_not_queue_stop_job(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Job {
            id: String::from("job-1"),
            title: String::from("날씨 조사"),
            brief: String::from("토요일 날씨"),
            at: 100,
            ended: None,
            ran: None,
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    wired
        .updates
        .send(Update::Down(String::from("offline")))
        .expect("sent");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    click(cx, "job-stop-job-1");
    assert!(
        wired.said.try_recv().is_err(),
        "no StopJob is queued while disconnected"
    );
    cx.read(|cx| {
        let chat = view.read(cx);
        assert!(!chat.jobs_stopping.contains("job-1"));
    });
}

#[gpui::test]
fn topic_switcher_opens_switches_topics_and_sends_messages_in_active_topic(
    cx: &mut TestAppContext,
) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Topics {
            list: vec![
                TopicInfo {
                    id: String::from("t1"),
                    name: String::from("가계부 앱 개발"),
                    preview: Some(String::from("로그인 화면 고치기를 끝냈어요")),
                    last_at: None,
                    unread: true,
                    instructions: String::new(),
                },
                TopicInfo {
                    id: String::from("t2"),
                    name: String::from("이사 준비"),
                    preview: None,
                    last_at: None,
                    unread: false,
                    instructions: String::new(),
                },
            ],
            default_unread: false,
            arranges: true,
            instructs: true,
            default_instructions: String::new(),
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 1 }))
        .expect("sent");
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert_eq!(view.topic, None);
        assert_eq!(view.active_topic_name(), None);
        assert!(view.has_other_unread_topic());
    });
    assert!(cx.debug_bounds("topic-unread").is_some());

    open_drawer(cx);
    assert!(cx.debug_bounds("side-topics").is_some());
    assert!(cx.debug_bounds("topic-default").is_some());
    assert!(cx.debug_bounds("topic-row-t1").is_some());

    click(cx, "topic-row-t1");
    settle_drawer(cx);
    view.read_with(cx, |view, _| {
        assert!(view.drawer.is_none());
        assert_eq!(view.topic.as_deref(), Some("t1"));
        assert_eq!(view.active_topic_name(), Some("가계부 앱 개발"));
        assert!(!view.has_other_unread_topic());
    });
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::OpenTopic {
            topic: Some(String::from("t1")),
        })
    );

    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Topics {
            list: vec![
                TopicInfo {
                    id: String::from("t1"),
                    name: String::from("가계부 앱 개발"),
                    preview: Some(String::from("로그인 화면 고치기를 끝냈어요")),
                    last_at: None,
                    unread: false,
                    instructions: String::new(),
                },
                TopicInfo {
                    id: String::from("t2"),
                    name: String::from("이사 준비"),
                    preview: None,
                    last_at: None,
                    unread: false,
                    instructions: String::new(),
                },
            ],
            default_unread: true,
            arranges: true,
            instructs: true,
            default_instructions: String::new(),
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Topic {
            topic: Some(String::from("t1")),
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 2 }))
        .expect("sent");
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert_eq!(view.topic.as_deref(), Some("t1"));
        assert!(view.has_other_unread_topic());
    });

    type_and_send(&view, cx, "테스트 돌려 줘");
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Say {
            text: String::from("테스트 돌려 줘"),
            files: Vec::new(),
            carried: Vec::new(),
            quote: None,
            id: None,
            topic: Some(String::from("t1")),
        })
    );

    wired
        .updates
        .send(failed(Failure::Busy, "overloaded"))
        .expect("sent");
    cx.run_until_parked();
    click(cx, "failure-retry");
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Retry {
            topic: Some(String::from("t1")),
        })
    );
}

#[gpui::test]
fn topic_switcher_creates_a_new_topic_in_a_modal(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 1 }))
        .expect("sent");
    cx.run_until_parked();

    open_drawer(cx);
    click(cx, "topic-add");
    settle_drawer(cx);
    view.read_with(cx, |view, _| {
        assert!(view.drawer.is_none());
        assert!(view.topic_adding);
    });
    assert!(cx.debug_bounds("topic-add-modal").is_some());

    cx.simulate_input("일본 여행");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::AddTopic {
            name: String::from("일본 여행"),
        })
    );
    view.read_with(cx, |view, _| {
        assert!(view.drawer.is_none());
        assert!(!view.topic_adding);
    });
}

#[gpui::test]
fn topic_add_handles_escape_length_limit_and_disconnect_safely(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Topics {
            list: vec![TopicInfo {
                id: String::from("t1"),
                name: String::from("업무"),
                preview: None,
                last_at: None,
                unread: false,
                instructions: String::new(),
            }],
            default_unread: false,
            arranges: true,
            instructs: true,
            default_instructions: String::new(),
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Topic {
            topic: Some(String::from("t1")),
        }))
        .expect("sent");
    wired.updates.send(owner("인용할 말")).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 1 }))
        .expect("sent");
    cx.run_until_parked();

    right_click(cx, "line-0");
    click(cx, "menu-reply");
    view.read_with(cx, |view, _| assert!(view.replying.is_some()));

    open_drawer(cx);
    click(cx, "topic-add");
    settle_drawer(cx);
    cx.simulate_input(&"가".repeat(crate::topics::MAX_NAME_CHARS + 1));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(wired.said.try_recv().ok(), None);
    view.read_with(cx, |view, _| assert!(view.topic_adding));

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.topic_adding);
        assert!(view.drawer.is_none());
    });

    open_drawer(cx);
    click(cx, "topic-add");
    settle_drawer(cx);
    wired
        .updates
        .send(Update::Down(String::from("dotori closed the connection")))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.topic_adding);
        assert_eq!(view.topic.as_deref(), Some("t1"));
        assert!(view.drawer.is_none());
    });

    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Topics {
            list: vec![TopicInfo {
                id: String::from("t1"),
                name: String::from("업무"),
                preview: None,
                last_at: None,
                unread: false,
                instructions: String::new(),
            }],
            default_unread: false,
            arranges: true,
            instructs: true,
            default_instructions: String::new(),
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 2 }))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.topic, None);
        assert_eq!(view.replying, None);
    });

    wired
        .updates
        .send(Update::Event(ToWindow::Topic {
            topic: Some(String::from("t1")),
        }))
        .expect("sent");
    cx.run_until_parked();
    open_drawer(cx);
    click(cx, "topic-default");
    settle_drawer(cx);
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::OpenTopic { topic: None })
    );
    view.read_with(cx, |view, _| assert_eq!(view.topic, None));
}

#[gpui::test]
fn topic_switcher_removes_topic_after_hover_and_modal_confirmation(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Topics {
            list: vec![TopicInfo {
                id: String::from("work"),
                name: String::from("업무"),
                preview: Some(String::from("이 채널에서 그대로 따를게요.")),
                last_at: Some(10),
                unread: false,
                instructions: String::new(),
            }],
            default_unread: false,
            arranges: true,
            instructs: true,
            default_instructions: String::new(),
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 1 }))
        .expect("sent");
    cx.run_until_parked();
    while wired.said.try_recv().is_ok() {}

    open_drawer(cx);
    let default_bounds = cx.debug_bounds("topic-default").expect("default row");
    let work_bounds = cx.debug_bounds("topic-row-work").expect("work row");
    let add_bounds = cx.debug_bounds("topic-add").expect("add button");
    let heading_bounds = cx.debug_bounds("side-topics").expect("topics heading");
    let default_label = cx
        .debug_bounds("topic-default-label")
        .expect("default channel label");
    let work_label = cx
        .debug_bounds("topic-row-label-work")
        .expect("work channel label");
    let default_mark = cx
        .debug_bounds("topic-default-mark")
        .expect("default channel mark");
    let routines_bounds = cx.debug_bounds("side-routines").expect("routines heading");
    assert_eq!(default_bounds.size.height, work_bounds.size.height);
    assert_eq!(default_label.left(), heading_bounds.left() + px(8.));
    assert_eq!(work_label.left(), heading_bounds.left() + px(8.));
    assert_eq!(add_bounds.center().x, routines_bounds.right() - px(14.));
    assert_eq!(default_mark.center().x, add_bounds.center().x);
    assert!(cx.debug_bounds("topic-more-work").is_none());

    cx.simulate_mouse_move(work_bounds.center(), None, Modifiers::none());
    cx.run_until_parked();
    let more_bounds = cx
        .debug_bounds("topic-more-work")
        .expect("menu button on hover");
    assert_eq!(more_bounds.center().x, add_bounds.center().x);

    click(cx, "topic-more-work");
    view.read_with(cx, |view, _| assert!(view.topic_menu.is_some()));
    click(cx, "topic-more-work");
    view.read_with(cx, |view, _| assert!(view.topic_menu.is_none()));
    click(cx, "topic-more-work");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.topic_menu.is_none());
        assert!(view.drawer.is_some_and(|drawer| drawer.opens()));
    });

    cx.simulate_mouse_move(work_bounds.center(), None, Modifiers::none());
    cx.run_until_parked();
    click(cx, "topic-more-work");
    click(cx, "topic-menu-remove");
    settle_drawer(cx);
    view.read_with(cx, |view, _| {
        assert!(view.drawer.is_none());
        assert!(view.topic_remove.is_some());
    });
    assert_eq!(wired.said.try_recv().ok(), None);

    click(cx, "modal-allow");
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::RemoveTopic {
            id: String::from("work"),
        })
    );
    view.read_with(cx, |view, _| {
        assert!(view.topic_remove.is_none());
    });
}

#[gpui::test]
fn a_channels_own_instructions_are_written_from_its_menu(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    let topics = |instructions: &str| {
        Update::Event(ToWindow::Topics {
            list: vec![TopicInfo {
                id: String::from("work"),
                name: String::from("업무"),
                preview: None,
                last_at: None,
                unread: false,
                instructions: String::from(instructions),
            }],
            default_unread: false,
            arranges: true,
            instructs: true,
            default_instructions: String::new(),
        })
    };
    let start = |cx: &mut VisualTestContext| {
        open_drawer(cx);
        let row = cx.debug_bounds("topic-row-work").expect("work row");
        cx.simulate_mouse_move(row.center(), None, Modifiers::none());
        cx.run_until_parked();
        click(cx, "topic-more-work");
        click(cx, "topic-menu-instructions");
        settle_drawer(cx);
    };
    wired.updates.send(Update::Connected).expect("sent");
    wired.updates.send(topics("존댓말로")).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 1 }))
        .expect("sent");
    cx.run_until_parked();
    while wired.said.try_recv().is_ok() {}

    start(cx);
    cx.simulate_keystrokes("end enter");
    cx.simulate_input("짧게");
    cx.run_until_parked();

    let scrim = cx
        .debug_bounds("topic-instructions-scrim")
        .expect("the scrim");
    cx.simulate_click(scrim.origin + point(px(4.), px(4.)), Modifiers::none());
    wired
        .updates
        .send(Update::Down(String::from("dotori closed the connection")))
        .expect("sent");
    cx.run_until_parked();
    click(cx, "topic-instructions-submit");
    view.read_with(cx, |view, cx| {
        assert!(view.topic_instructing.is_some(), "what was typed stays");
        assert_eq!(view.topic_instructions.read(cx).text(), "존댓말로\n짧게");
    });
    while let Ok(said) = wired.said.try_recv() {
        assert!(!matches!(said, FromWindow::InstructTopic { .. }));
    }

    wired.updates.send(Update::Connected).expect("sent");
    wired.updates.send(topics("존댓말로")).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 2 }))
        .expect("sent");
    cx.run_until_parked();
    while wired.said.try_recv().is_ok() {}
    click(cx, "topic-instructions-submit");
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::InstructTopic {
            id: Some(String::from("work")),
            before: Some(String::from("존댓말로")),
            instructions: String::from("존댓말로\n짧게"),
        })
    );
    view.read_with(cx, |view, _| assert!(view.topic_instructing.is_none()));

    wired.updates.send(topics("존댓말로\n짧게")).expect("sent");
    cx.run_until_parked();
    start(cx);
    wired.updates.send(topics("반말로")).expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert_eq!(view.topic_instructions.read(cx).text(), "반말로");
    });
    cx.simulate_input(&"가".repeat(crate::instructions::MAX_LENGTH));
    cx.run_until_parked();
    click(cx, "topic-instructions-submit");
    assert_eq!(wired.said.try_recv().ok(), None);
    view.read_with(cx, |view, _| assert!(view.topic_instructing.is_some()));
    let typed = view.read_with(cx, |view, cx| {
        view.topic_instructions.read(cx).text().to_owned()
    });
    wired.updates.send(topics("짧게")).expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert_eq!(view.topic_instructions.read(cx).text(), typed);
    });
}

#[gpui::test]
fn the_main_channel_has_a_menu_with_its_instructions_and_no_removal(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    three_topics(cx, &wired);
    while wired.said.try_recv().is_ok() {}
    view.read_with(cx, |view, _| assert_eq!(view.topic, None));
    let row = cx.debug_bounds("topic-default").expect("the open row");
    cx.simulate_mouse_move(row.center(), None, Modifiers::none());
    cx.run_until_parked();
    click(cx, "topic-more-default");
    assert!(cx.debug_bounds("topic-menu-remove").is_none());
    click(cx, "topic-menu-instructions");
    settle_drawer(cx);
    cx.simulate_input("짧게");
    cx.run_until_parked();
    click(cx, "topic-instructions-submit");
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::InstructTopic {
            id: None,
            before: Some(String::new()),
            instructions: String::from("짧게"),
        })
    );
}

fn three_topics(cx: &mut VisualTestContext, wired: &Wired) {
    wired.updates.send(Update::Connected).expect("sent");
    let list = ["a", "b", "c"]
        .into_iter()
        .map(|id| TopicInfo {
            id: String::from(id),
            name: String::from(id),
            preview: None,
            last_at: None,
            unread: false,
            instructions: String::new(),
        })
        .collect();
    wired
        .updates
        .send(Update::Event(ToWindow::Topics {
            list,
            default_unread: false,
            arranges: true,
            instructs: true,
            default_instructions: String::new(),
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 1 }))
        .expect("sent");
    cx.run_until_parked();
    open_drawer(cx);
}

fn drag_topic(cx: &mut VisualTestContext, from: &'static str, to: &'static str) -> Point<Pixels> {
    let from = cx.debug_bounds(from).expect("the dragged row").center();
    let to = cx.debug_bounds(to).expect("the row under it").center();
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    for step in 1..=4 {
        let at = from + (to - from) * (step as f32 / 4.);
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    }
    to
}

fn topic_ids(view: &ChatView) -> Vec<String> {
    view.topics_in_order()
        .into_iter()
        .map(|topic| topic.id.clone())
        .collect()
}

#[gpui::test]
fn a_dragged_topic_moves_the_others_aside_and_stays_where_it_is_let_go(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    three_topics(cx, &wired);
    while wired.said.try_recv().is_ok() {}

    let end = drag_topic(cx, "topic-row-a", "topic-row-c");
    view.read_with(cx, |view, _| assert_eq!(topic_ids(view), ["b", "c", "a"]));
    assert_eq!(wired.said.try_recv().ok(), None);

    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::ArrangeTopics {
            ids: ["b", "c", "a"].map(String::from).to_vec(),
        })
    );
    assert_eq!(wired.said.try_recv().ok(), None);
    view.read_with(cx, |view, _| {
        assert_eq!(topic_ids(view), ["b", "c", "a"]);
        assert_eq!(view.topic, None);
        assert!(view.drawer.is_some());
    });
}

#[gpui::test]
fn a_topic_let_go_outside_the_list_stays_at_its_end(cx: &mut TestAppContext) {
    let (_, cx, mut wired) = open(cx);
    three_topics(cx, &wired);
    while wired.said.try_recv().is_ok() {}

    drag_topic(cx, "topic-row-c", "side-topics");
    let outside = point(px(500.), px(2.));
    cx.simulate_mouse_move(outside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::ArrangeTopics {
            ids: ["c", "a", "b"].map(String::from).to_vec(),
        })
    );
}

#[gpui::test]
fn escape_puts_a_dragged_topic_back_and_leaves_the_drawer_open(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    three_topics(cx, &wired);
    while wired.said.try_recv().is_ok() {}

    let end = drag_topic(cx, "topic-row-a", "topic-row-c");
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(wired.said.try_recv().ok(), None);
    view.read_with(cx, |view, _| {
        assert_eq!(topic_ids(view), ["a", "b", "c"]);
        assert!(view.drawer.is_some_and(|drawer| drawer.opens()));
    });
}

#[gpui::test]
fn reveal_with_topic_switches_to_that_topic(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Topics {
            list: vec![TopicInfo {
                id: String::from("work"),
                name: String::from("업무"),
                preview: None,
                last_at: None,
                unread: true,
                instructions: String::new(),
            }],
            default_unread: false,
            arranges: true,
            instructs: true,
            default_instructions: String::new(),
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 1 }))
        .expect("sent");
    cx.run_until_parked();
    while wired.said.try_recv().is_ok() {}

    wired
        .updates
        .send(Update::Event(ToWindow::Reveal {
            at: Spot::End,
            topic: Some(String::from("work")),
        }))
        .expect("sent");
    cx.run_until_parked();

    let sent: Vec<FromWindow> = std::iter::from_fn(|| wired.said.try_recv().ok()).collect();
    assert!(
        sent.contains(&FromWindow::OpenTopic {
            topic: Some(String::from("work")),
        }),
        "expected OpenTopic for work, got {sent:?}"
    );
    view.read_with(cx, |view, _| {
        assert_eq!(view.topic.as_deref(), Some("work"));
    });

    open_drawer(cx);
    wired
        .updates
        .send(Update::Event(ToWindow::Reveal {
            at: Spot::End,
            topic: None,
        }))
        .expect("sent");
    settle_drawer(cx);
    let sent: Vec<FromWindow> = std::iter::from_fn(|| wired.said.try_recv().ok()).collect();
    assert!(
        sent.contains(&FromWindow::OpenTopic { topic: None }),
        "expected OpenTopic for default topic, got {sent:?}"
    );
    view.read_with(cx, |view, _| {
        assert_eq!(view.topic, None);
        assert!(view.drawer.is_none());
    });
}

#[gpui::test]
fn topic_remove_modal_cancels_cleanly_and_ignores_disconnected_clicks(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Topics {
            list: vec![TopicInfo {
                id: String::from("work"),
                name: String::from("업무"),
                preview: None,
                last_at: None,
                unread: false,
                instructions: String::new(),
            }],
            default_unread: false,
            arranges: true,
            instructs: true,
            default_instructions: String::new(),
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 1 }))
        .expect("sent");
    cx.run_until_parked();
    while wired.said.try_recv().is_ok() {}

    open_drawer(cx);
    let work_bounds = cx.debug_bounds("topic-row-work").expect("work row");
    cx.simulate_mouse_move(work_bounds.center(), None, Modifiers::none());
    cx.run_until_parked();
    click(cx, "topic-more-work");
    click(cx, "topic-menu-remove");
    settle_drawer(cx);
    view.read_with(cx, |view, _| assert!(view.topic_remove.is_some()));

    click(cx, "modal-decline");
    view.read_with(cx, |view, _| assert!(view.topic_remove.is_none()));
    assert_eq!(wired.said.try_recv().ok(), None);

    open_drawer(cx);
    let work_bounds = cx.debug_bounds("topic-row-work").expect("work row");
    cx.simulate_mouse_move(work_bounds.center(), None, Modifiers::none());
    cx.run_until_parked();
    wired
        .updates
        .send(Update::Down(String::from("dotori closed the connection")))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.hovered_topic.is_none());
        assert!(view.topic_remove.is_none());
        assert!(view.drawer.is_some());
    });
}

#[gpui::test]
fn topic_traffic_renders_peer_labels_and_hides_incoming_reply_relays(cx: &mut TestAppContext) {
    let (_view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Topics {
            list: vec![TopicInfo {
                id: String::from("dev-1"),
                name: String::from("개발"),
                preview: None,
                last_at: None,
                unread: false,
                instructions: String::new(),
            }],
            default_unread: false,
            arranges: true,
            instructs: true,
            default_instructions: String::new(),
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 1 }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Traffic {
            channel: String::from(crate::topics::TOPIC),
            place: String::from("req:default:dev-1:1"),
            who: String::from("topic:도토리"),
            text: String::from("로그인 버그 고쳐줘"),
            at: 2,
            files: Vec::new(),
            came: None,
            before_card: false,
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Traffic {
            channel: String::from(crate::topics::TOPIC),
            place: String::from("reply:dev-1"),
            who: String::from("topic:개발"),
            text: String::from("숨겨질 내부 릴레이"),
            at: 3,
            files: Vec::new(),
            came: None,
            before_card: false,
        }))
        .expect("sent");
    wired
        .updates
        .send(Update::Event(ToWindow::Traffic {
            channel: String::from(crate::topics::TOPIC),
            place: String::from("reply:dev-1"),
            who: String::from("dotori"),
            text: String::from("개발 쪽에서 고쳤대요"),
            at: 4,
            files: Vec::new(),
            came: None,
            before_card: false,
        }))
        .expect("sent");
    cx.run_until_parked();

    assert!(cx.debug_bounds("line-0").is_some());
    assert!(cx.debug_bounds("line-1").is_none());
    assert!(cx.debug_bounds("line-2").is_some());
}

#[gpui::test]
fn a_connector_card_shows_summary_and_access_without_internal_tool_details(
    cx: &mut TestAppContext,
) {
    crate::words::speak(crate::language::Language::Korean);
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let input = serde_json::json!({
        crate::main_tools::connector_shown::NAME: "gmail",
        crate::main_tools::connector_shown::DESCRIPTION: "Gmail 메일을 검색하고 읽어요",
        crate::main_tools::connector_shown::ACCESS: crate::main_tools::connector_changes::access::READ_ONLY,
        crate::main_tools::connector_shown::HOSTS: ["imap.gmail.com"],
        crate::main_tools::connector_shown::SECRETS: ["imap.gmail.com"],
        crate::main_tools::connector_shown::SAVED: "async function call() {}",
        crate::main_tools::connector_shown::ASKED: "{}",
        "connector_tools": ["search (읽기) - Search Gmail with Gmail search syntax"],
        "connector_test": "search({\"query\":\"newer_than:7d\"})",
    })
    .to_string();
    wired
        .updates
        .send(Update::Event(ToWindow::Ask {
            id: 41,
            tool: String::from(crate::main_tools::connector_changes::ADD),
            input,
            at: 0,
            face: None,
        }))
        .expect("sent");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let (name, description, access, host, leaked_doc, leaked_test) =
        view.read_with(cx, |view, _| {
            (
                view.selection.bounds_of("gmail"),
                view.selection.bounds_of("검색하고"),
                view.selection.bounds_of("전용"),
                view.selection.bounds_of("imap.gmail.com"),
                view.selection.bounds_of("syntax"),
                view.selection.bounds_of("newer_than"),
            )
        });
    assert!(name.is_some());
    assert!(description.is_some());
    assert!(access.is_some());
    assert!(host.is_some());
    assert!(leaked_doc.is_none());
    assert!(leaked_test.is_none());
    let ask = cx.debug_bounds("ask-41").expect("connector card is drawn");
    let allow = cx.debug_bounds("allow-41").expect("allow button is drawn");
    assert!(allow.origin.x + allow.size.width <= ask.origin.x + ask.size.width);
}

#[gpui::test]
fn a_routine_card_shows_owner_tool_labels_instead_of_internal_names(cx: &mut TestAppContext) {
    crate::words::speak(crate::language::Language::Korean);
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let input = serde_json::json!({
        crate::main_tools::routine_shown::NAME: "아침 확인",
        crate::main_tools::routine_shown::SCHEDULE: "매일 오전 8시",
        crate::main_tools::routine_shown::DESCRIPTION: "새 메일이 오면 알려 줘요",
        crate::main_tools::routine_shown::TOOLS: ["read_desktop", "fill_login"],
        crate::main_tools::routine_shown::HOSTS: ["mail.example.com"],
        crate::main_tools::routine_shown::SAVED: "check",
        crate::main_tools::routine_shown::ASKED: "{}",
    })
    .to_string();
    wired
        .updates
        .send(Update::Event(ToWindow::Ask {
            id: 42,
            tool: String::from(crate::routines::ADD),
            input,
            at: 0,
            face: None,
        }))
        .expect("sent");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let (name, tool_label, raw_tool) = view.read_with(cx, |view, _| {
        (
            view.selection.bounds_of("아침"),
            view.selection.bounds_of("열린"),
            view.selection.bounds_of("read_desktop"),
        )
    });
    assert!(name.is_some());
    assert!(tool_label.is_some());
    assert!(raw_tool.is_none());
    assert!(cx.debug_bounds("allow-42").is_some());
}

fn from_topic(topic: &str, line: ToWindow) -> Update {
    Update::Event(ToWindow::From {
        topic: topic.to_owned(),
        name: String::from("가계부 앱 개발"),
        line: Box::new(line),
    })
}

fn event(update: Update) -> ToWindow {
    match update {
        Update::Event(event) => event,
        _ => panic!("a line"),
    }
}

fn words_before(text: &str) -> ToWindow {
    ToWindow::Reply {
        text: text.to_owned(),
        files: Vec::new(),
        at: 0,
        before_card: true,
    }
}

fn runs_ls(id: u64) -> ToWindow {
    ToWindow::Ask {
        id,
        tool: String::from("run_shell"),
        input: String::from(r#"{"command":"ls"}"#),
        at: 0,
        face: None,
    }
}

#[gpui::test]
fn a_channels_words_and_card_stand_under_its_name_once_and_the_card_is_answered_there(
    cx: &mut TestAppContext,
) {
    let (view, cx, mut wired) = open(cx);
    for update in [
        Update::Connected,
        owner("안녕"),
        from_topic("t1", words_before("시험이 통과해서 파일을 볼게요")),
        from_topic("t1", runs_ls(7)),
        Update::Event(ToWindow::Live { at: 0 }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();

    let words = cx.debug_bounds("line-1").expect("the words");
    let head = cx.debug_bounds("topic-head").expect("the channel's name");
    let card = cx.debug_bounds("allow-7").expect("the card");
    assert!(head.origin.y >= words.origin.y && head.bottom() < card.origin.y);
    assert!(words.bottom() <= card.origin.y, "the words come first");
    assert!(
        head.bottom() < words.bottom(),
        "the name is over the words, and not again over the card"
    );

    click(cx, "allow-7");
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Decide {
            id: 7,
            ok: true,
            app_wide: false
        })
    );
    wired
        .updates
        .send(from_topic("t1", ToWindow::Decided { id: 7, ok: true }))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.decided.get(&7), Some(&Some(true)));
    });
}

#[gpui::test]
fn a_channels_card_leaves_the_default_conversations_own_work_alone(cx: &mut TestAppContext) {
    let (view, cx, wired) = open(cx);
    for update in [
        Update::Connected,
        Update::Event(ToWindow::Live { at: 0 }),
        Update::Event(ToWindow::Working { busy: true }),
        from_topic("t1", runs_ls(7)),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.shows_working(), "the channel waits, not this one");
    });

    wired
        .updates
        .send(failed(Failure::Busy, "x"))
        .expect("sent");
    wired
        .updates
        .send(from_topic("t1", runs_ls(8)))
        .expect("sent");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            view.failure_card().is_some(),
            "a channel's card does not fold what failed here"
        );
    });
}

#[gpui::test]
fn a_channels_failure_is_tried_again_in_that_channel(cx: &mut TestAppContext) {
    let (_, cx, mut wired) = open(cx);
    for update in [
        Update::Connected,
        from_topic("t1", event(failed(Failure::Busy, "x"))),
        Update::Event(ToWindow::Live { at: 0 }),
    ] {
        wired.updates.send(update).expect("sent");
    }
    cx.run_until_parked();

    click(cx, "failure-retry");
    assert_eq!(
        wired.said.try_recv().ok(),
        Some(FromWindow::Retry {
            topic: Some(String::from("t1"))
        })
    );

    wired
        .updates
        .send(from_topic("t1", ToWindow::Retried))
        .expect("sent");
    cx.run_until_parked();
    assert!(cx.debug_bounds("failure-line").is_some());
}

#[gpui::test]
fn a_waiting_card_out_of_sight_is_counted_and_pressing_the_count_goes_to_it(
    cx: &mut TestAppContext,
) {
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    for line in [words_before("시험이 통과했어요"), runs_ls(7)] {
        wired.updates.send(from_topic("t1", line)).expect("sent");
    }
    for n in 0..20 {
        for update in [
            owner(&format!("질문 {n}")),
            reply(&format!("답 {n}\n\n둘째 줄\n\n셋째 줄")),
        ] {
            wired.updates.send(update).expect("sent");
        }
    }
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    cx.run_until_parked();
    next_frame(cx);

    click(cx, "to-waiting");
    for _ in 0..20 {
        next_frame(cx);
    }
    let card = cx.debug_bounds("allow-7").expect("the card is drawn");
    let shown = view.read_with(cx, |view, _| view.scroll.bounds());
    assert!(
        shown.contains(&card.center()),
        "the card is in sight now: {card:?} in {shown:?}"
    );
    let words = cx.debug_bounds("line-0").expect("the words are drawn");
    assert!(shown.contains(&words.center()), "with the words before it");
    assert_eq!(
        view.read_with(cx, |view, _| view.waiting_cards().count()),
        1
    );
}
