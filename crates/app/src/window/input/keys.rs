//! The field's keymap for each platform: which keys move, select and delete by character, word,
//! row, paragraph and the whole text. Adapted from gpui's `examples/input.rs` (Apache-2.0,
//! Copyright Zed Industries), like the rest of the field.

use std::rc::Rc;

use gpui::Action;
use gpui::DummyKeyboardMapper;
use gpui::KeyBinding;
use gpui::KeyBindingContextPredicate;

use super::Cancel;
use super::Copy;
use super::Cut;
use super::Down;
use super::Erase;
use super::Kill;
use super::Motion;
use super::Move;
use super::Newline;
use super::Paste;
use super::Reach;
use super::Redo;
use super::Save;
use super::Select;
use super::SelectAll;
use super::SelectDown;
use super::SelectUp;
use super::ShowCharacterPalette;
use super::Submit;
use super::Undo;
use super::Unit;
use super::Up;
use super::Yank;

/// The keys a platform's text fields answer to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keys {
    Mac,
    Pc,
}

impl Keys {
    pub(crate) const HERE: Keys = if cfg!(target_os = "macos") {
        Keys::Mac
    } else {
        Keys::Pc
    };
}

type Keymap = Vec<(&'static str, Box<dyn Action>)>;

fn motions(keymap: &mut Keymap, keys: &[(&'static str, &'static str, Unit, Reach)]) {
    for &(plain, shifted, unit, reach) in keys {
        keymap.push((plain, Box::new(Move(Motion(unit, reach)))));
        keymap.push((shifted, Box::new(Select(Motion(unit, reach)))));
    }
}

fn erasures(keymap: &mut Keymap, keys: &[(&'static str, Unit, Reach)]) {
    for &(key, unit, reach) in keys {
        keymap.push((key, Box::new(Erase(Motion(unit, reach)))));
    }
}

pub(super) fn keymap(keys: Keys) -> Keymap {
    use Reach::Back;
    use Reach::Forward;
    use Unit::*;
    let mut keymap: Keymap = vec![
        ("up", Box::new(Up)),
        ("down", Box::new(Down)),
        ("shift-up", Box::new(SelectUp)),
        ("shift-down", Box::new(SelectDown)),
        ("enter", Box::new(Submit)),
        ("shift-enter", Box::new(Newline)),
        ("escape", Box::new(Cancel)),
    ];
    match keys {
        Keys::Mac => {
            motions(
                &mut keymap,
                &[
                    ("left", "shift-left", Grapheme, Back),
                    ("right", "shift-right", Grapheme, Forward),
                    ("alt-left", "alt-shift-left", Word, Back),
                    ("alt-right", "alt-shift-right", Word, Forward),
                    ("cmd-left", "cmd-shift-left", Row, Back),
                    ("cmd-right", "cmd-shift-right", Row, Forward),
                    ("home", "shift-home", Row, Back),
                    ("end", "shift-end", Row, Forward),
                    ("ctrl-a", "ctrl-shift-a", Paragraph, Back),
                    ("ctrl-e", "ctrl-shift-e", Paragraph, Forward),
                    ("alt-up", "alt-shift-up", ParagraphOver, Back),
                    ("alt-down", "alt-shift-down", ParagraphOver, Forward),
                    ("cmd-up", "cmd-shift-up", Text, Back),
                    ("cmd-down", "cmd-shift-down", Text, Forward),
                    ("ctrl-b", "ctrl-shift-b", Grapheme, Back),
                    ("ctrl-f", "ctrl-shift-f", Grapheme, Forward),
                ],
            );
            erasures(
                &mut keymap,
                &[
                    ("backspace", Grapheme, Back),
                    ("shift-backspace", Grapheme, Back),
                    ("ctrl-h", Grapheme, Back),
                    ("delete", Grapheme, Forward),
                    ("ctrl-d", Grapheme, Forward),
                    ("alt-backspace", Word, Back),
                    ("alt-delete", Word, Forward),
                    ("cmd-backspace", Row, Back),
                    ("cmd-delete", Row, Forward),
                ],
            );
            keymap.extend::<Keymap>(vec![
                ("ctrl-p", Box::new(Up)),
                ("ctrl-n", Box::new(Down)),
                ("ctrl-k", Box::new(Kill)),
                ("ctrl-y", Box::new(Yank)),
                ("cmd-a", Box::new(SelectAll)),
                ("cmd-c", Box::new(Copy)),
                ("cmd-x", Box::new(Cut)),
                ("cmd-v", Box::new(Paste)),
                ("cmd-s", Box::new(Save)),
                ("cmd-z", Box::new(Undo)),
                ("cmd-shift-z", Box::new(Redo)),
                ("ctrl-cmd-space", Box::new(ShowCharacterPalette)),
            ]);
        }
        Keys::Pc => {
            motions(
                &mut keymap,
                &[
                    ("left", "shift-left", Grapheme, Back),
                    ("right", "shift-right", Grapheme, Forward),
                    ("ctrl-left", "ctrl-shift-left", Word, Back),
                    ("ctrl-right", "ctrl-shift-right", Word, Forward),
                    ("home", "shift-home", Row, Back),
                    ("end", "shift-end", Row, Forward),
                    ("ctrl-home", "ctrl-shift-home", Text, Back),
                    ("ctrl-end", "ctrl-shift-end", Text, Forward),
                ],
            );
            erasures(
                &mut keymap,
                &[
                    ("backspace", Grapheme, Back),
                    ("shift-backspace", Grapheme, Back),
                    ("delete", Grapheme, Forward),
                    ("ctrl-backspace", Word, Back),
                    ("ctrl-delete", Word, Forward),
                ],
            );
            keymap.extend::<Keymap>(vec![
                ("ctrl-a", Box::new(SelectAll)),
                ("ctrl-c", Box::new(Copy)),
                ("ctrl-insert", Box::new(Copy)),
                ("ctrl-x", Box::new(Cut)),
                ("shift-delete", Box::new(Cut)),
                ("ctrl-v", Box::new(Paste)),
                ("shift-insert", Box::new(Paste)),
                ("ctrl-s", Box::new(Save)),
                ("ctrl-z", Box::new(Undo)),
                ("ctrl-y", Box::new(Redo)),
                ("ctrl-shift-z", Box::new(Redo)),
            ]);
        }
    }
    keymap
}

/// The keys every text field answers on `keys`'s platform, as its own text fields do there.
pub(crate) fn bindings_for(keys: Keys) -> Vec<KeyBinding> {
    let field = KeyBindingContextPredicate::parse("TextInput")
        .ok()
        .map(Rc::new);
    keymap(keys)
        .into_iter()
        .map(|(key, action)| {
            KeyBinding::load(
                key,
                action,
                field.clone(),
                false,
                None,
                &DummyKeyboardMapper,
            )
            .expect("a key the table spells right")
        })
        .collect()
}

/// The keys every text field answers to on this platform.
pub(crate) fn bindings() -> Vec<KeyBinding> {
    bindings_for(Keys::HERE)
}
