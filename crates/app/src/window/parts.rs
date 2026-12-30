use std::f32::consts::TAU;
use std::sync::Arc;
use std::time::Duration;

use dotori_http::WebAddress;
use dotori_http::WebPage;
use gpui::Animation;
use gpui::AnimationElement;
use gpui::AnimationExt;
use gpui::AnyElement;
use gpui::AnyView;
use gpui::App;
use gpui::ClipboardItem;
use gpui::Context;
use gpui::Div;
use gpui::ElementId;
use gpui::Font;
use gpui::FontFeatures;
use gpui::FontStyle;
use gpui::FontWeight;
use gpui::Pixels;
use gpui::Rems;
use gpui::Rgba;
use gpui::SharedString;
use gpui::Stateful;
use gpui::Svg;
use gpui::Task;
use gpui::TextRun;
use gpui::Transformation;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::radians;
use gpui::svg;

use crate::character::Character;
use crate::window::figure::Moves;
use crate::window::figure::figure;
use crate::window::focus::TabStopExt;
use crate::window::hug::placed;
use crate::window::icons::CHECK_ICON;
use crate::window::icons::COPY_ICON;
use crate::window::icons::LOCK_ICON;
use crate::window::icons::OPEN_ICON;
use crate::window::icons::PLUS_ICON;
use crate::window::icons::SPINNER_ICON;
use crate::window::icons::THINKING_ICON;
use crate::window::line::Shortened;
use crate::window::line::line;
use crate::window::line::whole_width;
use crate::window::modal;
use crate::window::motion::CROSS_FADE;
use crate::window::motion::SPIN;
use crate::window::motion::WORKING;
use crate::window::motion::breath;
use crate::window::select::Joint;
use crate::window::select::Pen;
use crate::window::spaced;
use crate::window::spaced::Spaced;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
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
/// nothing in words; the check after a click is its answer. Under the pointer it shows `under`,
/// which stands out from what the button sits on.
pub(crate) fn copy_button(
    theme: &Theme,
    id: impl Into<SharedString>,
    copied: bool,
    turned: bool,
    button: f32,
    icon: f32,
    under: Rgba,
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
        .hover(move |copy| copy.bg(under))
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
    /// The address the browser opens, for a value that is one.
    pub(crate) opens: Option<&'a WebAddress>,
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
    let opens = value.opens.cloned();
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
        .children(opens.map(|opened| {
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
                .on_click(move |_, _, cx| open_web(&opened, cx))
        }))
}

/// Opens `page` in the system's browser. An address a server, a page or a model named reaches
/// the browser only through here, as a checked web page, so it can never start another
/// program the way a `file:` or `search-ms:` address would.
pub(crate) fn open_web(page: impl Into<WebPage>, cx: &App) {
    cx.open_url(page.into().as_str());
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
            theme.bubble,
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

/// A card on dotori's side of the conversation. It can only be made here, and it places itself:
/// drawn, it takes the whole column whatever it holds, and its width, least and most width are
/// set last, so no kind of card can come out at a width of its own.
pub(crate) struct Card(Div);

/// A card filled with `fill`: a column of parts with the room, corners and shadow every card
/// shares. A card that needs more room or another edge restyles this one.
pub(crate) fn card(theme: &Theme, fill: impl Into<gpui::Hsla>) -> Card {
    Card(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .py_3()
            .rounded_xl()
            .bg(fill.into())
            .lifted(theme),
    )
}

impl Styled for Card {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.0.style()
    }
}

impl ParentElement for Card {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.0.extend(elements);
    }
}

impl InteractiveElement for Card {
    fn interactivity(&mut self) -> &mut gpui::Interactivity {
        self.0.interactivity()
    }
}

impl IntoElement for Card {
    type Element = Div;

    fn into_element(self) -> Div {
        self.0.w_full().min_w_full().max_w_full()
    }
}

/// One field of a card: its name in small muted letters, and what it holds under it at the
/// card's left edge. Every card names what it shows this way, so a short name never leaves its
/// value standing apart, wherever the card is.
pub(crate) fn field(theme: &Theme, label: impl Into<SharedString>, value: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_xs().text_color(theme.muted).child(label.into()))
        .child(value)
}

const PC_WIDTH: f32 = 160.;

/// The title of a card, with the name of the PC its work runs on beside it, if it runs on one.
/// The debug selectors of the two are `title` and `pc` between the card's kind and id.
pub(crate) fn titled(
    theme: &Theme,
    (kind, id): (&str, &str),
    title: impl IntoElement,
    pc: Option<&str>,
) -> Div {
    let named = |part: &str| format!("{kind}-{part}-{id}");
    let (of_title, of_pc) = (named("title"), named("pc"));
    div()
        .flex()
        .items_start()
        .gap_2()
        .child(
            div()
                .debug_selector(move || of_title)
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .children(pc.map(|pc| {
            div()
                .debug_selector(move || of_pc)
                .flex_none()
                .max_w(px(PC_WIDTH))
                .text_size(px(13.))
                .text_color(theme.muted)
                .child(line(pc.to_owned()))
        }))
}

/// What came of a card once it is answered or at work: one line in the card's place, as wide as
/// the card was, `mark` first and `said` beside it.
pub(crate) fn outcome(theme: &Theme, mark: impl IntoElement, said: impl IntoElement) -> Card {
    Card(
        div()
            .debug_selector(|| String::from("outcome"))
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
            .child(div().min_w_0().child(said)),
    )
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
) -> AnimationElement<Div> {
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
    prose_by(text, |word, joint, spaced| match pen {
        Some(pen) => pen.word(word, joint, spaced),
        None => div().min_w_0().child(SharedString::from(word)),
    })
}

/// [`prose`] whose words `draw` draws, each given what parts it from the word before it and
/// whether another follows on its line.
pub(crate) fn prose_by(text: &str, draw: impl Fn(String, Joint, bool) -> Div) -> Div {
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
                    let joint = if n == 0 { Joint::Newline } else { Joint::Space };
                    placed(draw(word, joint, n < last))
                }))
                .into_any_element()
        }))
}

/// A link to a page outside the windows, which opens in the system's browser. It reads in `link`
/// with a line under it.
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
        .text_color(theme.link)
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

/// The font the windows write in. It has regular and bold weights, upright and slanted, so
/// semibold text draws bold and medium text draws regular.
pub(crate) const FONT: &str = "Dotori Sans";

/// The files of [`FONT`], which the windows load before they open.
pub(crate) const FONT_FILES: [&[u8]; 4] = [
    include_bytes!("../../fonts/DotoriSans-Regular.ttf"),
    include_bytes!("../../fonts/DotoriSans-Bold.ttf"),
    include_bytes!("../../fonts/DotoriSans-Italic.ttf"),
    include_bytes!("../../fonts/DotoriSans-BoldItalic.ttf"),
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

const TIP_TEXT: Rems = Rems(0.75);
const TIP_SIDE: Rems = Rems(0.5);

/// A small card that shows lines of text while the pointer rests on what it explains. It
/// measures its words to set its own width: GPUI lays a tooltip out with no width to wrap in,
/// which would leave a line that wraps the height of one row.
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

    fn width(&self, window: &Window) -> Pixels {
        let rem = window.rem_size();
        let widest = self
            .lines
            .iter()
            .flat_map(|line| line.lines())
            .map(|line| {
                let run = TextRun {
                    font: typeface(),
                    ..window.text_style().to_run(line.len())
                };
                whole_width(line, &run, TIP_TEXT.to_pixels(rem), window)
            })
            .fold(px(0.), Pixels::max);
        widest.min(px(TOOLTIP) - TIP_SIDE.to_pixels(rem) * 2.)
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
            .px(TIP_SIDE)
            .py_1p5()
            .rounded_md()
            .bg(theme.canvas)
            .lifted(&theme)
            .text_color(theme.text)
            .font(typeface())
            .text_size(TIP_TEXT)
            .child(
                div()
                    .w(self.width(window))
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .children(self.lines.clone()),
            )
    }
}

/// How wide and tall an icon button is.
pub(crate) const ICON_BUTTON_SIDE: f32 = 28.;
/// How wide and tall the icon in an icon button is.
pub(crate) const ICON_BUTTON_ICON: f32 = 16.;
/// How wide and tall a small icon button is, one that sits among a reply's words.
pub(crate) const SMALL_BUTTON_SIDE: f32 = 20.;
/// How wide and tall the icon in a small icon button is.
pub(crate) const SMALL_BUTTON_ICON: f32 = 14.;

/// A `muted` icon flat on what it sits on that shows `bubble` under the pointer and names what
/// it does in a tooltip.
pub(crate) fn icon_button(
    id: impl Into<SharedString>,
    icon: &'static str,
    name: &'static str,
    theme: &Theme,
) -> Stateful<Div> {
    inked_icon_button(id, icon, name, theme.muted, theme)
}

/// An icon button like [`icon_button`] whose icon is drawn in `ink`.
pub(crate) fn inked_icon_button(
    id: impl Into<SharedString>,
    icon: &'static str,
    name: &'static str,
    ink: Rgba,
    theme: &Theme,
) -> Stateful<Div> {
    let id = id.into();
    div()
        .id(id.clone())
        .debug_selector(move || id.to_string())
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

/// The icon that turns while something is on its way, `side` points across.
pub(crate) fn spinner(theme: &Theme, side: f32, id: impl Into<ElementId>) -> impl IntoElement {
    svg()
        .path(SPINNER_ICON)
        .size(px(side))
        .text_color(theme.muted)
        .with_animation(
            id,
            Animation::new(SPIN.duration)
                .repeat()
                .with_easing(|t| SPIN.curve.ease(t)),
            |icon, t| icon.with_transformation(Transformation::rotate(radians(t * TAU))),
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

/// A name on one line that a tooltip gives whole while the line is too narrow for it.
pub(crate) fn name_line(id: impl Into<ElementId>, name: SharedString) -> Stateful<Div> {
    let shortened = Shortened::default();
    let shown = line(name.clone()).noting(&shortened);
    div()
        .id(id)
        .tooltip(move |window, cx| {
            let whole = shortened.get().then(|| name.clone());
            tip(whole.into_iter().collect())(window, cx)
        })
        .child(shown)
}
