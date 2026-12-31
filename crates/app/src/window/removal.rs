//! Every button that removes something the owner has. A press never removes it: it opens the
//! modal that asks about it by name, and only the owner's yes there runs the removal. A guard
//! keeps the trash icon to these buttons, so none is drawn that skips the question. Once it is
//! answered the keyboard goes back to where it was, unless the view sends it elsewhere.

use std::rc::Rc;

use gpui::App;
use gpui::Context;
use gpui::Div;
use gpui::FocusHandle;
use gpui::SharedString;
use gpui::Stateful;
use gpui::Window;
use gpui::prelude::*;

use crate::window::focus::TabStopExt;
use crate::window::modal::Modal;
use crate::window::theme::Theme;
use crate::words::removals::Removal;
use crate::words::words;

#[cfg(test)]
#[path = "removal.test.rs"]
mod tests;

/// A view that asks the owner before it removes something.
pub(crate) trait Asks: Sized + 'static {
    /// Where the open question waits. The view, or the one that holds it, draws it over
    /// everything else.
    fn question(&mut self) -> &mut Option<Modal>;

    /// Whether the view can ask now, after it puts away what the button stood on.
    fn ready(&mut self, _: &mut Context<Self>) -> bool {
        true
    }

    /// The owner answered, either way.
    fn answered(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}

/// A button whose press asks before it removes. Only [`asks`] makes one.
pub(crate) struct Remover(Stateful<Div>);

impl Remover {
    pub(crate) fn into_button(self) -> Stateful<Div> {
        self.0
    }
}

/// Makes `button` ask whether to remove the thing called `name`, and `remove` it on a yes.
pub(crate) fn asks<V: Asks>(
    button: Stateful<Div>,
    theme: &Theme,
    said: &'static Removal,
    name: impl Into<SharedString>,
    cx: &mut Context<V>,
    remove: impl Fn(&mut V, &mut Context<V>) + 'static,
) -> Remover {
    let name = SharedString::from(name.into().replace('\n', " "));
    let remove = Rc::new(remove);
    Remover(
        button
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, window, cx| {
                cx.stop_propagation();
                if !view.ready(cx) {
                    return;
                }
                let remove = Rc::clone(&remove);
                let before = window.focused(cx);
                let after = before.clone();
                let question = Modal::new(
                    SharedString::from(said.title),
                    (
                        SharedString::from(said.yes),
                        Rc::new(cx.listener(move |view, _, window, cx| {
                            *view.question() = None;
                            remove(view, cx);
                            back_to(before.as_ref(), window, cx);
                            view.answered(window, cx);
                            cx.notify();
                        })),
                    ),
                    cx,
                )
                .line(name.clone())
                .decline((
                    SharedString::from(words().chat.cancel),
                    Rc::new(cx.listener(move |view, _, window, cx| {
                        *view.question() = None;
                        back_to(after.as_ref(), window, cx);
                        view.answered(window, cx);
                        cx.notify();
                    })),
                ));
                window.focus(&question.focus_handle(), cx);
                *view.question() = Some(question);
                cx.notify();
            })),
    )
}

fn back_to(before: Option<&FocusHandle>, window: &mut Window, cx: &mut App) {
    match before {
        Some(before) => window.focus(before, cx),
        None => window.blur(cx),
    }
}
