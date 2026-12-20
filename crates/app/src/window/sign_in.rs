//! Signing in to a connector's server in the browser, for a view that shows how far it got. The
//! sign-in runs on its own thread, so the window keeps drawing while the browser is out.

use std::thread;
use std::time::Duration;

use dotori_core::clock::now_ms;
use dotori_http::WebAddress;
use dotori_mcp::oauth;
use dotori_mcp::oauth::Credential;
use dotori_mcp::oauth::NotStarted;
use dotori_mcp::oauth::Snag;
use dotori_mcp::oauth::Unsigned;
use gpui::Context;
use gpui::Task;
use tokio::sync::oneshot;

use crate::window::sign_in_page;

const WAIT: Duration = Duration::from_secs(600);

/// What a sign-in starts from.
pub(crate) struct Ask {
    pub(crate) urls: Vec<String>,
    pub(crate) earlier: Option<Credential>,
    pub(crate) client: Option<oauth::OwnClient>,
    pub(crate) scope: Option<String>,
}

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
    let (open_url, open) = oneshot::channel::<WebAddress>();
    let (stop, stopped) = oneshot::channel::<()>();
    let (done, signing) = oneshot::channel::<Result<Credential, NotStarted>>();
    let pages = sign_in_page::pages();
    let signing_in = async move {
        let started = oauth::start(
            &asked.urls,
            oauth::Wanted {
                earlier: asked.earlier.as_ref(),
                client: asked.client.as_ref(),
                scope: asked.scope.as_deref(),
                pages: Some(&pages),
            },
        )
        .await?;
        let _ = open_url.send(started.authorize_url.clone());
        started
            .finish(WAIT, now_ms())
            .await
            .map_err(NotStarted::Failed)
    };
    thread::spawn(move || {
        let result = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime.block_on(async move {
                tokio::select! {
                    result = signing_in => Some(result),
                    _ = stopped => None,
                }
            }),
            Err(error) => Some(Err(NotStarted::Failed(Unsigned {
                snag: Snag::Other,
                why: error.to_string(),
            }))),
        };
        if let Some(result) = result {
            let _ = done.send(result);
        }
    });
    let opener = cx.spawn(async move |view, cx| {
        let Ok(url) = open.await else {
            return;
        };
        let _ = view.update(cx, |view, cx| {
            opened(view, url, cx);
            cx.notify();
        });
    });
    let waiter = cx.spawn(async move |view, cx| {
        let Ok(result) = signing.await else {
            return;
        };
        let _ = view.update(cx, |view, cx| finished(view, result, cx));
    });
    Run {
        _stop: stop,
        _tasks: vec![opener, waiter],
    }
}
