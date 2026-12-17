use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use dotori_mcp::fetch::Url;
use gpui::AnimationExt;
use gpui::AnyElement;
use gpui::AnyView;
use gpui::App;
use gpui::AssetSource;
use gpui::ClipboardItem;
use gpui::Context;
use gpui::Div;
use gpui::ElementId;
use gpui::Font;
use gpui::FontFeatures;
use gpui::FontStyle;
use gpui::FontWeight;
use gpui::Rgba;
use gpui::SharedString;
use gpui::Stateful;
use gpui::Svg;
use gpui::Task;
use gpui::Transformation;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::svg;

use crate::character::Character;
use crate::window::figure;
use crate::window::figure::Moves;
use crate::window::figure::figure;
use crate::window::focus::TabStopExt;
use crate::window::hug::placed;
use crate::window::line::line;
use crate::window::modal;
use crate::window::motion::CROSS_FADE;
use crate::window::motion::WORKING;
use crate::window::motion::breath;
use crate::window::select::Joint;
use crate::window::select::Pen;
use crate::window::spaced;
use crate::window::spaced::Spaced;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Logo;
use crate::window::theme::Theme;
use crate::window::themes::LOGO;
use crate::window::tokens::TOOLTIP;
use crate::words::Bit;
use crate::words::Linked;
use crate::words::words;
use gpui::px;

/// `character` standing still on `ground`, as the owner picks among characters.
pub(crate) fn standing(theme: &Theme, character: Character, ground: Rgba, size: f32) -> Div {
    div().relative().flex_none().size(px(size)).child(figure(
        character,
        theme,
        size,
        ground,
        Moves::still(),
    ))
}

/// A part with nothing in it yet: the part's own icon and a quiet title, and under the title
/// one line on how the part fills, when it has one. Every part that starts empty says so this
/// way.
pub(crate) fn empty_state(
    theme: &Theme,
    icon: &'static str,
    title: &'static str,
    hint: &'static str,
) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .pt_16()
        .text_color(theme.muted)
        .child(
            svg()
                .path(icon)
                .size(px(EMPTY_ICON))
                .text_color(theme.muted),
        )
        .child(div().text_size(px(14.)).line_height(px(20.)).child(title))
        .when(!hint.is_empty(), |empty| {
            empty.child(
                div()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_center()
                    .child(hint),
            )
        })
}

const EMPTY_ICON: f32 = 28.;

/// How long a copy button shows its check after copying.
pub(crate) const COPIED_FOR: Duration = Duration::from_millis(1500);

const TURN_FROM: f32 = 0.6;

/// The mark on every copy button: the copy icon in `muted`, or a check in `text` for
/// `COPIED_FOR` after copying. Once `turned`, the two cross-fade and grow into each other with
/// `motion.cross-fade` whenever `copied` changes; before that the mark is drawn still.
pub(crate) fn copy_mark(
    theme: &Theme,
    id: &SharedString,
    copied: bool,
    turned: bool,
    size: f32,
) -> AnyElement {
    let mark = |check: bool| {
        svg()
            .path(if check { CHECK_ICON } else { COPY_ICON })
            .flex_none()
            .size(px(size))
            .text_color(if check { theme.text } else { theme.muted })
    };
    if !turned {
        return mark(copied).into_any_element();
    }
    let turning = |progress: f32| {
        let scale = TURN_FROM + (1. - TURN_FROM) * progress;
        Transformation::scale(gpui::size(scale, scale))
    };
    let key =
        |side: &str| ElementId::NamedInteger(format!("{id}-{side}").into(), u64::from(copied));
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(mark(!copied).absolute().top_0().left_0().with_animation(
            key("going"),
            CROSS_FADE.animation(),
            move |mark, t| mark.opacity(1. - t).with_transformation(turning(1. - t)),
        ))
        .child(mark(copied).absolute().top_0().left_0().with_animation(
            key("coming"),
            CROSS_FADE.animation(),
            move |mark, t| mark.opacity(t).with_transformation(turning(t)),
        ))
        .into_any_element()
}

/// The one copy button: an icon button with the copy mark in it, named in a tooltip. It says
/// nothing in words; the check after a click is its answer.
pub(crate) fn copy_button(
    theme: &Theme,
    id: impl Into<SharedString>,
    copied: bool,
    turned: bool,
    button: f32,
    icon: f32,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let selector = id.to_string();
    div()
        .id(id.clone())
        .debug_selector(move || selector.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(button))
        .rounded_md()
        .cursor_pointer()
        .hover(|copy| copy.bg(theme.bubble))
        .tooltip(tip(vec![SharedString::new_static(words().common.copy)]))
        .child(copy_mark(theme, &id, copied, turned, icon))
}

/// What a value field holds.
pub(crate) struct Value<'a> {
    /// The name of the field, from which its buttons are named.
    pub(crate) id: &'a str,
    /// What is copied and, for an address, opened.
    pub(crate) text: &'a str,
    /// What the field shows instead, such as a shortened address.
    pub(crate) shown: Option<&'a str>,
    /// Whether the value is an address the browser opens.
    pub(crate) opens: bool,
    /// Whether it is code, a command or a key, written in the fixed-width font.
    pub(crate) mono: bool,
}

/// A value the owner takes somewhere else, such as an address, a code or a command: one line
/// read-only in a field, with its copy button and, for an address, a button that opens it in
/// the browser, both inside the field at its right. `id` names the field; its buttons are
/// `<id>-copy` and `<id>-open`.
pub(crate) fn value_field<V: 'static>(
    theme: &Theme,
    value: Value<'_>,
    copied: (&Copied, fn(&mut V) -> &mut Copied),
    cx: &mut Context<V>,
) -> Div {
    let (marks, own) = copied;
    let id = value.id;
    let copy_id = SharedString::from(format!("{id}-copy"));
    let open_id = format!("{id}-open");
    let taken = value.text.to_owned();
    let opened = value.text.to_owned();
    let opens = value.opens;
    div()
        .flex()
        .items_center()
        .gap_0p5()
        .min_w_0()
        .pl_3()
        .pr_1()
        .py_1()
        .rounded_md()
        .bg(theme.canvas)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(theme.text)
                .when(value.mono, |text| text.font_family(MONO))
                .child(line(value.shown.unwrap_or(value.text).to_owned())),
        )
        .child(
            marks
                .button(theme, copy_id.clone())
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| {
                    Copied::copy(view, own, copy_id.clone(), taken.clone(), cx);
                })),
        )
        .children(opens.then(|| {
            let selector = open_id.clone();
            div()
                .id(SharedString::from(open_id))
                .debug_selector(move || selector.clone())
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(ICON_BUTTON_SIDE))
                .rounded_md()
                .cursor_pointer()
                .hover(|open| open.bg(theme.bubble))
                .tooltip(tip(vec![SharedString::new_static(
                    words().common.open_in_browser,
                )]))
                .child(
                    svg()
                        .path(OPEN_ICON)
                        .size(px(ICON_BUTTON_ICON))
                        .text_color(theme.muted),
                )
                .in_tab_order(theme)
                .on_click(move |_, _, cx| cx.open_url(&opened))
        }))
}

/// `address` cut to fit one line of a field. Its scheme and host are always whole, so the owner
/// sees where it goes; only a long path is cut.
pub(crate) fn short_url(address: &str) -> String {
    const SHOWN: usize = 56;
    let Ok(url) = Url::parse(address) else {
        return address.to_owned();
    };
    let origin = url.origin().ascii_serialization();
    let mut rest = url.path().to_owned();
    if let Some(query) = url.query() {
        rest.push('?');
        rest.push_str(query);
    }
    let room = SHOWN.saturating_sub(origin.chars().count()).max(2);
    if rest.chars().count() <= room {
        return format!("{origin}{rest}");
    }
    let cut: String = rest.chars().take(room - 1).collect();
    format!("{origin}{cut}…")
}

/// Which copy button of a view shows its check, and which one has turned since it was drawn,
/// so its mark cross-fades back when the check goes.
#[derive(Default)]
pub(crate) struct Copied {
    shown: Option<SharedString>,
    turned: Option<SharedString>,
    _back: Option<Task<()>>,
}

impl Copied {
    /// Whether the button `id` shows its check, and whether its mark has turned.
    pub(crate) fn of(&self, id: &str) -> (bool, bool) {
        (
            self.shown.as_ref().is_some_and(|shown| shown == id),
            self.turned.as_ref().is_some_and(|turned| turned == id),
        )
    }

    /// The copy button `id` at the size every button beside a line of text has.
    pub(crate) fn button(&self, theme: &Theme, id: impl Into<SharedString>) -> Stateful<Div> {
        let id: SharedString = id.into();
        let (copied, turned) = self.of(&id);
        copy_button(
            theme,
            id,
            copied,
            turned,
            ICON_BUTTON_SIDE,
            ICON_BUTTON_ICON,
        )
    }

    /// Puts `text` on the clipboard and shows the check on `id` for `COPIED_FOR`.
    pub(crate) fn copy<V: 'static>(
        view: &mut V,
        own: fn(&mut V) -> &mut Copied,
        id: impl Into<SharedString>,
        text: String,
        cx: &mut Context<V>,
    ) {
        let id: SharedString = id.into();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let back = cx.spawn({
            let id = id.clone();
            async move |view, cx| {
                cx.background_executor().timer(COPIED_FOR).await;
                let _ = view.update(cx, |view, cx| {
                    let copied = own(view);
                    if copied.shown.as_ref() == Some(&id) {
                        copied.shown = None;
                        cx.notify();
                    }
                });
            }
        });
        let copied = own(view);
        copied.shown = Some(id.clone());
        copied.turned = Some(id);
        copied._back = Some(back);
        cx.notify();
    }
}

/// A quiet button that adds something: a plus and `label` in `muted`, behind `bubble` on hover.
pub(crate) fn add_button(theme: &Theme, id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .flex()
        .flex_none()
        .items_center()
        .gap_1p5()
        .px_2()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .text_size(px(13.))
        .text_color(theme.muted)
        .hover(|add| add.bg(theme.bubble))
        .child(
            svg()
                .path(PLUS_ICON)
                .flex_none()
                .size(px(13.))
                .text_color(theme.muted),
        )
        .child(label)
}

/// The lock that marks what the vault keeps, drawn `size` pixels wide in `muted`.
pub(crate) fn lock(theme: &Theme, size: f32) -> Svg {
    svg()
        .path(LOCK_ICON)
        .flex_none()
        .size(px(size))
        .text_color(theme.muted)
}

/// What came of a card once it is answered or at work: one `surface` line as wide as the
/// conversation column, `mark` first and `said` beside it. Every card's result is drawn here, so
/// they all take the same width.
pub(crate) fn outcome(theme: &Theme, mark: impl IntoElement, said: impl IntoElement) -> Div {
    div()
        .debug_selector(|| String::from("outcome"))
        .w_full()
        .flex()
        .items_center()
        .gap_2p5()
        .px_4()
        .py_2p5()
        .rounded_xl()
        .bg(theme.surface)
        .border_t_1()
        .border_color(theme.rim)
        .shadow_xs()
        .child(mark)
        .child(div().flex_1().min_w_0().child(said))
}

/// The windows' own images: the logo in a light and a dark look. GPUI loads an image named this
/// way with its colors in the order it draws, which an image made from bytes does not get.
pub(crate) struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path == SETTINGS_ICON {
            return Ok(Some(Cow::Borrowed(GEAR.as_bytes())));
        }
        if let Some((_, svg)) = ICONS.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(svg.as_bytes())));
        }
        Ok(figure::piece(path).map(|piece| Cow::Owned(piece.into_bytes())))
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(vec![
            SharedString::new_static(SETTINGS_ICON),
            SharedString::new_static(CLOSE_ICON),
            SharedString::new_static(FILE_ICON),
            SharedString::new_static(MINIMIZE_ICON),
            SharedString::new_static(LOCK_ICON),
            SharedString::new_static(TRASH_ICON),
            SharedString::new_static(UNDO_ICON),
            SharedString::new_static(PENCIL_ICON),
            SharedString::new_static(CHECK_ICON),
            SharedString::new_static(CLOCK_ICON),
            SharedString::new_static(GLOBE_ICON),
            SharedString::new_static(FOLDER_ICON),
            SharedString::new_static(SLIDERS_ICON),
            SharedString::new_static(INFO_ICON),
            SharedString::new_static(CHIP_ICON),
            SharedString::new_static(BUBBLE_ICON),
            SharedString::new_static(RUNNER_ICON),
            SharedString::new_static(CLAUDE_ICON),
            SharedString::new_static(CODEX_ICON),
            SharedString::new_static(OPENCODE_ICON),
            SharedString::new_static(PI_ICON),
            SharedString::new_static(PERSON_ICON),
            SharedString::new_static(PIN_ICON),
            SharedString::new_static(BOX_ICON),
            SharedString::new_static(NOTEBOOK_ICON),
            SharedString::new_static(SCREEN_ICON),
            SharedString::new_static(PLUG_ICON),
            SharedString::new_static(PLUS_ICON),
            SharedString::new_static(CHEVRON_ICON),
            SharedString::new_static(ARROW_DOWN_ICON),
            SharedString::new_static(CHEVRON_RIGHT_ICON),
            SharedString::new_static(CHEVRON_UP_ICON),
            SharedString::new_static(REFRESH_ICON),
            SharedString::new_static(SEARCH_ICON),
            SharedString::new_static(BACK_ICON),
            SharedString::new_static(MAXIMIZE_ICON),
            SharedString::new_static(RESTORE_ICON),
            SharedString::new_static(THINKING_ICON),
            SharedString::new_static(SPINNER_ICON),
            SharedString::new_static(PLUS_ICON),
            SharedString::new_static(MENU_ICON),
            SharedString::new_static(REPLY_ICON),
            SharedString::new_static(MINUS_ICON),
            SharedString::new_static(LIST_ICON),
            SharedString::new_static(GRAPH_ICON),
            SharedString::new_static(FIT_ICON),
        ])
    }
}

/// The gear the chat window opens the settings with, drawn in the color of its text.
pub(crate) const SETTINGS_ICON: &str = "icons/settings.svg";
/// The cross that closes a window that draws its own top, in the color of its text.
pub(crate) const CLOSE_ICON: &str = "icons/close.svg";
/// The bar that minimizes such a window.
pub(crate) const MINIMIZE_ICON: &str = "icons/minimize.svg";
/// The lock that marks what the vault keeps, in the color of its text.
pub(crate) const LOCK_ICON: &str = "icons/lock.svg";
/// The bin that removes a key from the vault.
pub(crate) const TRASH_ICON: &str = "icons/trash.svg";
/// The arrow that takes back what dotori did on its own, such as a merge of two facts.
pub(crate) const UNDO_ICON: &str = "icons/undo.svg";
/// The pencil over the assistant's picture that offers to change it.
pub(crate) const PENCIL_ICON: &str = "icons/pencil.svg";
/// The check by the chosen item of a list.
pub(crate) const CHECK_ICON: &str = "icons/check.svg";
/// What dotori can do at a set time.
pub(crate) const CLOCK_ICON: &str = "icons/clock.svg";
/// What dotori can do on the web.
pub(crate) const GLOBE_ICON: &str = "icons/globe.svg";
/// What dotori can do with the files on this PC.
pub(crate) const FOLDER_ICON: &str = "icons/folder.svg";
/// Sliders, for the settings that shape the assistant and the windows.
pub(crate) const SLIDERS_ICON: &str = "icons/sliders.svg";
/// A chip, for the model the assistant thinks with.
pub(crate) const CHIP_ICON: &str = "icons/chip.svg";
/// A speech bubble, for the other places to talk.
pub(crate) const BUBBLE_ICON: &str = "icons/bubble.svg";
/// A branch, for the runner that takes sub-sessions.
pub(crate) const RUNNER_ICON: &str = "icons/runner.svg";
/// The Claude mark, from Lobe Icons (MIT).
pub(crate) const CLAUDE_ICON: &str = "icons/claude.svg";
/// The Codex mark, from Lobe Icons (MIT).
pub(crate) const CODEX_ICON: &str = "icons/codex.svg";
/// The OpenCode mark, from opencode.ai/brand, drawn in one color.
pub(crate) const OPENCODE_ICON: &str = "icons/opencode.svg";
/// The Pi mark, from pi.dev, drawn in one color.
pub(crate) const PI_ICON: &str = "icons/pi.svg";
/// A head and shoulders, for the assistant's name, picture and instructions.
pub(crate) const PERSON_ICON: &str = "icons/person.svg";
/// A map pin, for a place the memory knows.
pub(crate) const PIN_ICON: &str = "icons/pin.svg";
/// A box, for a thing the memory knows.
pub(crate) const BOX_ICON: &str = "icons/box.svg";
/// A notebook, for what the assistant keeps in mind.
pub(crate) const NOTEBOOK_ICON: &str = "icons/notebook.svg";
/// A screen, for the owner's PCs.
pub(crate) const SCREEN_ICON: &str = "icons/screen.svg";
/// A plug, for what brings another app's tools in.
pub(crate) const PLUG_ICON: &str = "icons/plug.svg";
/// The plus that adds a row to a list.
pub(crate) const PLUS_ICON: &str = "icons/plus.svg";
/// A minus, for zooming out.
pub(crate) const MINUS_ICON: &str = "icons/minus.svg";
/// Lines, for showing something as a list.
pub(crate) const LIST_ICON: &str = "icons/list.svg";
/// Joined dots, for showing something as a graph.
pub(crate) const GRAPH_ICON: &str = "icons/graph.svg";
/// Four corners, for fitting everything in view.
pub(crate) const FIT_ICON: &str = "icons/fit.svg";
/// The mark of KakaoTalk, for the Kakao PlayMCP connector.
pub(crate) const KAKAO_ICON: &str = "icons/kakaotalk.svg";
/// The mark of Notion, for the connector of the same name.
pub(crate) const NOTION_ICON: &str = "icons/notion.svg";
/// The mark of Todoist, for the connector of the same name.
pub(crate) const TODOIST_ICON: &str = "icons/todoist.svg";
/// The mark of GitHub, for the connector of the same name.
pub(crate) const GITHUB_ICON: &str = "icons/github.svg";
/// The mark of Firecrawl, for the connector of the same name.
pub(crate) const FIRECRAWL_ICON: &str = "icons/firecrawl.svg";
/// The mark of Context7, for the connector of the same name.
pub(crate) const CONTEXT7_ICON: &str = "icons/context7.svg";
/// The mark of Linear, from Simple Icons (CC0), for the connector of the same name.
pub(crate) const LINEAR_ICON: &str = "icons/linear.svg";
/// The mark of Atlassian, from Simple Icons (CC0), for the Jira and Confluence connector.
pub(crate) const ATLASSIAN_ICON: &str = "icons/atlassian.svg";
/// The mark of Airtable, from Simple Icons (CC0), for the connector of the same name.
pub(crate) const AIRTABLE_ICON: &str = "icons/airtable.svg";
/// The mark of monday.com, from the SVG Logos collection (CC0), drawn in one color.
pub(crate) const MONDAY_ICON: &str = "icons/monday.svg";
/// The mark of Miro, from Simple Icons (CC0), for the connector of the same name.
pub(crate) const MIRO_ICON: &str = "icons/miro.svg";
/// The mark of Zapier, from the SVG Logos collection (CC0), drawn in one color.
pub(crate) const ZAPIER_ICON: &str = "icons/zapier.svg";
/// The mark of Exa, from Lobe Icons (MIT), for the connector of the same name.
pub(crate) const EXA_ICON: &str = "icons/exa.svg";
/// A chevron pointing down, on a field that opens a list of choices.
pub(crate) const CHEVRON_ICON: &str = "icons/chevron.svg";
/// An arrow pointing down, on the button that takes the conversation to its latest line.
pub(crate) const ARROW_DOWN_ICON: &str = "icons/arrow-down.svg";
/// A chevron pointing right, on a row that opens another screen.
pub(crate) const CHEVRON_RIGHT_ICON: &str = "icons/chevron-right.svg";
/// A chevron pointing up, on a row that folds away.
pub(crate) const CHEVRON_UP_ICON: &str = "icons/chevron-up.svg";
/// A circular arrow, for signing in to an account again.
pub(crate) const REFRESH_ICON: &str = "icons/refresh.svg";
/// A magnifying glass, before the search field of a long list.
pub(crate) const SEARCH_ICON: &str = "icons/search.svg";
/// An arrow pointing left, for going back to the conversation from the settings.
pub(crate) const BACK_ICON: &str = "icons/back.svg";
/// A square, for the button that fills the screen with the window.
pub(crate) const MAXIMIZE_ICON: &str = "icons/maximize.svg";
/// Two squares, for the button that brings a window that fills the screen back to its size.
pub(crate) const RESTORE_ICON: &str = "icons/restore.svg";
/// Three dots in a row, the assistant thinking.
pub(crate) const THINKING_ICON: &str = "icons/thinking.svg";
/// A circle with a gap, turning while dotori checks something.
pub(crate) const SPINNER_ICON: &str = "icons/spinner.svg";
/// A cross in a circle, for a call the owner declined.
pub(crate) const DECLINED_ICON: &str = "icons/declined.svg";
/// Two sheets, one over the other, for copying what a message says.
pub(crate) const COPY_ICON: &str = "icons/copy.svg";
pub(crate) const FILE_ICON: &str = "icons/file.svg";
/// A box with an arrow leaving it, on a button that opens an address in the browser.
pub(crate) const OPEN_ICON: &str = "icons/open.svg";
/// A circle with an i in it, for the about page.
pub(crate) const INFO_ICON: &str = "icons/info.svg";
/// An open eye, on a password field that shows dots, to show what was typed.
pub(crate) const EYE_ICON: &str = "icons/eye.svg";
/// A struck-out eye, on a password field that shows what was typed, to hide it again.
pub(crate) const EYE_OFF_ICON: &str = "icons/eye-off.svg";
/// A small screen with a prompt, for what a call the owner allowed gave.
pub(crate) const RESULT_ICON: &str = "icons/result.svg";
/// An exclamation mark in a circle, for a call the owner allowed that failed.
pub(crate) const ERROR_ICON: &str = "icons/error.svg";
/// The mark of Telegram, from Simple Icons (CC0), drawn in one color.
pub(crate) const TELEGRAM_ICON: &str = "icons/telegram.svg";
/// The mark of Discord, from Simple Icons (CC0), drawn in one color.
pub(crate) const DISCORD_ICON: &str = "icons/discord.svg";
/// The mark of Slack, from Simple Icons (CC0), drawn in one color.
pub(crate) const SLACK_ICON: &str = "icons/slack.svg";
/// The mark of a connection by its name, such as `telegram`, if it has one.
pub(crate) fn channel_icon(channel: &str) -> Option<&'static str> {
    match channel {
        "telegram" => Some(TELEGRAM_ICON),
        "discord" => Some(DISCORD_ICON),
        "slack" => Some(SLACK_ICON),
        _ => None,
    }
}

/// Angle brackets, for a script that runs before something happens.
pub(crate) const SCRIPT_ICON: &str = "icons/script.svg";
/// An open book, for the skills dotori kept.
pub(crate) const SKILL_ICON: &str = "icons/skill.svg";
/// Two bars, for the chat window's menu.
pub(crate) const MENU_ICON: &str = "icons/menu.svg";
/// An arrow turning back, for answering a line of the conversation.
pub(crate) const REPLY_ICON: &str = "icons/reply.svg";
const ICONS: [(&str, &str); 69] = [
    (
        REPLY_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9.5 5 4.5 10l5 5"/><path d="M4.5 10h9a6 6 0 0 1 6 6v3"/></svg>"#,
    ),
    (
        UNDO_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 14 4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/></svg>"#,
    ),
    (
        ARROW_DOWN_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5v14M6 13l6 6 6-6"/></svg>"#,
    ),
    (
        PIN_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 21s-6.5-5.6-6.5-11a6.5 6.5 0 0 1 13 0c0 5.4-6.5 11-6.5 11z"/><circle cx="12" cy="10" r="2.3"/></svg>"#,
    ),
    (
        BOX_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3l8 4.5v9L12 21l-8-4.5v-9z"/><path d="M4 7.5l8 4.5 8-4.5M12 12v9"/></svg>"#,
    ),
    (
        MINUS_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round"><path d="M5 12h14"/></svg>"#,
    ),
    (
        LIST_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round"><path d="M9 6h11M9 12h11M9 18h11M4.5 6h.01M4.5 12h.01M4.5 18h.01"/></svg>"#,
    ),
    (
        GRAPH_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="6" r="2.5"/><circle cx="18" cy="8" r="2.5"/><circle cx="10" cy="18" r="2.5"/><path d="M8.4 6.4l7.2.9M6.8 8.4l2.3 7.2M16.5 10.1l-4.9 6"/></svg>"#,
    ),
    (
        FIT_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/></svg>"#,
    ),
    (
        MENU_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><path d="M6 9h12M6 15h12"/></svg>"#,
    ),
    (
        INFO_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.5"/><circle cx="12" cy="7.75" r=".6" fill="black"/></svg>"#,
    ),
    (
        FILE_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/></svg>"#,
    ),
    (
        SKILL_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 7C10.5 5.4 8 4.8 4.5 4.8v12.6c3.5 0 6 .6 7.5 2.2 1.5-1.6 4-2.2 7.5-2.2V4.8C16 4.8 13.5 5.4 12 7zM12 7v12.6"/></svg>"#,
    ),
    (
        PERSON_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="8.5" r="3.5"/><path d="M5 20c.8-3.6 3.6-5.5 7-5.5s6.2 1.9 7 5.5"/></svg>"#,
    ),
    (
        KAKAO_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="black"><path d="M22.125 0H1.875C.8394 0 0 .8394 0 1.875v20.25C0 23.1606.8394 24 1.875 24h20.25C23.1606 24 24 23.1606 24 22.125V1.875C24 .8394 23.1606 0 22.125 0zM12 18.75c-.591 0-1.1697-.0413-1.7317-.1209-.5626.3965-3.813 2.6797-4.1198 2.7225 0 0-.1258.0489-.2328-.0141s-.0876-.2282-.0876-.2282c.0322-.2198.8426-3.0183.992-3.5333-2.7452-1.36-4.5701-3.7686-4.5701-6.5135C2.25 6.8168 6.6152 3.375 12 3.375s9.75 3.4418 9.75 7.6875c0 4.2457-4.3652 7.6875-9.75 7.6875zM8.0496 9.8672h-.8777v3.3417c0 .2963-.2523.5372-.5625.5372s-.5625-.2409-.5625-.5372V9.8672h-.8777c-.3044 0-.552-.2471-.552-.5508s.2477-.5508.552-.5508h2.8804c.3044 0 .552.2471.552.5508s-.2477.5508-.552.5508zm10.9879 2.9566a.558.558 0 0 1 .108.4167.5588.5588 0 0 1-.2183.371.5572.5572 0 0 1-.3383.1135.558.558 0 0 1-.4493-.2236l-1.3192-1.7479-.1952.1952v1.2273a.5635.5635 0 0 1-.5627.5628.563.563 0 0 1-.5625-.5625V9.3281c0-.3102.2523-.5625.5625-.5625s.5625.2523.5625.5625v1.209l1.5694-1.5694c.0807-.0807.1916-.1252.312-.1252.1404 0 .2814.0606.3871.1661.0985.0984.1573.2251.1654.3566.0082.1327-.036.2542-.1241.3425l-1.2818 1.2817 1.3845 1.8344zm-8.3502-3.5023c-.095-.2699-.3829-.5475-.7503-.5557-.3663.0083-.6542.2858-.749.5551l-1.3455 3.5415c-.1708.5305-.0217.7272.1333.7988a.8568.8568 0 0 0 .3576.0776c.2346 0 .4139-.0952.4678-.2481l.2787-.7297 1.7152.0001.2785.7292c.0541.1532.2335.2484.4681.2484a.8601.8601 0 0 0 .3576-.0775c.1551-.0713.3041-.2681.1329-.7999l-1.3449-3.5398zm-1.3116 2.4433l.5618-1.5961.5618 1.5961H9.3757zm5.9056 1.3836c0 .2843-.2418.5156-.5391.5156h-1.8047c-.2973 0-.5391-.2314-.5391-.5156V9.3281c0-.3102.2576-.5625.5742-.5625s.5742.2523.5742.5625v3.3047h1.1953c.2974 0 .5392.2314.5392.5156z"/></svg>"#,
    ),
    (
        NOTION_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="black"><path d="M4.459 4.208c.746.606 1.026.56 2.428.466l13.215-.793c.28 0 .047-.28-.046-.326L17.86 1.968c-.42-.326-.981-.7-2.055-.607L3.01 2.295c-.466.046-.56.28-.374.466zm.793 3.08v13.904c0 .747.373 1.027 1.214.98l14.523-.84c.841-.046.935-.56.935-1.167V6.354c0-.606-.233-.933-.748-.887l-15.177.887c-.56.047-.747.327-.747.933zm14.337.745c.093.42 0 .84-.42.888l-.7.14v10.264c-.608.327-1.168.514-1.635.514-.748 0-.935-.234-1.495-.933l-4.577-7.186v6.952L12.21 19s0 .84-1.168.84l-3.222.186c-.093-.186 0-.653.327-.746l.84-.233V9.854L7.822 9.76c-.094-.42.14-1.026.793-1.073l3.456-.233 4.764 7.279v-6.44l-1.215-.139c-.093-.514.28-.887.747-.933zM1.936 1.035l13.31-.98c1.634-.14 2.055-.047 3.082.7l4.249 2.986c.7.513.934.653.934 1.213v16.378c0 1.026-.373 1.634-1.68 1.726l-15.458.934c-.98.047-1.448-.093-1.962-.747l-3.129-4.06c-.56-.747-.793-1.306-.793-1.96V2.667c0-.839.374-1.54 1.447-1.632z"/></svg>"#,
    ),
    (
        TODOIST_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="black"><path d="M21 0H3C1.35 0 0 1.35 0 3v3.858s3.854 2.24 4.098 2.38c.31.18.694.177 1.004 0 .26-.147 8.02-4.608 8.136-4.675.279-.161.58-.107.748-.01.164.097.606.348.84.48.232.134.221.502.013.622l-9.712 5.59c-.346.2-.69.204-1.048.002C3.478 10.907.998 9.463 0 8.882v2.02l4.098 2.38c.31.18.694.177 1.004 0 .26-.147 8.02-4.609 8.136-4.676.279-.16.58-.106.748-.008.164.096.606.347.84.48.232.133.221.5.013.62-.208.121-9.288 5.346-9.712 5.59-.346.2-.69.205-1.048.002C3.478 14.951.998 13.506 0 12.926v2.02l4.098 2.38c.31.18.694.177 1.004 0 .26-.147 8.02-4.609 8.136-4.676.279-.16.58-.106.748-.009.164.097.606.348.84.48.232.133.221.502.013.622l-9.712 5.59c-.346.199-.69.204-1.048.001C3.478 18.994.998 17.55 0 16.97V21c0 1.65 1.35 3 3 3h18c1.65 0 3-1.35 3-3V3c0-1.65-1.35-3-3-3z"/></svg>"#,
    ),
    (
        SCRIPT_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8.5 7L3.5 12l5 5M15.5 7l5 5-5 5"/></svg>"#,
    ),
    (
        TELEGRAM_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="black" d="M11.944 0A12 12 0 0 0 0 12a12 12 0 0 0 12 12 12 12 0 0 0 12-12A12 12 0 0 0 12 0a12 12 0 0 0-.056 0zm4.962 7.224c.1-.002.321.023.465.14a.506.506 0 0 1 .171.325c.016.093.036.306.02.472-.18 1.898-.962 6.502-1.36 8.627-.168.9-.499 1.201-.82 1.23-.696.065-1.225-.46-1.9-.902-1.056-.693-1.653-1.124-2.678-1.8-1.185-.78-.417-1.21.258-1.91.177-.184 3.247-2.977 3.307-3.23.007-.032.014-.15-.056-.212s-.174-.041-.249-.024c-.106.024-1.793 1.14-5.061 3.345-.48.33-.913.49-1.302.48-.428-.008-1.252-.241-1.865-.44-.752-.245-1.349-.374-1.297-.789.027-.216.325-.437.893-.663 3.498-1.524 5.83-2.529 6.998-3.014 3.332-1.386 4.025-1.627 4.476-1.635z"/></svg>"#,
    ),
    (
        DISCORD_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="black" d="M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z"/></svg>"#,
    ),
    (
        SLACK_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="black" d="M5.042 15.165a2.528 2.528 0 0 1-2.52 2.523A2.528 2.528 0 0 1 0 15.165a2.527 2.527 0 0 1 2.522-2.52h2.52v2.52zM6.313 15.165a2.527 2.527 0 0 1 2.521-2.52 2.527 2.527 0 0 1 2.521 2.52v6.313A2.528 2.528 0 0 1 8.834 24a2.528 2.528 0 0 1-2.521-2.522v-6.313zM8.834 5.042a2.528 2.528 0 0 1-2.521-2.52A2.528 2.528 0 0 1 8.834 0a2.528 2.528 0 0 1 2.521 2.522v2.52H8.834zM8.834 6.313a2.528 2.528 0 0 1 2.521 2.521 2.528 2.528 0 0 1-2.521 2.521H2.522A2.528 2.528 0 0 1 0 8.834a2.528 2.528 0 0 1 2.522-2.521h6.312zM18.956 8.834a2.528 2.528 0 0 1 2.522-2.521A2.528 2.528 0 0 1 24 8.834a2.528 2.528 0 0 1-2.522 2.521h-2.522V8.834zM17.688 8.834a2.528 2.528 0 0 1-2.523 2.521 2.527 2.527 0 0 1-2.52-2.521V2.522A2.527 2.527 0 0 1 15.165 0a2.528 2.528 0 0 1 2.523 2.522v6.312zM15.165 18.956a2.528 2.528 0 0 1 2.523 2.522A2.528 2.528 0 0 1 15.165 24a2.527 2.527 0 0 1-2.52-2.522v-2.522h2.52zM15.165 17.688a2.527 2.527 0 0 1-2.52-2.523 2.526 2.526 0 0 1 2.52-2.52h6.313A2.527 2.527 0 0 1 24 15.165a2.528 2.528 0 0 1-2.522 2.523h-6.313z"/></svg>"#,
    ),
    (
        ERROR_ICON,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="8.5"/><path d="M12 7.5v5.5M12 16.3v.2"/></svg>"##,
    ),
    (
        OPEN_ICON,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 4.5h5.5V10"/><path d="M19.5 4.5 11 13"/><path d="M17.5 13.5v4a2 2 0 0 1-2 2h-9a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2h4"/></svg>"##,
    ),
    (
        COPY_ICON,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5V6.5a2 2 0 0 0-2-2h-7a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h2"/></svg>"##,
    ),
    (
        EYE_ICON,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12s3.6-6.5 10-6.5S22 12 22 12s-3.6 6.5-10 6.5S2 12 2 12z"/><circle cx="12" cy="12" r="2.6" fill="black"/></svg>"##,
    ),
    (
        EYE_OFF_ICON,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12s3.6-6.5 10-6.5S22 12 22 12s-3.6 6.5-10 6.5S2 12 2 12z"/><circle cx="12" cy="12" r="2.6" fill="black"/><path d="M4 3.5l16 17"/></svg>"##,
    ),
    (
        DECLINED_ICON,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="8.5"/><path d="M9 9l6 6M15 9l-6 6"/></svg>"##,
    ),
    (
        RESULT_ICON,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3.5" y="4.5" width="17" height="15" rx="2.5"/><path d="M7.5 10l3 2-3 2M13 15h3.5"/></svg>"##,
    ),
    (
        THINKING_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 28 6" fill="black"><circle cx="3" cy="3" r="3"/><circle cx="14" cy="3" r="3"/><circle cx="25" cy="3" r="3"/></svg>"#,
    ),
    (
        SPINNER_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.2" stroke-linecap="round"><path d="M12 3a9 9 0 1 0 9 9"/></svg>"#,
    ),
    (
        MAXIMIZE_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linejoin="round"><rect x="6" y="6" width="12" height="12" rx="2"/></svg>"#,
    ),
    (
        RESTORE_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linejoin="round"><rect x="5" y="9" width="10" height="10" rx="2"/><path d="M9 9V7a2 2 0 0 1 2-2h6a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2h-2"/></svg>"#,
    ),
    (
        BACK_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 12H5M11 6l-6 6 6 6"/></svg>"#,
    ),
    (
        SEARCH_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><circle cx="11" cy="11" r="6.5"/><path d="M16 16l4.5 4.5"/></svg>"#,
    ),
    (
        CHEVRON_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 9l6 6 6-6"/></svg>"#,
    ),
    (
        CHEVRON_RIGHT_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 6l6 6-6 6"/></svg>"#,
    ),
    (
        CHEVRON_UP_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 15l6-6 6 6"/></svg>"#,
    ),
    (
        REFRESH_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 11a8 8 0 1 0-2.3 5.7"/><path d="M20 4v7h-7"/></svg>"#,
    ),
    (
        SLIDERS_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round"><path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/></svg>"#,
    ),
    (
        CHIP_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="6" y="6" width="12" height="12" rx="2"/><path d="M10 10h4v4h-4z"/><path d="M9.5 3v3M14.5 3v3M9.5 18v3M14.5 18v3M3 9.5h3M3 14.5h3M18 9.5h3M18 14.5h3"/></svg>"#,
    ),
    (
        BUBBLE_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M5 5h14a1.5 1.5 0 0 1 1.5 1.5v9a1.5 1.5 0 0 1-1.5 1.5h-7l-4.5 3.5V17H5a1.5 1.5 0 0 1-1.5-1.5v-9A1.5 1.5 0 0 1 5 5z"/><path d="M8 10h8M8 13h5"/></svg>"#,
    ),
    (
        RUNNER_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="6.5" cy="6.5" r="2.5"/><circle cx="17.5" cy="6.5" r="2.5"/><circle cx="12" cy="17.5" r="2.5"/><path d="M9 6.5h6M8 9l2.5 6M16 9l-2.5 6"/></svg>"#,
    ),
    (
        CLAUDE_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4.709 15.955l4.72-2.647.08-.23-.08-.128H9.2l-.79-.048-2.698-.073-2.339-.097-2.266-.122-.571-.121L0 11.784l.055-.352.48-.321.686.06 1.52.103 2.278.158 1.652.097 2.449.255h.389l.055-.157-.134-.098-.103-.097-2.358-1.596-2.552-1.688-1.336-.972-.724-.491-.364-.462-.158-1.008.656-.722.881.06.225.061.893.686 1.908 1.476 2.491 1.833.365.304.145-.103.019-.073-.164-.274-1.355-2.446-1.446-2.49-.644-1.032-.17-.619a2.97 2.97 0 01-.104-.729L6.283.134 6.696 0l.996.134.42.364.62 1.414 1.002 2.229 1.555 3.03.456.898.243.832.091.255h.158V9.01l.128-1.706.237-2.095.23-2.695.08-.76.376-.91.747-.492.584.28.48.685-.067.444-.286 1.851-.559 2.903-.364 1.942h.212l.243-.242.985-1.306 1.652-2.064.73-.82.85-.904.547-.431h1.033l.76 1.129-.34 1.166-1.064 1.347-.881 1.142-1.264 1.7-.79 1.36.073.11.188-.02 2.856-.606 1.543-.28 1.841-.315.833.388.091.395-.328.807-1.969.486-2.309.462-3.439.813-.042.03.049.061 1.549.146.662.036h1.622l3.02.225.79.522.474.638-.079.485-1.215.62-1.64-.389-3.829-.91-1.312-.329h-.182v.11l1.093 1.068 2.006 1.81 2.509 2.33.127.578-.322.455-.34-.049-2.205-1.657-.851-.747-1.926-1.62h-.128v.17l.444.649 2.345 3.521.122 1.08-.17.353-.608.213-.668-.122-1.374-1.925-1.415-2.167-1.143-1.943-.14.08-.674 7.254-.316.37-.729.28-.607-.461-.322-.747.322-1.476.389-1.924.315-1.53.286-1.9.17-.632-.012-.042-.14.018-1.434 1.967-2.18 2.945-1.726 1.845-.414.164-.717-.37.067-.662.401-.589 2.388-3.036 1.44-1.882.93-1.086-.006-.158h-.055L4.132 18.56l-1.13.146-.487-.456.061-.746.231-.243 1.908-1.312-.006.006z"/></svg>"#,
    ),
    (
        CODEX_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill-rule="evenodd" clip-rule="evenodd" d="M8.086.457a6.105 6.105 0 013.046-.415c1.333.153 2.521.72 3.564 1.7a.117.117 0 00.107.029c1.408-.346 2.762-.224 4.061.366l.063.03.154.076c1.357.703 2.33 1.77 2.918 3.198.278.679.418 1.388.421 2.126a5.655 5.655 0 01-.18 1.631.167.167 0 00.04.155 5.982 5.982 0 011.578 2.891c.385 1.901-.01 3.615-1.183 5.14l-.182.22a6.063 6.063 0 01-2.934 1.851.162.162 0 00-.108.102c-.255.736-.511 1.364-.987 1.992-1.199 1.582-2.962 2.462-4.948 2.451-1.583-.008-2.986-.587-4.21-1.736a.145.145 0 00-.14-.032c-.518.167-1.04.191-1.604.185a5.924 5.924 0 01-2.595-.622 6.058 6.058 0 01-2.146-1.781c-.203-.269-.404-.522-.551-.821a7.74 7.74 0 01-.495-1.283 6.11 6.11 0 01-.017-3.064.166.166 0 00.008-.074.115.115 0 00-.037-.064 5.958 5.958 0 01-1.38-2.202 5.196 5.196 0 01-.333-1.589 6.915 6.915 0 01.188-2.132c.45-1.484 1.309-2.648 2.577-3.493.282-.188.55-.334.802-.438.286-.12.573-.22.861-.304a.129.129 0 00.087-.087A6.016 6.016 0 015.635 2.31C6.315 1.464 7.132.846 8.086.457zm-.804 7.85a.848.848 0 00-1.473.842l1.694 2.965-1.688 2.848a.849.849 0 001.46.864l1.94-3.272a.849.849 0 00.007-.854l-1.94-3.393zm5.446 6.24a.849.849 0 000 1.695h4.848a.849.849 0 000-1.696h-4.848z"/></svg>"#,
    ),
    (
        OPENCODE_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 300"><g transform="translate(30 0)"><path fill="black" fill-opacity="0.2" d="M180 240H60V120H180V240Z"/><path fill="black" d="M180 60H60V240H180V60ZM240 300H0V0H240V300Z"/></g></svg>"#,
    ),
    (
        PI_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 800"><path fill="black" d="M165.29 165.29H517.36V400H400V282.65H165.29Z"/><path fill="black" d="M165.29 282.65H282.65V400H400V517.36H282.65V634.72H165.29Z"/><path fill="black" d="M517.36 400H634.72V634.72H517.36Z"/></svg>"#,
    ),
    (
        NOTEBOOK_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M6.5 3.5h11a1.5 1.5 0 0 1 1.5 1.5v14a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 5 19V5a1.5 1.5 0 0 1 1.5-1.5z"/><path d="M9 3.5v17M12 8h4M12 11.5h4"/></svg>"#,
    ),
    (
        SCREEN_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3.5" y="4.5" width="17" height="11.5" rx="1.5"/><path d="M9 20h6M12 16v4"/></svg>"#,
    ),
    (
        TRASH_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h16"/><path d="M9 7V4h6v3"/><path d="M6 7l1 13h10l1-13"/><path d="M10 11v6M14 11v6"/></svg>"#,
    ),
    (
        CLOSE_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><path d="M6 6l12 12M18 6L6 18"/></svg>"#,
    ),
    (
        MINIMIZE_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><path d="M6 12h12"/></svg>"#,
    ),
    (
        LOCK_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="11" width="16" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/></svg>"#,
    ),
    (
        PENCIL_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15.5 4.5l4 4L8.5 19.5 4 20l.5-4.5 11-11z"/><path d="M13.5 6.5l4 4"/></svg>"#,
    ),
    (
        CHECK_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 8.5l3 3 6-7"/></svg>"#,
    ),
    (
        CLOCK_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="13" r="7.5"/><path d="M12 9.5V13l2.5 2M5 5.5l2.5-2M19 5.5l-2.5-2"/></svg>"#,
    ),
    (
        GLOBE_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2"><circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.6 2.4 3.8 5.2 3.8 8.5s-1.2 6.1-3.8 8.5c-2.6-2.4-3.8-5.2-3.8-8.5s1.2-6.1 3.8-8.5z"/></svg>"#,
    ),
    (
        FOLDER_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.2" stroke-linejoin="round"><path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2.5h7a2 2 0 0 1 2 2v7.5a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/></svg>"#,
    ),
    (
        PLUG_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M9 3.5V8M15 3.5V8"/><path d="M6.5 8h11v2.5a5.5 5.5 0 0 1-11 0V8z"/><path d="M12 16v4.5"/></svg>"#,
    ),
    (
        PLUS_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><path d="M12 5v14M5 12h14"/></svg>"#,
    ),
    (
        GITHUB_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="black"><path d="M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12"/></svg>"#,
    ),
    (
        FIRECRAWL_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="black"><path d="M18.183 7.67c-.939.278-1.647.905-2.166 1.586-.11.146-.343.036-.299-.143.993-4.058-.318-7.432-4.407-9.092a.272.272 0 00-.368.317C12.803 7.76 4.98 7.135 5.969 15.55a.17.17 0 01-.266.159c-.37-.265-.784-.817-1.068-1.205a.17.17 0 00-.302.054A8.631 8.631 0 004 16.9a8.43 8.43 0 003.843 7.07c.133.086.303-.038.258-.189a4.533 4.533 0 01-.133-2.041c.097-.637.32-1.244.694-1.797 1.283-1.914 3.854-3.763 3.443-6.273-.026-.16.162-.264.281-.155 1.812 1.645 2.17 3.858 1.873 5.844-.026.172.192.264.302.129.277-.345.615-.647.983-.875a.17.17 0 01.25.088c.204.592.508 1.148.796 1.704a4.528 4.528 0 01.307 3.375.17.17 0 00.257.192A8.43 8.43 0 0021 16.9a8.746 8.746 0 00-.524-2.98c-.718-1.982-2.54-3.47-2.08-6.053a.17.17 0 00-.213-.195z"/></svg>"#,
    ),
    (
        CONTEXT7_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="5 5 18 18" fill="black"><path d="M10.5724 15.2565C10.5724 17.5025 9.6613 19.3778 8.17805 21.1047H11.6319L11.6319 22.7786H6.33459V21.1895C7.95557 19.3566 8.58065 17.8628 8.58065 15.2565L10.5724 15.2565Z"/><path d="M17.4276 15.2565C17.4276 17.5025 18.3387 19.3778 19.822 21.1047H16.3681V22.7786H21.6654V21.1895C20.0444 19.3566 19.4194 17.8628 19.4194 15.2565H17.4276Z"/><path d="M10.5724 12.7435C10.5724 10.4975 9.66131 8.62224 8.17807 6.89532L11.6319 6.89532V5.22137L6.33461 5.22137V6.81056C7.95558 8.64343 8.58066 10.1373 8.58066 12.7435L10.5724 12.7435Z"/><path d="M17.4276 12.7435C17.4276 10.4975 18.3387 8.62224 19.822 6.89532L16.3681 6.89532L16.3681 5.22138L21.6654 5.22138V6.81056C20.0444 8.64343 19.4194 10.1373 19.4194 12.7435H17.4276Z"/></svg>"#,
    ),
    (
        LINEAR_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="black"><path d="M2.886 4.18A11.982 11.982 0 0 1 11.99 0C18.624 0 24 5.376 24 12.009c0 3.64-1.62 6.903-4.18 9.105L2.887 4.18ZM1.817 5.626l16.556 16.556c-.524.33-1.075.62-1.65.866L.951 7.277c.247-.575.537-1.126.866-1.65ZM.322 9.163l14.515 14.515c-.71.172-1.443.282-2.195.322L0 11.358a12 12 0 0 1 .322-2.195Zm-.17 4.862 9.823 9.824a12.02 12.02 0 0 1-9.824-9.824Z"/></svg>"#,
    ),
    (
        ATLASSIAN_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="black"><path d="M7.12 11.084a.683.683 0 00-1.16.126L.075 22.974a.703.703 0 00.63 1.018h8.19a.678.678 0 00.63-.39c1.767-3.65.696-9.203-2.406-12.52zM11.434.386a15.515 15.515 0 00-.906 15.317l3.95 7.9a.703.703 0 00.628.388h8.19a.703.703 0 00.63-1.017L12.63.38a.664.664 0 00-1.196.006z"/></svg>"#,
    ),
    (
        AIRTABLE_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="black"><path d="M11.992 1.966c-.434 0-.87.086-1.28.257L1.779 5.917c-.503.208-.49.908.012 1.116l8.982 3.558a3.266 3.266 0 0 0 2.454 0l8.982-3.558c.503-.196.503-.908.012-1.116l-8.957-3.694a3.255 3.255 0 0 0-1.272-.257zM23.4 8.056a.589.589 0 0 0-.222.045l-10.012 3.877a.612.612 0 0 0-.38.564v8.896a.6.6 0 0 0 .821.552L23.62 18.1a.583.583 0 0 0 .38-.551V8.653a.6.6 0 0 0-.6-.596zM.676 8.095a.644.644 0 0 0-.48.19C.086 8.396 0 8.53 0 8.69v8.355c0 .442.515.737.908.54l6.27-3.006.307-.147 2.969-1.436c.466-.22.43-.908-.061-1.092L.883 8.138a.57.57 0 0 0-.207-.044z"/></svg>"#,
    ),
    (
        MONDAY_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 -50 256 256" fill="black"><path d="M31.846 153.489a31.97 31.97 0 0 1-27.86-16.167a30.91 30.91 0 0 1 .875-31.823l57.373-90.096A31.99 31.99 0 0 1 90.556.015a31.93 31.93 0 0 1 27.41 16.896c5.349 10.113 4.68 22.28-1.725 31.774L58.904 138.78a31.98 31.98 0 0 1-27.058 14.709"/><path d="M130.256 153.488c-11.572 0-22.22-6.187-27.812-16.13a30.81 30.81 0 0 1 .875-31.737l57.264-89.89A31.94 31.94 0 0 1 188.93.016c11.669.255 22.244 6.782 27.592 16.993a30.81 30.81 0 0 1-2.066 31.92l-57.252 89.889a31.93 31.93 0 0 1-26.948 14.671"/><ellipse cx="226.466" cy="125.324" rx="29.538" ry="28.918"/></svg>"#,
    ),
    (
        MIRO_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="black"><path d="M17.392 0H13.9L17 4.808 10.444 0H6.949l3.102 6.3L3.494 0H0l3.05 8.131L0 24h3.494L10.05 6.985 6.949 24h3.494L17 5.494 13.899 24h3.493L24 3.672 17.392 0z"/></svg>"#,
    ),
    (
        ZAPIER_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" fill="black"><path d="M128.08 0c7.231.013 14.343.624 21.256 1.78V76.3l52.831-52.696a128.425 128.425 0 0 1 16.34 13.789a128.468 128.468 0 0 1 13.84 16.312L179.513 106.4h74.715A127.58 127.58 0 0 1 256 127.587v.173c0 7.226-.613 14.306-1.772 21.2H179.5l52.847 52.682a129.615 129.615 0 0 1-13.824 16.312h-.015a128.254 128.254 0 0 1-16.326 13.789l-52.846-52.696v74.52a130.321 130.321 0 0 1-21.243 1.781h-.186a130.26 130.26 0 0 1-21.23-1.78v-74.52l-52.831 52.695a128.401 128.401 0 0 1-30.18-30.1L76.5 148.96H1.785A126.984 126.984 0 0 1 0 127.72v-.371c.012-1.875.135-4.166.311-6.536l.055-.713c.522-6.671 1.419-13.7 1.419-13.7H76.5L23.666 53.705a126.265 126.265 0 0 1 13.81-16.286l.026-.026a127.746 127.746 0 0 1 16.344-13.789L106.677 76.3V1.78A130.278 130.278 0 0 1 127.933 0h.147Zm-.013 95.76h-.122a76.718 76.718 0 0 0-27.034 4.902a76.662 76.662 0 0 0-4.915 26.952v.12a76.383 76.383 0 0 0 4.927 26.951a76.608 76.608 0 0 0 27.022 4.902h.122c9.51 0 18.617-1.74 27.022-4.902a76.146 76.146 0 0 0 4.915-26.952v-.12c0-9.484-1.747-18.57-4.915-26.951a76.614 76.614 0 0 0-27.022-4.902Z"/></svg>"#,
    ),
    (
        EXA_ICON,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="black"><path fill-rule="evenodd" d="M3 0h19v1.791L13.892 12 22 22.209V24H3V0zm9.62 10.348l6.589-8.557H6.03l6.59 8.557zM5.138 3.935v7.17h5.52l-5.52-7.17zm5.52 8.96h-5.52v7.17l5.52-7.17zM6.03 22.21l6.59-8.557 6.589 8.557H6.03z"/></svg>"#,
    ),
];
const GEAR: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.08a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.08a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>"#;

/// The acorn in its light colors, `height` pixels tall, as an SVG.
pub(crate) fn acorn_svg(height: f32) -> String {
    acorn_in(LOGO.0, height)
}

fn acorn_in(colors: Logo, height: f32) -> String {
    ACORN
        .replace(
            "{width}",
            &format!("{}", height * ACORN_WIDTH / ACORN_HEIGHT),
        )
        .replace("{height}", &format!("{height}"))
        .replace("{cap}", &css(colors.cap))
        .replace("{nut}", &css(colors.nut))
}

pub(crate) fn css(color: Rgba) -> String {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02X}{:02X}{:02X}",
        channel(color.r),
        channel(color.g),
        channel(color.b)
    )
}

const ACORN_WIDTH: f32 = 176.;
const ACORN_HEIGHT: f32 = 196.;
const ACORN: &str = include_str!("acorn.svg");

/// A `caption` line that leads somewhere else in the settings: the words before the link, the
/// link in `text` underlined, and the words after. `id` names the link for tests.
pub(crate) fn link_line(
    theme: &Theme,
    id: &'static str,
    words: [&'static str; 3],
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Spaced {
    let [before, link, after] = words;
    spaced::words()
        .text_xs()
        .text_color(theme.muted)
        .when(!before.is_empty(), |line| line.child(before))
        .child(
            div()
                .flex()
                .child(
                    div()
                        .id(id)
                        .debug_selector(move || id.to_owned())
                        .text_color(theme.text)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .underline()
                        .cursor_pointer()
                        .child(link)
                        .in_tab_order(theme)
                        .on_click(on_click),
                )
                .child(after),
        )
}

/// The assistant thinking before its first word: three `muted` dots breathing with
/// `motion.working`. It goes in the assistant's bubble wherever that bubble stands. In the main
/// button its dots take the button's colors and stand for the words while the button waits.
pub(crate) fn thinking(
    color: impl Into<gpui::Hsla>,
    id: impl Into<gpui::ElementId>,
) -> gpui::AnimationElement<Div> {
    div()
        .flex()
        .items_center()
        .h(px(21.))
        .child(
            svg()
                .path(THINKING_ICON)
                .w(px(28.))
                .h(px(6.))
                .text_color(color.into()),
        )
        .with_animation(
            id,
            WORKING.animation().repeat().with_easing(|t| t),
            |dots, progress| dots.opacity(breath(progress)),
        )
}

/// Text that wraps only between words. GPUI breaks Korean between any two syllables, so each
/// word is laid out on its own and lines break at the spaces. Runs of spaces and indentation keep
/// their width. A word wider than the line still wraps inside itself.
pub(crate) fn prose(text: &str) -> Div {
    prose_in(text, None)
}

/// [`prose`] whose words `pen` draws, so the owner can select them, when there is one.
pub(crate) fn prose_in(text: &str, pen: Option<&Pen>) -> Div {
    div()
        .flex()
        .flex_col()
        .children(text.split('\n').map(|paragraph| {
            let paragraph = paragraph.replace('\t', "    ");
            if paragraph.trim().is_empty() {
                return div().h(px(10.)).into_any_element();
            }
            let words = words_keeping_spaces(&paragraph);
            let last = words.len().saturating_sub(1);
            spaced::words()
                .children(words.into_iter().enumerate().map(|(n, word)| {
                    placed(match pen {
                        Some(pen) => {
                            let joint = if n == 0 { Joint::Newline } else { Joint::Space };
                            pen.word(word, joint, n < last)
                        }
                        None => div().min_w_0().child(SharedString::from(word)),
                    })
                }))
                .into_any_element()
        }))
}

/// A link to a page outside the windows, which opens in the system's browser. It reads in `text`
/// with a line under it, so it stands out of `muted` words around it.
pub(crate) fn link(
    theme: &Theme,
    id: impl Into<SharedString>,
    shown: impl Into<SharedString>,
    page: impl Into<SharedString>,
) -> Stateful<Div> {
    let id = id.into();
    let selector = id.clone();
    let page = page.into();
    div()
        .id(id)
        .debug_selector(move || selector.to_string())
        .rounded_sm()
        .text_color(theme.text)
        .underline()
        .cursor_pointer()
        .hover(|link| link.bg(theme.bubble))
        .child(shown.into())
        .in_tab_order(theme)
        .on_click(move |_, _, cx| cx.open_url(&page))
}

/// [`prose`] for [`Linked`] words: each page they name is a [`link`], and a link stays on one
/// line with the words it touches, such as a particle after it. Each link's id is `key`, then
/// `-link-` and its place among the links.
pub(crate) fn linked(theme: &Theme, key: &str, bits: Linked) -> Spaced {
    let mut links = 0;
    spaced::words().children(units(bits).into_iter().map(|unit| {
        placed(
            div()
                .min_w_0()
                .flex()
                .children(unit.into_iter().map(|bit| match bit.page() {
                    None => SharedString::new_static(shown(bit)).into_any_element(),
                    Some(page) => {
                        let id = format!("{key}-link-{links}");
                        links += 1;
                        link(theme, id, shown(bit), page).into_any_element()
                    }
                })),
        )
    }))
}

fn shown(bit: Bit) -> &'static str {
    match bit {
        Bit::Said(words) | Bit::Address(words) => words,
        Bit::Named { shown, .. } => shown,
    }
}

fn units(bits: &[Bit]) -> Vec<Vec<Bit>> {
    let mut units = Vec::new();
    let mut unit = Vec::new();
    for &bit in bits {
        let Bit::Said(words) = bit else {
            unit.push(bit);
            continue;
        };
        for (n, word) in words.split(' ').enumerate() {
            if n > 0 && !unit.is_empty() {
                units.push(std::mem::take(&mut unit));
            }
            if !word.is_empty() {
                unit.push(Bit::Said(word));
            }
        }
    }
    if !unit.is_empty() {
        units.push(unit);
    }
    units
}

pub(in crate::window) fn words_keeping_spaces(paragraph: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut spaces = 0;
    for piece in paragraph.trim_end().split(' ') {
        if piece.is_empty() {
            spaces += 1;
        } else {
            words.push(format!("{}{piece}", " ".repeat(spaces)));
            spaces = 0;
        }
    }
    words
}

/// The font the windows write in. It has a regular and a bold weight, so semibold text draws
/// bold and medium text draws regular.
pub(crate) const FONT: &str = "Kakao Small Sans";

/// The files of [`FONT`], which the windows load before they open.
pub(crate) const FONT_FILES: [&[u8]; 2] = [
    include_bytes!("../../fonts/KakaoSmallSans-Regular.ttf"),
    include_bytes!("../../fonts/KakaoSmallSans-Bold.ttf"),
];

/// [`FONT`] with its ligatures off, so `->` and `:-D` stay as typed.
pub(crate) fn typeface() -> Font {
    Font {
        family: FONT.into(),
        features: FontFeatures(Arc::new(vec![
            (String::from("liga"), 0),
            (String::from("calt"), 0),
        ])),
        fallbacks: None,
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
    }
}

/// The fixed-width font for code and commands. GPUI looks fonts up by family name, so a generic
/// name such as `monospace` falls back to the proportional font.
#[cfg(target_os = "macos")]
pub(crate) const MONO: &str = "Menlo";
/// The fixed-width font for code and commands. GPUI looks fonts up by family name, so a generic
/// name such as `monospace` falls back to the proportional font.
#[cfg(target_os = "windows")]
pub(crate) const MONO: &str = "Consolas";
/// The fixed-width font for code and commands. GPUI looks fonts up by family name, so a generic
/// name such as `monospace` falls back to the proportional font.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) const MONO: &str = "DejaVu Sans Mono";

#[cfg(test)]
#[path = "parts.test.rs"]
mod tests;

/// A small card that shows lines of text while the pointer rests on what it explains.
pub(crate) struct Tip {
    lines: Vec<SharedString>,
}

impl Tip {
    fn shown(&self, window: &Window) -> &[SharedString] {
        if modal::is_open(window) {
            &[]
        } else {
            &self.lines
        }
    }
}

impl Render for Tip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if self.shown(window).is_empty() {
            return div();
        }
        let theme = Theme::of(window);
        div()
            .debug_selector(|| String::from("tooltip"))
            .flex()
            .flex_col()
            .gap_0p5()
            .max_w(px(TOOLTIP))
            .px_2()
            .py_1p5()
            .rounded_md()
            .bg(theme.canvas)
            .lifted(&theme)
            .text_color(theme.text)
            .text_xs()
            .children(self.lines.clone())
    }
}

/// How wide and tall an icon button is.
pub(crate) const ICON_BUTTON_SIDE: f32 = 28.;
/// How wide and tall the icon in an icon button is.
pub(crate) const ICON_BUTTON_ICON: f32 = 16.;

/// A `muted` icon flat on what it sits on that shows `bubble` under the pointer and names what
/// it does in a tooltip.
pub(crate) fn icon_button(
    id: &'static str,
    icon: &'static str,
    name: &'static str,
    theme: &Theme,
) -> Stateful<Div> {
    inked_icon_button(id, icon, name, theme.muted, theme)
}

/// An icon button like [`icon_button`] whose icon is drawn in `ink`.
pub(crate) fn inked_icon_button(
    id: &'static str,
    icon: &'static str,
    name: &'static str,
    ink: Rgba,
    theme: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(ICON_BUTTON_SIDE))
        .rounded_md()
        .cursor_pointer()
        .hover(|button| button.bg(theme.bubble))
        .tooltip(tip(vec![SharedString::new_static(name)]))
        .child(svg().path(icon).size(px(ICON_BUTTON_ICON)).text_color(ink))
}

/// An icon button with no fill: its `muted` icon takes the text color under the pointer, for
/// a button that sits inside a field, such as the composer's.
pub(crate) fn glyph_button(
    id: &'static str,
    icon: &'static str,
    name: &'static str,
    theme: &Theme,
) -> Stateful<Div> {
    let text = theme.text;
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .group(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(ICON_BUTTON_SIDE))
        .cursor_pointer()
        .tooltip(tip(vec![SharedString::new_static(name)]))
        .child(
            svg()
                .path(icon)
                .size(px(ICON_BUTTON_ICON))
                .text_color(theme.muted)
                .group_hover(id, move |icon| icon.text_color(text)),
        )
}

/// A tooltip that shows `lines`, one under another.
pub(crate) fn tip(lines: Vec<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| {
        AnyView::from(cx.new(|_| Tip {
            lines: lines.clone(),
        }))
    }
}
