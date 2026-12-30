use gpui::Entity;
use gpui::TestAppContext;

use gpui::px;

use super::keys::keymap;
use super::*;
use gpui::MouseDownEvent;
use gpui::MouseUpEvent;
use gpui::point;

struct Narrow {
    input: Entity<TextInput>,
}

impl Render for Narrow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(80.)).child(self.input.clone())
    }
}

#[gpui::test]
fn the_input_method_box_sits_at_the_caret_of_a_scrolled_field(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| Narrow {
        input: cx.new(|cx| TextInput::new("", cx)),
    });
    let input = view.read_with(cx, |view, _| view.input.clone());
    input.update(cx, |input, cx| {
        input.set_text(
            "a long line that runs well past the edge of a narrow field",
            cx,
        )
    });
    cx.update(|window, cx| {
        window.activate_window();
        window.focus(&input.focus_handle(cx), cx);
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let (shift, field, caret) = input.update_in(cx, |input, window, cx| {
        let field = input.last_bounds.expect("drawn");
        let end = input.range_to_utf16(&(input.content.len()..input.content.len()));
        let caret = input
            .bounds_for_range(end, field, window, cx)
            .expect("a box");
        (input.shift, field, caret)
    });

    assert!(shift > Pixels::ZERO, "the field scrolled to the caret");
    assert!(
        caret.left() <= field.right() && caret.left() >= field.left(),
        "{caret:?} lies in {field:?}"
    );
}

#[gpui::test]
fn a_field_without_the_focus_shows_its_start_instead_of_scrolling(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| Narrow {
        input: cx.new(|cx| TextInput::new("", cx)),
    });
    let input = view.read_with(cx, |view, _| view.input.clone());
    input.update(cx, |input, cx| {
        input.set_text(
            "a long line that runs well past the edge of a narrow field",
            cx,
        )
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    assert_eq!(input.read_with(cx, |input, _| input.shift), Pixels::ZERO);
}

fn focused_field(cx: &mut TestAppContext) -> (Entity<TextInput>, &mut gpui::VisualTestContext) {
    cx.update(|cx| cx.bind_keys(bindings(cx)));
    let (view, cx) = cx.add_window_view(|_, cx| Narrow {
        input: cx.new(|cx| TextInput::multiline("", cx)),
    });
    let input = view.read_with(cx, |view, _| view.input.clone());
    cx.update(|window, cx| window.focus(&input.focus_handle(cx), cx));
    cx.run_until_parked();
    (input, cx)
}

fn text(input: &Entity<TextInput>, cx: &mut gpui::VisualTestContext) -> String {
    input.read_with(cx, |input, _| input.text().to_owned())
}

#[gpui::test]
fn undo_takes_back_what_was_typed_a_word_at_a_time_and_redo_puts_it_back(cx: &mut TestAppContext) {
    let (input, cx) = focused_field(cx);
    cx.simulate_input("hello big world");

    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&input, cx), "hello big");
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&input, cx), "hello");
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&input, cx), "");

    cx.simulate_keystrokes("secondary-shift-z");
    assert_eq!(text(&input, cx), "hello");
    cx.simulate_keystrokes("secondary-shift-z");
    assert_eq!(text(&input, cx), "hello big");
}

#[gpui::test]
fn deleting_in_a_row_is_taken_back_at_once_and_a_new_edit_drops_what_was_undone(
    cx: &mut TestAppContext,
) {
    let (input, cx) = focused_field(cx);
    cx.simulate_input("hello");
    cx.simulate_keystrokes("backspace backspace backspace");
    assert_eq!(text(&input, cx), "he");

    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&input, cx), "hello");

    cx.simulate_keystrokes("secondary-z");
    cx.simulate_input("x");
    cx.simulate_keystrokes("secondary-shift-z");
    assert_eq!(
        text(&input, cx),
        "x",
        "nothing is left to redo after typing"
    );
}

#[gpui::test]
fn undo_puts_back_a_selection_that_was_typed_over(cx: &mut TestAppContext) {
    let (input, cx) = focused_field(cx);
    cx.simulate_input("hello");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("bye");

    cx.simulate_keystrokes("secondary-z");

    input.read_with(cx, |input, _| {
        assert_eq!(input.text(), "hello");
        assert_eq!(
            input.selected_range,
            0..5,
            "the selection comes back with it"
        );
    });
}

#[gpui::test]
fn a_sent_message_is_not_brought_back(cx: &mut TestAppContext) {
    let (input, cx) = focused_field(cx);
    cx.simulate_input("sent");
    input.update(cx, |input, cx| input.take(cx));

    cx.simulate_keystrokes("secondary-z");

    assert_eq!(text(&input, cx), "");
}

#[gpui::test]
fn composing_over_a_selection_keeps_the_highlight_on_the_new_text(cx: &mut TestAppContext) {
    let (input, cx) = focused_field(cx);
    input.update(cx, |input, cx| input.set_text("hello", cx));
    input.update_in(cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(Some(0..5), "안", Some(0..1), window, cx);
    });
    input.read_with(cx, |input, _| {
        assert_eq!(input.text(), "안");
        assert_eq!(
            input.selected_range,
            0..3,
            "the highlight covers only the new text"
        );
        assert_eq!(input.marked_range, Some(0..3));
        assert!(input.selected_range.end <= input.text().len());
    });
}

#[gpui::test]
fn composing_in_the_middle_keeps_the_highlight_on_the_new_text(cx: &mut TestAppContext) {
    let (input, cx) = focused_field(cx);
    input.update(cx, |input, cx| input.set_text("ab", cx));
    input.update_in(cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(Some(1..1), "안", Some(0..1), window, cx);
    });
    input.read_with(cx, |input, _| {
        assert_eq!(input.text(), "a안b");
        assert_eq!(
            input.selected_range,
            1..4,
            "the highlight covers only the new text"
        );
        assert_eq!(input.marked_range, Some(1..4));
    });
}

#[gpui::test]
fn korean_put_together_by_an_input_method_is_taken_back_a_word_at_a_time(cx: &mut TestAppContext) {
    let (input, cx) = focused_field(cx);
    input.update_in(cx, |input, window, cx| {
        for word in [["ㅇ", "아", "안"], ["ㄴ", "녀", "녕"]] {
            for composing in word {
                input.replace_and_mark_text_in_range(None, composing, None, window, cx);
            }
            input.replace_text_in_range(None, word[2], window, cx);
        }
        input.replace_text_in_range(None, " ", window, cx);
        input.replace_and_mark_text_in_range(None, "ㅎ", None, window, cx);
        input.replace_text_in_range(None, "하", window, cx);
    });
    assert_eq!(text(&input, cx), "안녕 하");

    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&input, cx), "안녕");
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&input, cx), "");
}

struct Wide {
    input: Entity<TextInput>,
}

impl Render for Wide {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(240.)).child(self.input.clone())
    }
}

fn shown_text(input: &Entity<TextInput>, cx: &mut gpui::VisualTestContext) -> String {
    input.update_in(cx, |input, window, _| input.display(window).0.to_string())
}

fn handed_to_input_method(
    input: &Entity<TextInput>,
    cx: &mut gpui::VisualTestContext,
) -> Option<String> {
    input.update_in(cx, |input, window, cx| {
        let all = input.range_to_utf16(&(0..input.content.len()));
        input.text_for_range(all, &mut None, window, cx)
    })
}

#[gpui::test]
fn the_eye_shows_a_typed_password_on_screen_only_until_it_is_taken(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys(bindings(cx)));
    let (view, cx) = cx.add_window_view(|_, cx| Wide {
        input: cx.new(|cx| TextInput::masked("", cx)),
    });
    let input = view.read_with(cx, |view, _| view.input.clone());
    cx.update(|window, cx| {
        window.activate_window();
        window.focus(&input.focus_handle(cx), cx);
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("field-eye").is_none(),
        "an empty field has no eye"
    );

    cx.simulate_input("hunter2");
    assert_eq!(shown_text(&input, cx), "•••••••");
    let eye = cx.debug_bounds("field-eye").expect("the eye is drawn");
    cx.simulate_click(eye.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert_eq!(shown_text(&input, cx), "hunter2");
    assert_eq!(
        handed_to_input_method(&input, cx).as_deref(),
        Some("•••••••")
    );
    cx.simulate_keystrokes("secondary-a secondary-c");
    assert_eq!(cx.read_from_clipboard(), None);
    cx.simulate_input("!");
    assert_eq!(text(&input, cx), "!", "the field keeps focus after the eye");

    cx.simulate_click(eye.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(shown_text(&input, cx), "•");

    cx.simulate_click(eye.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(input.update(cx, |input, cx| input.take(cx)), "!");
    cx.simulate_input("again");
    assert_eq!(shown_text(&input, cx), "•••••");
}

#[gpui::test]
fn a_shown_password_hides_again_once_emptied_or_left(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys(bindings(cx)));
    let (view, cx) = cx.add_window_view(|_, cx| Wide {
        input: cx.new(|cx| TextInput::masked("", cx)),
    });
    let input = view.read_with(cx, |view, _| view.input.clone());
    cx.update(|window, cx| {
        window.activate_window();
        window.focus(&input.focus_handle(cx), cx);
    });
    cx.run_until_parked();
    let reveal = |cx: &mut gpui::VisualTestContext| {
        let eye = cx.debug_bounds("field-eye").expect("the eye is drawn");
        cx.simulate_click(eye.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };

    cx.simulate_input("ab");
    reveal(cx);
    assert_eq!(shown_text(&input, cx), "ab");
    cx.simulate_keystrokes("backspace backspace");
    cx.simulate_input("cd");
    assert_eq!(shown_text(&input, cx), "••", "emptying the field hid it");

    reveal(cx);
    assert_eq!(shown_text(&input, cx), "cd");
    cx.update(|window, cx| window.blur(cx));
    cx.run_until_parked();
    cx.update(|window, cx| window.focus(&input.focus_handle(cx), cx));
    cx.run_until_parked();
    assert_eq!(shown_text(&input, cx), "••", "leaving the field hid it");
}

fn marked(text: &str) -> (String, Range<usize>) {
    let mut content = String::new();
    let mut range = 0..0;
    for c in text.chars() {
        match c {
            '|' => range = content.len()..content.len(),
            '[' => range.start = content.len(),
            ']' => range.end = content.len(),
            _ => content.push(c),
        }
    }
    (content, range)
}

fn marks(content: &str, range: Range<usize>) -> String {
    if range.is_empty() {
        return format!("{}|{}", &content[..range.start], &content[range.start..]);
    }
    format!(
        "{}[{}]{}",
        &content[..range.start],
        &content[range.clone()],
        &content[range.end..]
    )
}

fn press(
    input: &Entity<TextInput>,
    cx: &mut gpui::VisualTestContext,
    start: &str,
    strokes: &str,
) -> String {
    let (content, range) = marked(start);
    input.update(cx, |input, cx| {
        input.set_text(&content, cx);
        input.selected_range = range;
        input.selection_reversed = false;
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.simulate_keystrokes(strokes);
    input.read_with(cx, |input, _| {
        marks(input.text(), input.selected_range.clone())
    })
}

struct Form {
    input: Entity<TextInput>,
    seen: Vec<&'static str>,
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(240.))
            .on_action(cx.listener(|form, _: &Submit, _, _| form.seen.push("submit")))
            .on_action(cx.listener(|form, _: &Save, _, _| form.seen.push("save")))
            .on_action(cx.listener(|form, _: &Cancel, _, _| form.seen.push("cancel")))
            .capture_action(cx.listener(|form, _: &ShowCharacterPalette, _, cx| {
                form.seen.push("palette");
                cx.stop_propagation();
            }))
            .child(self.input.clone())
    }
}

fn every_key_does(keys: Keys, cases: &[(&str, &str, &str)], cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys(bindings_for(keys, cx)));
    let (view, cx) = cx.add_window_view(|_, cx| Form {
        input: cx.new(|cx| TextInput::multiline("", cx)),
        seen: Vec::new(),
    });
    let input = view.read_with(cx, |view, _| view.input.clone());
    cx.update(|window, cx| window.focus(&input.focus_handle(cx), cx));

    for &(strokes, start, end) in cases {
        assert_eq!(
            press(&input, cx, start, strokes),
            end,
            "{strokes} on {start:?}"
        );
    }
    for (key, _) in keymap(keys) {
        assert!(
            cases
                .iter()
                .any(|(strokes, _, _)| strokes.split_whitespace().any(|stroke| stroke == key)),
            "no case presses {key}"
        );
    }
    let palette = keys == Keys::Mac;
    view.read_with(cx, |form, _| {
        assert!(form.seen.contains(&"submit"), "enter submits");
        assert!(form.seen.contains(&"save"), "the save key saves");
        assert!(form.seen.contains(&"cancel"), "escape cancels");
        assert_eq!(form.seen.contains(&"palette"), palette);
    });
}

#[gpui::test]
fn every_mac_key_edits_as_a_mac_text_field_does(cx: &mut TestAppContext) {
    every_key_does(
        Keys::Mac,
        &[
            ("left", "ab|c", "a|bc"),
            ("left", "a[bc]", "a|bc"),
            ("right", "a|bc", "ab|c"),
            ("right", "a[bc]", "abc|"),
            ("shift-left", "ab|c", "a[b]c"),
            ("shift-right", "a|bc", "a[b]c"),
            ("ctrl-b", "ab|c", "a|bc"),
            ("ctrl-f", "a|bc", "ab|c"),
            ("ctrl-shift-b", "ab|c", "a[b]c"),
            ("ctrl-shift-f", "a|bc", "a[b]c"),
            ("alt-left", "one two|", "one |two"),
            ("alt-left", "one t|wo", "one |two"),
            ("alt-left", "one [two]", "|one two"),
            ("alt-left", "안녕 세상|", "안녕 |세상"),
            ("alt-right", "|one two", "one| two"),
            ("alt-right", "one| two", "one two|"),
            ("alt-shift-left", "one two|", "one [two]"),
            ("alt-shift-right", "|one two", "[one] two"),
            ("cmd-left", "one\ntwo th|ree", "one\n|two three"),
            ("cmd-right", "one\ntw|o\nx", "one\ntwo|\nx"),
            ("cmd-shift-left", "one\ntwo|", "one\n[two]"),
            ("cmd-shift-right", "|one\ntwo", "[one]\ntwo"),
            ("home", "one\ntw|o", "one\n|two"),
            ("end", "on|e\ntwo", "one|\ntwo"),
            ("shift-home", "one\ntwo|", "one\n[two]"),
            ("shift-end", "|one\ntwo", "[one]\ntwo"),
            ("ctrl-a", "a\nb|c", "a\n|bc"),
            ("ctrl-a", "a\n|bc", "a\n|bc"),
            ("ctrl-e", "a|b\nc", "ab|\nc"),
            ("ctrl-shift-a", "a\nbc|", "a\n[bc]"),
            ("ctrl-shift-e", "|ab\nc", "[ab]\nc"),
            ("alt-up", "a\nb|c", "a\n|bc"),
            ("alt-up", "a\n|bc", "|a\nbc"),
            ("alt-down", "a|b\nc", "ab|\nc"),
            ("alt-down", "ab|\nc", "ab\nc|"),
            ("alt-shift-up", "a\nbc|", "a\n[bc]"),
            ("alt-shift-down", "|ab\nc", "[ab]\nc"),
            ("cmd-up", "a\nb|", "|a\nb"),
            ("cmd-down", "a|\nb", "a\nb|"),
            ("cmd-shift-up", "a\nb|", "[a\nb]"),
            ("cmd-shift-down", "|a\nb", "[a\nb]"),
            ("up", "aa\naa|", "aa|\naa"),
            ("down", "aa|\naa", "aa\naa|"),
            ("ctrl-p", "aa\naa|", "aa|\naa"),
            ("ctrl-n", "aa|\naa", "aa\naa|"),
            ("shift-up", "aa\naa|", "aa[\naa]"),
            ("shift-down", "aa|\naa", "aa[\naa]"),
            ("backspace", "ab|c", "a|c"),
            ("backspace", "a[bc]", "a|"),
            ("shift-backspace", "ab|c", "a|c"),
            ("ctrl-h", "ab|c", "a|c"),
            ("delete", "a|bc", "a|c"),
            ("ctrl-d", "a|bc", "a|c"),
            ("alt-backspace", "one two|", "one |"),
            ("alt-delete", "|one two", "| two"),
            ("cmd-backspace", "one\ntwo th|ree", "one\n|ree"),
            ("cmd-backspace", "one\n|two", "one|two"),
            ("cmd-delete", "one t|wo\nx", "one t|\nx"),
            ("ctrl-k", "a|bc\nd", "a|\nd"),
            ("ctrl-k", "a|\nd", "a|d"),
            ("ctrl-k ctrl-y ctrl-y", "a|bc", "abcbc|"),
            ("cmd-a", "a|bc", "[abc]"),
            ("cmd-x", "[ab]c", "|c"),
            ("cmd-c right cmd-v", "[ab]c", "abab|c"),
            ("backspace cmd-z", "ab|", "ab|"),
            ("backspace cmd-z cmd-shift-z", "ab|", "a|"),
            ("enter", "a|b", "a|b"),
            ("shift-enter", "a|b", "a\n|b"),
            ("escape", "a|b", "a|b"),
            ("cmd-s", "a|b", "a|b"),
            ("ctrl-cmd-space", "a|b", "a|b"),
        ],
        cx,
    );
}

#[gpui::test]
fn every_windows_and_linux_key_edits_as_their_text_fields_do(cx: &mut TestAppContext) {
    every_key_does(
        Keys::Pc,
        &[
            ("left", "ab|c", "a|bc"),
            ("left", "a[bc]", "a|bc"),
            ("right", "a|bc", "ab|c"),
            ("right", "a[bc]", "abc|"),
            ("shift-left", "ab|c", "a[b]c"),
            ("shift-right", "a|bc", "a[b]c"),
            ("ctrl-left", "one two|", "one |two"),
            ("ctrl-left", "안녕 세상|", "안녕 |세상"),
            ("ctrl-right", "|one two", "one| two"),
            ("ctrl-shift-left", "one two|", "one [two]"),
            ("ctrl-shift-right", "|one two", "[one] two"),
            ("home", "one\ntw|o", "one\n|two"),
            ("end", "on|e\ntwo", "one|\ntwo"),
            ("shift-home", "one\ntwo|", "one\n[two]"),
            ("shift-end", "|one\ntwo", "[one]\ntwo"),
            ("ctrl-home", "a\nb|", "|a\nb"),
            ("ctrl-end", "a|\nb", "a\nb|"),
            ("ctrl-shift-home", "a\nb|", "[a\nb]"),
            ("ctrl-shift-end", "|a\nb", "[a\nb]"),
            ("up", "aa\naa|", "aa|\naa"),
            ("down", "aa|\naa", "aa\naa|"),
            ("shift-up", "aa\naa|", "aa[\naa]"),
            ("shift-down", "aa|\naa", "aa[\naa]"),
            ("backspace", "ab|c", "a|c"),
            ("backspace", "a[bc]", "a|"),
            ("shift-backspace", "ab|c", "a|c"),
            ("delete", "a|bc", "a|c"),
            ("ctrl-backspace", "one two|", "one |"),
            ("ctrl-delete", "|one two", "| two"),
            ("ctrl-a", "a|bc", "[abc]"),
            ("ctrl-x", "[ab]c", "|c"),
            ("shift-delete", "[ab]c", "|c"),
            ("ctrl-c right ctrl-v", "[ab]c", "abab|c"),
            ("ctrl-insert right shift-insert", "[ab]c", "abab|c"),
            ("backspace ctrl-z", "ab|", "ab|"),
            ("backspace ctrl-z ctrl-y", "ab|", "a|"),
            ("backspace ctrl-z ctrl-shift-z", "ab|", "a|"),
            ("enter", "a|b", "a|b"),
            ("shift-enter", "a|b", "a\n|b"),
            ("escape", "a|b", "a|b"),
            ("ctrl-s", "a|b", "a|b"),
        ],
        cx,
    );
}

fn drawn_row(input: &Entity<TextInput>, cx: &mut gpui::VisualTestContext) -> (usize, Pixels) {
    input.read_with(cx, |input, _| {
        let shaped = input.last_layout.as_ref().expect("drawn");
        let at = input.cursor_offset();
        (at, shaped.position(at, input.lean_at(at)).y)
    })
}

fn row_of(input: &Entity<TextInput>, cx: &mut gpui::VisualTestContext, at: usize) -> Pixels {
    input.read_with(cx, |input, _| {
        input
            .last_layout
            .as_ref()
            .expect("drawn")
            .position(at, Lean::Down)
            .y
    })
}

#[gpui::test]
fn home_and_end_stay_on_the_row_a_long_line_wraps_to_wherever_it_breaks(cx: &mut TestAppContext) {
    let (input, cx) = focused_field(cx);
    for line in [
        "aaaa bbbb cccc dddd eeee ffff".to_owned(),
        "a".repeat(80),
        "가".repeat(60),
        format!("http://example.com/{}", "x".repeat(80)),
    ] {
        press(&input, cx, &format!("|{line}"), "end");
        let (end, row) = drawn_row(&input, cx);
        assert!(
            end > 0 && end < line.len(),
            "{line}: end left the first row"
        );
        assert_eq!(
            row,
            row_of(&input, cx, 0),
            "{line}: end is drawn on the first row"
        );
        cx.simulate_keystrokes("end");
        assert_eq!(
            drawn_row(&input, cx),
            (end, row),
            "{line}: a second end stays"
        );
        cx.simulate_keystrokes("home");
        assert_eq!(
            drawn_row(&input, cx).0,
            0,
            "{line}: home goes back to the row's start"
        );

        press(&input, cx, &format!("{line}|"), "home");
        let (start, row) = drawn_row(&input, cx);
        assert!(start > 0, "{line}: home left the last row");
        assert_eq!(
            row,
            row_of(&input, cx, line.len()),
            "{line}: home is drawn on the last row"
        );
        cx.simulate_keystrokes("home");
        assert_eq!(
            drawn_row(&input, cx),
            (start, row),
            "{line}: a second home stays"
        );
    }
}

#[gpui::test]
fn up_and_down_leave_from_the_row_the_caret_is_drawn_on(cx: &mut TestAppContext) {
    let (input, cx) = focused_field(cx);
    let line = "a".repeat(80);
    press(&input, cx, &format!("|{line}"), "end down");
    let (_, below) = drawn_row(&input, cx);
    assert_eq!(
        below,
        row_of(&input, cx, 0)
            + input.read_with(cx, |input, _| {
                input.last_layout.as_ref().expect("drawn").line_height
            }),
        "down from the end of the first row lands on the second row"
    );
}

#[gpui::test]
fn a_password_moves_and_deletes_by_its_whole_text_and_is_never_kept_for_yanking(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| cx.bind_keys(bindings_for(Keys::Mac, cx)));
    let (view, cx) = cx.add_window_view(|_, cx| Wide {
        input: cx.new(|cx| TextInput::masked("", cx)),
    });
    let input = view.read_with(cx, |view, _| view.input.clone());
    cx.update(|window, cx| window.focus(&input.focus_handle(cx), cx));

    assert_eq!(press(&input, cx, "pass wo|rd", "alt-left"), "|pass word");
    assert_eq!(press(&input, cx, "pass wo|rd", "alt-backspace"), "|rd");
    assert_eq!(press(&input, cx, "pass |word", "ctrl-k ctrl-y"), "pass |");
}

fn click(input: &Entity<TextInput>, cx: &mut gpui::VisualTestContext, at: usize, count: usize) {
    let position = input.read_with(cx, |input, _| {
        let shaped = input.last_layout.as_ref().expect("drawn");
        let bounds = input.last_bounds.expect("drawn");
        bounds.origin + shaped.position(at, Lean::Down) + point(px(1.), shaped.line_height / 2.)
    });
    cx.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers: gpui::Modifiers::none(),
        click_count: count,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position,
        modifiers: gpui::Modifiers::none(),
        click_count: count,
    });
}

#[gpui::test]
fn a_double_click_selects_a_word_and_a_triple_click_its_paragraph(cx: &mut TestAppContext) {
    let (input, cx) = focused_field(cx);
    press(&input, cx, "one two\nthree|", "");
    let selected = |cx: &mut gpui::VisualTestContext| {
        input.read_with(cx, |input, _| {
            marks(input.text(), input.selected_range.clone())
        })
    };

    click(&input, cx, 5, 2);
    assert_eq!(selected(cx), "one [two]\nthree");
    click(&input, cx, 5, 3);
    assert_eq!(selected(cx), "[one two]\nthree");
}

#[gpui::test]
fn keys_that_move_or_delete_leave_a_word_being_composed_alone(cx: &mut TestAppContext) {
    let (input, cx) = focused_field(cx);
    input.update_in(cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(None, "안", None, window, cx);
    });

    for keys in ["left", "shift-left", "backspace", "home"] {
        cx.simulate_keystrokes(keys);
        input.read_with(cx, |input, _| {
            assert_eq!(input.text(), "안", "{keys}");
            assert_eq!(input.marked_range, Some(0..3), "{keys}");
        });
    }
}

#[gpui::test]
fn an_edit_forgets_which_row_end_left_the_caret_on(cx: &mut TestAppContext) {
    let (input, cx) = focused_field(cx);
    let line = "a".repeat(80);
    press(&input, cx, &format!("|{line}"), "end");
    let (end, _) = drawn_row(&input, cx);

    cx.simulate_input("b");
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let (at, row) = drawn_row(&input, cx);
    assert_eq!(at, end);
    assert_eq!(
        row,
        row_of(&input, cx, end),
        "the caret starts the next row again"
    );
}

thread_local! {
    static PLAIN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

struct Plain;

impl Drop for Plain {
    fn drop(&mut self) {
        PLAIN.with(|plain| plain.set(plain.get() - 1));
    }
}

fn plain_keys_counted(_: &Window) -> Option<PlainKeys> {
    PLAIN.with(|plain| plain.set(plain.get() + 1));
    Some(Box::new(Plain))
}

fn plain(cx: &mut gpui::VisualTestContext) -> usize {
    cx.run_until_parked();
    cx.update(|_, _| {});
    PLAIN.with(std::cell::Cell::get)
}

struct Fields {
    password: Option<Entity<TextInput>>,
    name: Entity<TextInput>,
}

impl Render for Fields {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(240.))
            .children(self.password.clone())
            .child(self.name.clone())
    }
}

#[gpui::test]
fn a_password_field_takes_plain_keys_only_while_it_holds_the_focus(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::window::password::PasswordKeys(plain_keys_counted)));
    let (view, cx) = cx.add_window_view(|_, cx| Fields {
        password: Some(cx.new(|cx| TextInput::masked("", cx))),
        name: cx.new(|cx| TextInput::new("", cx)),
    });
    let (password, name) = view.read_with(cx, |view, _| {
        (view.password.clone().expect("a field"), view.name.clone())
    });
    cx.update(|window, cx| {
        window.activate_window();
        window.focus(&password.focus_handle(cx), cx);
    });
    assert_eq!(plain(cx), 1, "focused at once, before anything listened");
    cx.update(|window, _| window.refresh());
    assert_eq!(plain(cx), 1, "taken once however often it is drawn");

    cx.update(|window, cx| window.focus(&name.focus_handle(cx), cx));
    assert_eq!(plain(cx), 0, "a plain field composes again");
    cx.update(|window, cx| window.focus(&password.focus_handle(cx), cx));
    assert_eq!(plain(cx), 1);

    cx.deactivate_window();
    assert_eq!(plain(cx), 0, "another app gets its keyboard back");
    cx.update(|window, _| window.activate_window());
    assert_eq!(plain(cx), 1);

    view.update(cx, |view, cx| {
        view.password = None;
        cx.notify();
    });
    assert_eq!(plain(cx), 0, "a closed card gives the keys back");
    cx.update(|window, cx| window.focus(&password.focus_handle(cx), cx));
    assert_eq!(plain(cx), 0, "a field out of the window takes nothing");
}

thread_local! {
    static FORGOTTEN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[gpui::test]
fn a_field_left_in_the_middle_of_a_syllable_keeps_it_and_answers_every_key_again(
    cx: &mut TestAppContext,
) {
    FORGOTTEN.set(0);
    cx.update(|cx| {
        cx.bind_keys(bindings(cx));
        cx.set_global(compose::Forgetting(|_| {
            FORGOTTEN.set(FORGOTTEN.get() + 1);
        }));
    });
    let (view, cx) = cx.add_window_view(|_, cx| Fields {
        password: Some(cx.new(|cx| TextInput::masked("", cx))),
        name: cx.new(|cx| TextInput::new("", cx)),
    });
    let (password, name) = view.read_with(cx, |view, _| {
        (view.password.clone().expect("a field"), view.name.clone())
    });
    let focus = |field: &Entity<TextInput>, cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            window.activate_window();
            window.focus(&field.focus_handle(cx), cx);
        });
        cx.run_until_parked();
    };
    let compose = |text: &str, cx: &mut gpui::VisualTestContext| {
        name.update_in(cx, |input, window, cx| {
            input.replace_and_mark_text_in_range(None, text, None, window, cx);
        });
    };
    focus(&name, cx);
    compose("새", cx);
    focus(&password, cx);
    assert_eq!(text(&name, cx), "새");
    assert!(!name.read_with(cx, |input, _| input.composing()));
    assert_eq!(FORGOTTEN.get(), 1, "the input method lets go of it too");

    focus(&name, cx);
    compose("로", cx);
    assert_eq!(text(&name, cx), "새로", "the next syllable goes after it");
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    cx.simulate_keystrokes("backspace");
    assert_eq!(
        text(&name, cx),
        "새",
        "a key after coming back works at once"
    );

    focus(&password, cx);
    assert_eq!(FORGOTTEN.get(), 2, "nothing is left to let go of");
}

#[gpui::test]
fn a_syllable_finished_only_after_the_owner_left_is_not_written_where_they_went(
    cx: &mut TestAppContext,
) {
    let (view, cx) = cx.add_window_view(|_, cx| Fields {
        password: Some(cx.new(|cx| TextInput::new("", cx))),
        name: cx.new(|cx| TextInput::new("", cx)),
    });
    let (next, name) = view.read_with(cx, |view, _| {
        (view.password.clone().expect("a field"), view.name.clone())
    });
    let writes = |finished: &str, cx: &mut gpui::VisualTestContext| {
        next.update_in(cx, |input, window, cx| {
            input.replace_text_in_range(None, finished, window, cx);
        });
    };
    cx.update(|window, cx| {
        window.activate_window();
        window.focus(&name.focus_handle(cx), cx);
    });
    cx.run_until_parked();
    name.update_in(cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(None, "새", None, window, cx);
    });
    cx.update(|window, cx| window.focus(&next.focus_handle(cx), cx));
    cx.run_until_parked();

    writes("새", cx);
    assert_eq!((text(&name, cx), text(&next, cx)), ("새".into(), "".into()));
    writes("새", cx);
    assert_eq!(
        text(&next, cx),
        "새",
        "the same syllable typed there counts"
    );
}

#[gpui::test]
fn a_key_that_writes_the_letter_the_last_field_kept_is_not_lost(cx: &mut TestAppContext) {
    cx.update(|cx| {
        compose::install(cx);
        cx.set_global(compose::Forgetting(|_| {}));
    });
    let (view, cx) = cx.add_window_view(|_, cx| Fields {
        password: Some(cx.new(|cx| TextInput::new("", cx))),
        name: cx.new(|cx| TextInput::new("", cx)),
    });
    let (next, name) = view.read_with(cx, |view, _| {
        (view.password.clone().expect("a field"), view.name.clone())
    });
    cx.update(|window, cx| {
        window.activate_window();
        window.focus(&name.focus_handle(cx), cx);
    });
    cx.run_until_parked();
    name.update_in(cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(None, "n", None, window, cx);
    });
    cx.update(|window, cx| window.focus(&next.focus_handle(cx), cx));
    cx.run_until_parked();

    cx.simulate_input("n");
    assert_eq!((text(&name, cx), text(&next, cx)), ("n".into(), "n".into()));
}

#[gpui::test]
fn only_a_password_field_asks_for_no_input_method_yet_takes_the_keys(cx: &mut TestAppContext) {
    for (masked, composes) in [(false, true), (true, false)] {
        let (view, cx) = cx.add_window_view(|window, cx| {
            let view = if masked {
                TextInput::masked("", cx)
            } else {
                TextInput::new("", cx)
            };
            window.focus(&view.focus_handle(cx), cx);
            view
        });
        cx.simulate_input("so1");

        let accepts =
            cx.update(|window, cx| view.update(cx, |view, cx| view.accepts_text_input(window, cx)));
        assert_eq!(accepts, composes);
        assert_eq!(view.read_with(cx, |view, _| view.text().to_owned()), "so1");
    }
}

#[gpui::test]
fn dropping_a_focused_password_field_gives_the_keys_back(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::window::password::PasswordKeys(plain_keys_counted)));
    let (view, cx) = cx.add_window_view(|_, cx| Wide {
        input: cx.new(|cx| TextInput::masked("", cx)),
    });
    let input = view.read_with(cx, |view, _| view.input.clone());
    cx.update(|window, cx| {
        window.activate_window();
        window.focus(&input.focus_handle(cx), cx);
    });
    assert_eq!(plain(cx), 1);
    drop(input);
    view.update(cx, |view, cx| {
        view.input = cx.new(|cx| TextInput::new("", cx));
        cx.notify();
    });
    assert_eq!(plain(cx), 0);
}

#[gpui::test]
fn a_password_field_takes_dead_keys_and_refuses_what_an_input_method_writes(
    cx: &mut TestAppContext,
) {
    let (view, cx) = cx.add_window_view(|_, cx| Wide {
        input: cx.new(|cx| TextInput::masked("", cx)),
    });
    let input = view.read_with(cx, |view, _| view.input.clone());
    cx.update(|window, cx| {
        window.activate_window();
        window.focus(&input.focus_handle(cx), cx);
    });
    cx.run_until_parked();
    cx.simulate_input("pw");
    input.update_in(cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(None, "^", None, window, cx);
        input.replace_text_in_range(None, "ê", window, cx);
        input.replace_and_mark_text_in_range(None, "'", None, window, cx);
        input.replace_text_in_range(None, "'", window, cx);
        input.replace_text_in_range(None, "s", window, cx);
    });
    assert_eq!(
        text(&input, cx),
        "pwê's",
        "dead keys land as on any keyboard"
    );

    input.update_in(cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(None, "ㅎ", None, window, cx);
        input.replace_and_mark_text_in_range(None, "하", None, window, cx);
        assert!(!input.composing());
        input.replace_text_in_range(None, "한", window, cx);
        input.replace_and_mark_text_in_range(None, "k", None, window, cx);
        input.replace_and_mark_text_in_range(None, "か", None, window, cx);
        assert!(!input.composing(), "kana took back the romaji it grew from");
        input.replace_text_in_range(None, "漢字", window, cx);
        input.replace_text_in_range(None, "！", window, cx);
    });
    assert_eq!(
        text(&input, cx),
        "pwê's",
        "nothing an input method writes lands"
    );
    cx.simulate_input("1");
    assert_eq!(text(&input, cx), "pwê's1");
}

#[gpui::test]
fn a_field_of_several_lines_keeps_its_text_clear_of_its_scroll_bar(cx: &mut TestAppContext) {
    let (input, cx) = focused_field(cx);
    let drawn = |lines: usize, cx: &mut gpui::VisualTestContext| {
        input.update(cx, |input, cx| {
            input.set_text(&vec!["a"; lines].join("\n"), cx)
        });
        cx.run_until_parked();
        input.read_with(cx, |input, _| {
            let text = input.last_bounds.expect("drawn");
            (text, input.scroll.bounds(), input.scroll.max_offset().y)
        })
    };

    let (short, _, past) = drawn(1, cx);
    assert_eq!(past, Pixels::ZERO, "one line fits");
    let (long, part, past) = drawn(40, cx);
    assert!(past > Pixels::ZERO, "forty lines scroll");

    assert!(
        long.right() <= part.right() - px(BAR_TRACK),
        "{long:?} ends before the bar in {part:?}"
    );
    assert_eq!(
        short.size.width, long.size.width,
        "the text wraps at the same place once the bar shows"
    );
}

#[gpui::test]
fn dictated_words_replace_themselves_apart_from_the_words_around_and_undo_as_one(
    cx: &mut TestAppContext,
) {
    let (input, cx) = focused_field(cx);
    let (content, range) = marked("내일|오후에");
    let mut dictated = Dictated::default();
    input.update(cx, |input, cx| {
        input.set_text(&content, cx);
        input.selected_range = range;
        input.put_dictated(&mut dictated, "", cx);
        assert_eq!(input.text(), "내일오후에");
        input.put_dictated(&mut dictated, "새", cx);
        input.put_dictated(&mut dictated, "세 시", cx);
    });
    let after = input.read_with(cx, |input, _| {
        marks(input.text(), input.selected_range.clone())
    });
    assert_eq!(after, "내일 세 시 |오후에");

    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&input, cx), "내일오후에");
}

#[gpui::test]
fn dictated_words_next_to_spaces_add_none_and_can_be_taken_back(cx: &mut TestAppContext) {
    let (input, cx) = focused_field(cx);
    let (content, range) = marked("내일 | 오후에");
    let mut dictated = Dictated::default();
    input.update(cx, |input, cx| {
        input.set_text(&content, cx);
        input.selected_range = range;
        input.put_dictated(&mut dictated, "세 시", cx);
    });
    assert_eq!(text(&input, cx), "내일 세 시 오후에");

    input.update(cx, |input, cx| input.take_back(dictated, cx));
    assert_eq!(text(&input, cx), "내일  오후에");
}
