//! Signing in to a connector's server in the browser, off the thread of whoever shows how far it
//! got.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use dotori_core::clock::now_ms;
use dotori_http::WebAddress;
use dotori_mcp::oauth;
use dotori_mcp::oauth::Credential;
use dotori_mcp::oauth::NotStarted;
use dotori_mcp::oauth::Pages;
use dotori_mcp::oauth::Snag;
use dotori_mcp::oauth::Unsigned;
use dotori_mcp::oauth::WayBack;
use tokio::sync::oneshot;

use crate::connector_add::Draft;
use crate::settings::RelaySettings;
use crate::vault::Vault;

const WAIT: Duration = Duration::from_secs(600);

/// What a sign-in starts from.
pub(crate) struct Ask {
    pub(crate) urls: Vec<String>,
    pub(crate) earlier: Option<Credential>,
    pub(crate) client: Option<oauth::OwnClient>,
    pub(crate) scope: Option<String>,
}

impl Ask {
    /// The first sign-in to the connector `draft`, before it is kept.
    pub(crate) fn first(draft: &Draft) -> Self {
        Self {
            urls: urls(&draft.server),
            earlier: None,
            client: draft.client(),
            scope: draft.server.scope.clone(),
        }
    }

    /// Another sign-in to the kept connector `server`, with the client the owner `typed` or the
    /// one it kept.
    pub(crate) fn again(
        server: &RelaySettings,
        vault: &Vault,
        typed: Option<oauth::OwnClient>,
    ) -> Self {
        let kept = |name: &Option<String>| {
            name.as_deref()
                .and_then(|name| vault.get(name).ok().flatten())
        };
        Self {
            urls: urls(server),
            earlier: kept(&server.login).and_then(|text| Credential::read(text.expose())),
            client: typed.or_else(|| {
                Some(oauth::OwnClient {
                    id: server.client_id.clone()?,
                    secret: kept(&server.client_secret_name),
                })
            }),
            scope: server.scope.clone(),
        }
    }
}

fn urls(server: &RelaySettings) -> Vec<String> {
    server.addresses().into_iter().map(str::to_owned).collect()
}

/// The page to sign in at, and the way back for a browser on another device.
pub(crate) struct Opened {
    pub(crate) url: WebAddress,
    pub(crate) way_back: WayBack,
}

/// A sign-in under way. Dropping `stop` stops it.
pub(crate) struct Signing {
    pub(crate) opened: oneshot::Receiver<Opened>,
    pub(crate) finished: oneshot::Receiver<Result<Credential, NotStarted>>,
    pub(crate) stop: oneshot::Sender<()>,
}

/// Starts the sign-in `asked`, whose browser is shown `pages` when it comes back.
pub(crate) fn start(asked: Ask, pages: Option<Arc<Pages>>) -> Signing {
    let (open, opened) = oneshot::channel();
    let (stop, stopped) = oneshot::channel::<()>();
    let (done, finished) = oneshot::channel();
    let signing_in = async move {
        let started = oauth::start(
            &asked.urls,
            oauth::Wanted {
                earlier: asked.earlier.as_ref(),
                client: asked.client.as_ref(),
                scope: asked.scope.as_deref(),
                pages: pages.as_ref(),
            },
        )
        .await?;
        let _ = open.send(Opened {
            url: started.authorize_url.clone(),
            way_back: started.way_back(),
        });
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
    Signing {
        opened,
        finished,
        stop,
    }
}
