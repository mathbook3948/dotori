//! Paste, copy and cut.

use gpui::ClipboardEntry;
use gpui::ClipboardItem;
use gpui::Context;
use gpui::EntityInputHandler;
use gpui::Window;

use super::Copy;
use super::Cut;
use super::Paste;
use super::PastedPicture;
use super::TextInput;

impl TextInput {
    pub(super) fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let picture = item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::Image(picture) if self.pictures => Some(picture.clone()),
            _ => None,
        });
        if let Some(picture) = picture {
            cx.emit(PastedPicture(picture));
            return;
        }
        if let Some(text) = item.text() {
            let text = text.replace("\r\n", "\n");
            let text = if self.multiline {
                text
            } else {
                text.replace('\n', " ")
            };
            self.run = None;
            self.replace_text_in_range(None, &text, window, cx);
            self.run = None;
        }
    }

    pub(super) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    pub(super) fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }
}
