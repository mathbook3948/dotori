//! Signing in to a connector's server in the browser, for a view that shows how far it got.

use dotori_http::WebAddress;
use dotori_mcp::oauth::Credential;
use dotori_mcp::oauth::NotStarted;
use gpui::Context;
use gpui::Task;
use tokio::sync::oneshot;

use crate::connector_sign_in;
use crate::connector_sign_in::Ask;
use crate::window::sign_in_page;

/// A sign-in under way. Dropping it stops it.
pub(crate) struct Run {
    _stop: oneshot::Sender<()>,
    _tasks: Vec<Task<()>>,
}

/// Starts the sign-in `asked` for the view of `cx`. `opened` gets the page to sign in at once the
/// server named it, and `finished` what came of it.
pub(crate) fn run<V: 'static>(
    asked: Ask,
    cx: &mut Context<V>,
    opened: impl FnOnce(&mut V, WebAddress, &mut Context<V>) + 'static,
    finished: impl FnOnce(&mut V, Result<Credential, NotStarted>, &mut Context<V>) + 'static,
) -> Run {
    let signing = connector_sign_in::start(asked, Some(sign_in_page::pages()));
    let opener = cx.spawn(async move |view, cx| {
        let Ok(page) = signing.opened.await else {
            return;
        };
        let _ = view.update(cx, |view, cx| {
            opened(view, page.url, cx);
            cx.notify();
        });
    });
    let waiter = cx.spawn(async move |view, cx| {
        let Ok(result) = signing.finished.await else {
            return;
        };
        let _ = view.update(cx, |view, cx| finished(view, result, cx));
    });
    Run {
        _stop: signing.stop,
        _tasks: vec![opener, waiter],
    }
}
