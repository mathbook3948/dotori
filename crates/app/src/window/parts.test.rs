use super::*;

#[test]
fn the_character_comes_at_twice_the_size_it_is_drawn_at() {
    let asked = character_named(56.);

    let svg = Assets.load(&asked).unwrap().unwrap();
    let svg = std::str::from_utf8(&svg).unwrap();

    assert_eq!(asked, "character/light/112.svg");
    assert!(svg.contains(r#"width="112" height="112""#));
    assert!(svg.contains(&css(LOGO.0.cap)));
    assert!(svg.contains(&css(LOGO.0.nut)));
    assert!(!svg.contains('{'));
}

#[test]
fn the_characters_pieces_are_served_in_one_color() {
    for piece in [head::CAP_PIECE, head::NUT_PIECE, head::EYES_PIECE] {
        let svg = Assets.load(piece).unwrap().unwrap();
        let svg = std::str::from_utf8(&svg).unwrap();
        assert!(
            svg.starts_with("<svg") && svg.ends_with("</svg>"),
            "{piece}"
        );
        assert!(!svg.contains('{'), "{piece}");
        assert!(!svg.contains("evenodd"), "{piece}");
    }
}

#[test]
fn every_coding_agent_has_its_own_mark() {
    for name in [CLAUDE_ICON, CODEX_ICON, OPENCODE_ICON, PI_ICON] {
        let svg = Assets.load(name).unwrap().unwrap();
        let svg = std::str::from_utf8(&svg).unwrap();
        assert!(svg.contains("<svg"), "{name}");
    }
}

#[test]
fn a_picture_is_named_for_its_size_and_only_the_chosen_one_is_served() {
    assert_eq!(
        picture(Path::new("pictures/acorn.png"), 20.),
        SharedString::from("picture/40/acorn.png")
    );
    assert_eq!(
        sized("picture/40/acorn.png", PICTURE),
        Some((40, "acorn.png"))
    );
    assert_eq!(sized("character/light.svg", LIGHT_CHARACTER), None);
    assert!(Assets.load("picture/40/not-chosen.png").unwrap().is_none());
}

fn character_named(size: f32) -> String {
    format!("{LIGHT_CHARACTER}/{}.svg", side(size))
}

#[test]
fn indentation_and_runs_of_spaces_stay_with_the_words() {
    assert_eq!(
        words_keeping_spaces("    return x"),
        vec!["    return", "x"]
    );
    assert_eq!(words_keeping_spaces("a  b   c "), vec!["a", " b", "  c"]);
    assert_eq!(words_keeping_spaces("one two"), vec!["one", "two"]);
}

#[test]
fn an_address_shows_its_whole_host_and_cuts_only_a_long_path() {
    let host = "https://mcp.notion.com.some-long-attacker-controlled-domain.example";
    let shown = short_url(&format!("{host}/mcp/{}", "a".repeat(80)));
    assert!(shown.starts_with(&format!("{host}/")), "{shown}");
    assert!(shown.ends_with('…'), "{shown}");
    assert_eq!(
        short_url("https://mcp.notion.com/mcp"),
        "https://mcp.notion.com/mcp"
    );
}

struct Asking(Option<modal::Modal>);

impl Render for Asking {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        div()
            .size_full()
            .children(self.0.as_ref().map(|ask| ask.render(window, &theme)))
    }
}

fn shown(tip: &Tip, shown_in: gpui::WindowHandle<Asking>, cx: &mut gpui::TestAppContext) -> usize {
    shown_in
        .update(cx, |_, window, _| tip.shown(window).len())
        .expect("a window")
}

fn drawn(shown_in: gpui::WindowHandle<Asking>, cx: &mut gpui::TestAppContext) {
    shown_in
        .update(cx, |_, window, _| window.refresh())
        .expect("a window");
    cx.run_until_parked();
}

#[gpui::test]
fn a_tooltip_shows_nothing_while_a_modal_waits_in_its_own_window(cx: &mut gpui::TestAppContext) {
    let tip = Tip {
        lines: vec![SharedString::from("스킬 지우기")],
    };
    let asking = cx.add_window(|_, cx| {
        Asking(Some(modal::Modal::new(
            SharedString::from("지울까요?"),
            (
                SharedString::from("지우기"),
                std::rc::Rc::new(|_: &gpui::ClickEvent, _, _| {}),
            ),
            cx,
        )))
    });
    let other = cx.add_window(|_, _| Asking(None));
    drawn(asking, cx);
    drawn(other, cx);

    assert_eq!(shown(&tip, asking, cx), 0);
    assert_eq!(
        shown(&tip, other, cx),
        1,
        "another window keeps its tooltips"
    );

    asking
        .update(cx, |view, _, cx| {
            view.0 = None;
            cx.notify();
        })
        .expect("a window");
    drawn(asking, cx);
    assert_eq!(
        shown(&tip, asking, cx),
        1,
        "an answered modal lets them back"
    );
}

#[test]
fn a_link_wraps_with_the_words_it_touches() {
    let bits = [
        Bit::Said("Telegram에서 "),
        Bit::Named {
            shown: "@BotFather",
            page: "https://t.me/BotFather",
        },
        Bit::Said("에게 /newbot을 보내요."),
        Bit::Address("api.slack.com/apps"),
    ];

    let units = units(&bits);

    assert_eq!(
        units,
        vec![
            vec![Bit::Said("Telegram에서")],
            vec![bits[1], Bit::Said("에게")],
            vec![Bit::Said("/newbot을")],
            vec![Bit::Said("보내요."), bits[3]],
        ]
    );
}

#[test]
fn an_address_opens_over_https() {
    assert_eq!(
        Bit::Address("discord.com/developers/applications").page(),
        Some(String::from("https://discord.com/developers/applications"))
    );
    assert_eq!(Bit::Said("discord.com").page(), None);
}
