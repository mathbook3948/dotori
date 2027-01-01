use std::sync::Arc;

use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;

use super::*;

type Route = Arc<dyn Fn(&str, &str, &str) -> (u16, String, String) + Send + Sync>;

async fn serve(
    route: impl Fn(&str, &str, &str, &str) -> (u16, String, String) + Send + Sync + 'static,
) -> (
    String,
    tokio::sync::mpsc::UnboundedReceiver<(String, String)>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let (seen_tx, seen) = tokio::sync::mpsc::unbounded_channel();
    let route: Route = {
        let base = base.clone();
        Arc::new(move |method, path, body| route(&base, method, path, body))
    };
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut read = Vec::new();
            let mut buffer = [0_u8; 8192];
            let (head, body) = loop {
                let n = stream.read(&mut buffer).await.expect("read");
                read.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&read).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|n| n.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if body.len() >= length || n == 0 {
                        break (head.to_owned(), body.to_owned());
                    }
                }
            };
            let mut first = head.lines().next().unwrap_or_default().split(' ');
            let method = first.next().unwrap_or_default().to_owned();
            let path = first.next().unwrap_or_default().to_owned();
            let _ = seen_tx.send((format!("{method} {path}"), body.clone()));
            let (status, headers, reply) = route(&method, &path, &body);
            let response = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            );
            let _ = stream.write_all(response.as_bytes()).await;
        }
    });
    (base, seen)
}

fn sign_in(base: &str, method: &str, path: &str, body: &str) -> (u16, String, String) {
    let none = String::new();
    match (method, path) {
        ("POST", "/mcp") => (
            401,
            format!(
                "www-authenticate: Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource/mcp\", scope=\"read\"\r\n"
            ),
            none,
        ),
        ("GET", "/.well-known/oauth-protected-resource/mcp") => (
            200,
            none,
            json!({ "resource": format!("{base}/mcp"), "authorization_servers": [format!("{base}/auth")], "scopes_supported": ["read", "write"] }).to_string(),
        ),
        ("GET", "/.well-known/oauth-authorization-server/auth") => (
            200,
            none,
            json!({
                "issuer": format!("{base}/auth"),
                "authorization_endpoint": format!("{base}/auth/authorize"),
                "token_endpoint": format!("{base}/auth/token"),
                "registration_endpoint": format!("{base}/auth/register"),
                "code_challenge_methods_supported": ["S256"],
                "authorization_response_iss_parameter_supported": true,
            })
            .to_string(),
        ),
        ("POST", "/auth/register") => (201, none, json!({ "client_id": "c1" }).to_string()),
        ("POST", "/auth/token") if body.contains("grant_type=authorization_code") => (
            200,
            none,
            json!({ "access_token": "a1", "refresh_token": "r1", "expires_in": 3600, "token_type": "Bearer" }).to_string(),
        ),
        ("POST", "/auth/token") if body.contains("refresh_token=r1") => (
            200,
            none,
            json!({ "access_token": "a2", "expires_in": 60, "token_type": "Bearer" }).to_string(),
        ),
        ("POST", "/auth/token") => (
            400,
            none,
            json!({ "error": "invalid_grant" }).to_string(),
        ),
        _ => (404, none, String::new()),
    }
}

fn param(url: &str, key: &str) -> Option<String> {
    Url::parse(url)
        .expect("a URL")
        .query_pairs()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.into_owned())
}

fn form(body: &str, key: &str) -> Option<String> {
    Url::parse(&format!("http://form/?{body}"))
        .expect("a form")
        .query_pairs()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.into_owned())
}

#[tokio::test]
async fn a_login_registers_dotori_and_trades_the_browsers_code_for_tokens_bound_to_the_server() {
    let (base, mut seen) = serve(sign_in).await;
    let server = format!("{base}/mcp");

    let pages = Arc::new(Pages {
        came_back: String::from("<p>signed in</p>"),
        ..Pages::default()
    });
    let started = start(
        std::slice::from_ref(&server),
        Wanted {
            pages: Some(&pages),
            ..Wanted::default()
        },
    )
    .await
    .expect("started");
    let url = started.authorize_url.to_string();
    assert!(url.starts_with(&format!("{base}/auth/authorize?")), "{url}");
    assert_eq!(param(&url, "client_id").as_deref(), Some("c1"));
    assert_eq!(
        param(&url, "code_challenge_method").as_deref(),
        Some("S256")
    );
    assert_eq!(param(&url, "resource"), Some(server.clone()));
    assert_eq!(param(&url, "scope").as_deref(), Some("read"));
    let back = param(&url, "redirect_uri").expect("a way back");
    assert!(back.starts_with("http://127.0.0.1:"), "{back}");
    let state = param(&url, "state").expect("a state");

    let browser = dotori_http::client().build().expect("a client");
    let issuer = format!("{base}/auth");
    let visits = tokio::spawn(async move {
        let stranger = browser
            .get(format!("{back}?code=evil&state=other&iss={issuer}"))
            .send()
            .await
            .expect("answered");
        assert_eq!(stranger.status(), 200);
        browser
            .get(format!("{back}?code=good&state={state}&iss={issuer}"))
            .send()
            .await
            .expect("answered")
            .text()
            .await
            .expect("a page")
    });
    let credential = started
        .finish(Duration::from_secs(10), 1_000)
        .await
        .expect("signed in");
    assert_eq!(visits.await.expect("visited"), "<p>signed in</p>");

    assert_eq!(credential.access_token.expose(), "a1");
    assert_eq!(
        credential.refresh_token,
        Some(Secret::from(String::from("r1")))
    );
    assert_eq!(credential.expires_at_ms, Some(1_000 + 3_600_000));
    assert_eq!(credential.resources, std::slice::from_ref(&server));
    let mut token_body = None;
    while let Ok((line, body)) = seen.try_recv() {
        if line == "POST /auth/token" {
            token_body = Some(body.clone());
        }
        if line == "POST /auth/register" {
            let asked: Value = serde_json::from_str(&body).expect("json");
            assert_eq!(asked["application_type"], "native");
        }
    }
    let token_body = token_body.expect("the code was traded");
    assert_eq!(form(&token_body, "code").as_deref(), Some("good"));
    assert_eq!(form(&token_body, "resource"), Some(server.clone()));
    let verifier = form(&token_body, "code_verifier").expect("a verifier");
    assert_eq!(
        param(&url, "code_challenge"),
        Some(code_challenge(&verifier))
    );

    let refreshed = refresh(&credential, 5_000).await.expect("refreshed");
    assert_eq!(refreshed.access_token.expose(), "a2");
    assert_eq!(
        refreshed.refresh_token,
        Some(Secret::from(String::from("r1"))),
        "kept"
    );
    assert_eq!(refreshed.expires_at_ms, Some(65_000));
    let stale = Credential {
        refresh_token: Some(Secret::new(String::from("gone"))),
        ..credential
    };
    assert!(matches!(
        refresh(&stale, 5_000).await,
        Err(RefreshFailed::Refused(_))
    ));
}

#[tokio::test]
async fn a_browser_on_another_device_hands_back_where_it_ended() {
    let (base, _seen) = serve(sign_in).await;
    let started = start(&[format!("{base}/mcp")], Wanted::default())
        .await
        .expect("started");
    let url = started.authorize_url.to_string();
    let back = param(&url, "redirect_uri").expect("a way back");
    let state = param(&url, "state").expect("a state");
    let ended = format!("code=good&state={state}&iss={base}/auth");
    let way = started.way_back();
    assert!(!way.hand("not an address"));
    assert!(!way.hand(&format!("{base}/callback?{ended}")), "elsewhere");
    assert!(!way.hand(&format!("{back}?code=evil&state=other&iss={base}/auth")));
    assert!(way.hand(&format!(" {back}?{ended} ")));
    let credential = started
        .finish(Duration::from_secs(10), 1_000)
        .await
        .expect("signed in");
    assert_eq!(credential.access_token.expose(), "a1");
}

#[tokio::test]
async fn the_way_back_shows_the_apps_pages_and_nothing_else() {
    let (base, _seen) = serve(sign_in).await;
    let pages = Arc::new(Pages {
        came_back: String::from("<p>done</p>"),
        went_wrong: String::from("<p>not done</p>"),
    });
    let started = start(
        &[format!("{base}/mcp")],
        Wanted {
            pages: Some(&pages),
            ..Wanted::default()
        },
    )
    .await
    .expect("started");
    let back = param(started.authorize_url.as_str(), "redirect_uri").expect("a way back");
    let origin = back.trim_end_matches("/callback").to_owned();
    let state = param(started.authorize_url.as_str(), "state").expect("a state");
    let visits = tokio::spawn(async move {
        let other = dotori_http::client()
            .build()
            .expect("a client")
            .get(format!("{origin}/other"))
            .send()
            .await
            .expect("answered")
            .status();
        let wrong = dotori_http::client()
            .build()
            .expect("a client")
            .get(format!("{back}?error=access_denied&state={state}"))
            .send()
            .await
            .expect("answered")
            .text()
            .await
            .expect("read");
        (other, wrong)
    });
    let ended = started.finish(Duration::from_secs(10), 0).await;
    assert_eq!(
        ended.map_err(|unsigned| unsigned.snag).err(),
        Some(Snag::Ended)
    );
    let (other, wrong) = visits.await.expect("visited");
    assert_eq!(other, 404);
    assert_eq!(wrong, "<p>not done</p>");
}

#[tokio::test]
async fn a_way_back_from_another_issuer_or_without_one_ends_the_login() {
    let (base, _seen) = serve(sign_in).await;
    for iss in [String::from("&iss=https://evil.example"), String::new()] {
        let started = start(&[format!("{base}/mcp")], Wanted::default())
            .await
            .expect("started");
        let back = param(started.authorize_url.as_str(), "redirect_uri").expect("a way back");
        let state = param(started.authorize_url.as_str(), "state").expect("a state");
        tokio::spawn(async move {
            let _ = dotori_http::client()
                .build()
                .expect("a client")
                .get(format!("{back}?code=x&state={state}{iss}"))
                .send()
                .await;
        });
        let ended = started.finish(Duration::from_secs(10), 0).await;
        assert!(ended.is_err(), "{ended:?}");
    }
}

#[tokio::test]
async fn a_server_that_publishes_nothing_about_a_login_needs_none_and_one_without_pkce_is_refused()
{
    let (base, _seen) = serve(|_, method, _, _| match method {
        "POST" => (200, String::new(), String::from("{}")),
        _ => (404, String::new(), String::new()),
    })
    .await;
    assert!(matches!(
        start(&[format!("{base}/mcp")], Wanted::default()).await,
        Err(NotStarted::NotNeeded)
    ));

    let (base, _seen) = serve(|base, method, path, body| {
        if path.starts_with("/.well-known/oauth-authorization-server") {
            return (
                200,
                String::new(),
                json!({ "issuer": format!("{base}/auth"), "authorization_endpoint": "x", "token_endpoint": "y" }).to_string(),
            );
        }
        sign_in(base, method, path, body)
    })
    .await;
    let refused = start(&[format!("{base}/mcp")], Wanted::default()).await;
    assert!(matches!(
        &refused,
        Err(NotStarted::Failed(Unsigned { snag: Snag::Unusable, why })) if why.contains("PKCE")
    ));
}

#[test]
fn challenges_read_quoted_and_bare_values() {
    let read = challenge(
        r#"Bearer error="insufficient_scope", scope="files:read files:write", resource_metadata="https://a.example/.well-known/oauth-protected-resource", error_description="needs \"more\"""#,
    )
    .expect("a bearer challenge");
    assert_eq!(read.error.as_deref(), Some("insufficient_scope"));
    assert_eq!(read.scope.as_deref(), Some("files:read files:write"));
    assert_eq!(
        read.resource_metadata.as_deref(),
        Some("https://a.example/.well-known/oauth-protected-resource")
    );
    assert_eq!(
        challenge("bearer realm=OAuth,scope=default").and_then(|read| read.scope),
        Some(String::from("default"))
    );
    assert_eq!(challenge("Basic realm=\"x\""), None);
}

#[test]
fn a_resource_is_named_without_fragment_case_or_a_lone_trailing_slash() {
    assert_eq!(
        canonical("HTTPS://MCP.Example.com/mcp/#x").as_deref(),
        Ok("https://mcp.example.com/mcp")
    );
    assert_eq!(
        canonical("https://mcp.example.com/").as_deref(),
        Ok("https://mcp.example.com")
    );
    assert_eq!(
        canonical("https://mcp.example.com:8443").as_deref(),
        Ok("https://mcp.example.com:8443")
    );
}

#[tokio::test]
async fn a_connection_that_sends_nothing_does_not_hold_up_the_sign_in() {
    let (base, _seen) = serve(sign_in).await;
    let started = start(&[format!("{base}/mcp")], Wanted::default())
        .await
        .expect("started");
    let url = started.authorize_url.to_string();
    let back = param(&url, "redirect_uri").expect("a way back");
    let state = param(&url, "state").expect("a state");
    let issuer = format!("{base}/auth");
    let port = Url::parse(&back)
        .expect("an address")
        .port()
        .expect("a port");
    let idle = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connected");
    let visits = tokio::spawn(async move {
        dotori_http::client()
            .build()
            .expect("a client")
            .get(format!("{back}?code=good&state={state}&iss={issuer}"))
            .send()
            .await
            .expect("answered")
    });

    let credential = started
        .finish(Duration::from_secs(5), 1_000)
        .await
        .expect("signed in");

    assert_eq!(credential.access_token.expose(), "a1");
    assert_eq!(visits.await.expect("visited").status(), 200);
    drop(idle);
}

#[test]
fn metadata_is_looked_for_where_mcp_says_in_its_order() {
    assert_eq!(
        resource_metadata_urls("https://a.example/public/mcp").expect("urls"),
        [
            "https://a.example/.well-known/oauth-protected-resource/public/mcp",
            "https://a.example/.well-known/oauth-protected-resource",
        ]
    );
    assert_eq!(
        authorization_metadata_urls("https://auth.example/tenant1").expect("urls"),
        [
            "https://auth.example/.well-known/oauth-authorization-server/tenant1",
            "https://auth.example/.well-known/openid-configuration/tenant1",
            "https://auth.example/tenant1/.well-known/openid-configuration",
        ]
    );
    assert_eq!(
        authorization_metadata_urls("https://auth.example").expect("urls"),
        [
            "https://auth.example/.well-known/oauth-authorization-server",
            "https://auth.example/.well-known/openid-configuration",
        ]
    );
}

#[test]
fn more_permission_keeps_what_the_earlier_login_had() {
    let more = Challenge {
        scope: Some(String::from("write")),
        error: Some(String::from("insufficient_scope")),
        ..Challenge::default()
    };
    assert_eq!(
        scopes(&more, &[], Some("read write")).as_deref(),
        Some("write read")
    );
    let first = Challenge::default();
    let listed = [String::from("a"), String::from("b")];
    assert_eq!(scopes(&first, &listed, None).as_deref(), Some("a b"));
    assert_eq!(scopes(&first, &[], None), None);
}

#[test]
fn the_code_challenge_is_the_unpadded_base64url_sha256_of_the_verifier() {
    assert_eq!(
        code_challenge("dBjftJeZ4CVP-mJ92K1fXNuGnnbOJq7YUjTH0zXa5hZr"),
        "wAKwFG1XRrt-uUDweKpjLVJwgt3utsn5yOXzALA_hPM"
    );
}

const GOOGLE_SCOPES: &str = "mail.modify calendar";

fn google(base: &str, method: &str, path: &str, body: &str) -> (u16, String, String) {
    let none = String::new();
    let tool = |name: &str| format!("{base}/{name}/mcp/v1");
    match (method, path) {
        ("POST", "/gmail/mcp/v1" | "/calendar/mcp/v1") => (400, none, String::from("{}")),
        ("GET", "/.well-known/oauth-protected-resource/gmail/mcp/v1") => (
            200,
            none,
            json!({ "resource": tool("gmail"), "authorization_servers": [format!("{base}/google/")], "scopes_supported": ["mail.metadata", "mail.modify"] }).to_string(),
        ),
        ("GET", "/.well-known/oauth-protected-resource/calendar/mcp/v1") => (
            200,
            none,
            json!({ "resource": tool("calendar"), "authorization_servers": [format!("{base}/google/")] }).to_string(),
        ),
        ("GET", "/.well-known/oauth-authorization-server/google") => (
            200,
            none,
            json!({
                "issuer": format!("{base}/google"),
                "authorization_endpoint": format!("{base}/google/authorize"),
                "token_endpoint": format!("{base}/google/token"),
                "code_challenge_methods_supported": ["S256"],
                "authorization_response_iss_parameter_supported": true,
            })
            .to_string(),
        ),
        ("GET", authorize) if authorize.starts_with("/google/authorize?") => {
            let url = format!("{base}{authorize}");
            let back = format!(
                "{}?code=good&state={}&iss={base}/google",
                param(&url, "redirect_uri").unwrap_or_default(),
                param(&url, "state").unwrap_or_default(),
            );
            (302, format!("location: {back}\r\n"), String::new())
        }
        ("POST", "/google/token") if form(body, "client_secret").as_deref() != Some("shh") => {
            (400, none, json!({ "error": "invalid_client" }).to_string())
        }
        ("POST", "/google/token") if body.contains("grant_type=authorization_code") => {
            (
                200,
                none,
                json!({ "access_token": "g1", "refresh_token": "gr1", "expires_in": 3600, "token_type": "Bearer" }).to_string(),
            )
        }
        ("POST", "/google/token") if body.contains("refresh_token=gr1") => (
            200,
            none,
            json!({ "access_token": "g2", "expires_in": 3600, "token_type": "Bearer" }).to_string(),
        ),
        _ => (404, none, String::new()),
    }
}

fn form_all(body: &str, key: &str) -> Vec<String> {
    Url::parse(&format!("http://form/?{body}"))
        .expect("a form")
        .query_pairs()
        .filter(|(name, _)| name == key)
        .map(|(_, value)| value.into_owned())
        .collect()
}

#[tokio::test]
async fn one_login_covers_servers_that_answer_without_a_challenge_and_name_the_issuer_with_a_slash()
{
    let (base, mut seen) = serve(google).await;
    let servers = [
        format!("{base}/gmail/mcp/v1"),
        format!("{base}/calendar/mcp/v1"),
    ];
    let own = OwnClient {
        id: String::from("mine.apps"),
        secret: Some(Secret::new(String::from("shh"))),
    };

    let started = start(
        &servers,
        Wanted {
            client: Some(&own),
            scope: Some(GOOGLE_SCOPES),
            ..Wanted::default()
        },
    )
    .await
    .expect("started");

    let url = started.authorize_url.to_string();
    assert!(
        url.starts_with(&format!("{base}/google/authorize?")),
        "{url}"
    );
    let resources: Vec<String> = Url::parse(&url)
        .expect("a URL")
        .query_pairs()
        .filter(|(name, _)| name == "resource")
        .map(|(_, value)| value.into_owned())
        .collect();
    assert_eq!(resources, servers);
    assert_eq!(param(&url, "scope").as_deref(), Some(GOOGLE_SCOPES));
    assert_eq!(param(&url, "client_id").as_deref(), Some("mine.apps"));

    let walked = dotori_http::client()
        .build()
        .expect("a client")
        .get(&url)
        .send()
        .await
        .expect("answered");
    let back = walked
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .expect("sent back")
        .to_owned();
    let visit = tokio::spawn(async move {
        dotori_http::client()
            .build()
            .expect("a client")
            .get(back)
            .send()
            .await
            .expect("answered")
    });
    let credential = started
        .finish(Duration::from_secs(10), 1_000)
        .await
        .expect("signed in");
    assert_eq!(visit.await.expect("visited").status(), 200);

    assert_eq!(credential.issuer, format!("{base}/google"));
    assert_eq!(credential.resources, servers);
    assert_eq!(
        credential.client_secret,
        Some(Secret::from(String::from("shh")))
    );
    assert_eq!(
        credential.refresh_token,
        Some(Secret::from(String::from("gr1")))
    );
    let mut traded = None;
    while let Ok((line, body)) = seen.try_recv() {
        if line == "POST /google/token" {
            traded = Some(body);
        }
    }
    assert_eq!(form_all(&traded.expect("traded"), "resource"), servers);

    let refreshed = refresh(&credential, 5_000).await.expect("refreshed");
    assert_eq!(refreshed.access_token.expose(), "g2");
}

#[tokio::test]
async fn a_server_that_publishes_its_sign_in_needs_a_login_even_when_the_probe_is_not_refused() {
    let (base, _seen) = serve(google).await;
    let started = start(&[format!("{base}/gmail/mcp/v1")], Wanted::default()).await;
    assert!(
        matches!(started, Err(NotStarted::NeedsClientId)),
        "{started:?}"
    );
}

#[tokio::test]
async fn servers_that_name_different_authorization_servers_cannot_share_a_login() {
    let (base, _seen) = serve(|base, method, path, body| {
        if path == "/.well-known/oauth-protected-resource/calendar/mcp/v1" {
            return (
                200,
                String::new(),
                json!({ "resource": format!("{base}/calendar/mcp/v1"), "authorization_servers": ["https://other.example"] }).to_string(),
            );
        }
        google(base, method, path, body)
    })
    .await;
    let own = OwnClient {
        id: String::from("mine"),
        secret: None,
    };
    let started = start(
        &[
            format!("{base}/gmail/mcp/v1"),
            format!("{base}/calendar/mcp/v1"),
        ],
        Wanted {
            client: Some(&own),
            ..Wanted::default()
        },
    )
    .await;
    assert!(matches!(started, Err(NotStarted::Failed(_))), "{started:?}");
}

#[tokio::test]
async fn a_part_that_takes_no_login_is_left_out_of_the_sign_in_of_the_others() {
    let (guarded, _seen) = serve(google).await;
    let (open, _seen) = serve(|_, method, _, _| match method {
        "POST" => (200, String::new(), String::from("{}")),
        _ => (404, String::new(), String::new()),
    })
    .await;
    let own = OwnClient {
        id: String::from("mine"),
        secret: Some(Secret::new(String::from("hush"))),
    };
    let started = start(
        &[format!("{open}/mcp"), format!("{guarded}/gmail/mcp/v1")],
        Wanted {
            client: Some(&own),
            ..Wanted::default()
        },
    )
    .await
    .expect("the guarded part signs in");
    let url = started.authorize_url.url().clone();
    let resources: Vec<String> = url
        .query_pairs()
        .filter(|(key, _)| key == "resource")
        .map(|(_, value)| value.into_owned())
        .collect();
    assert_eq!(resources, [format!("{guarded}/gmail/mcp/v1")]);

    assert!(matches!(
        start(&[format!("{open}/mcp")], Wanted::default()).await,
        Err(NotStarted::NotNeeded)
    ));
}

#[test]
fn secrets_stay_out_of_debug_output() {
    let credential = Credential {
        issuer: String::from("https://issuer.example"),
        token_endpoint: dotori_http::WebAddress::parse("https://issuer.example/token")
            .expect("a web address"),
        client_id: String::from("client"),
        client_secret: Some(Secret::new(String::from("client-secret-value"))),
        resources: vec![String::from("https://server.example/mcp")],
        scope: None,
        access_token: Secret::new(String::from("access-token-value")),
        refresh_token: Some(Secret::new(String::from("refresh-token-value"))),
        expires_at_ms: None,
    };
    let own = OwnClient {
        id: String::from("client"),
        secret: Some(Secret::new(String::from("own-secret-value"))),
    };
    let shown = format!("{credential:?} {own:?}");
    for secret in [
        "client-secret-value",
        "access-token-value",
        "refresh-token-value",
        "own-secret-value",
    ] {
        assert!(!shown.contains(secret), "{shown}");
    }
    assert!(shown.contains("client"));
}

async fn refused_naming(key: &'static str, named: &'static str) -> String {
    let (base, _seen) = serve(move |base, method, path, body| {
        let (status, headers, reply) = sign_in(base, method, path, body);
        if path.starts_with("/.well-known/oauth-authorization-server") {
            let mut metadata: Value = serde_json::from_str(&reply).expect("json");
            metadata[key] = json!(named);
            return (status, headers, metadata.to_string());
        }
        if path.starts_with("/.well-known/oauth-protected-resource")
            && key == "authorization_servers"
        {
            let mut metadata: Value = serde_json::from_str(&reply).expect("json");
            metadata[key] = json!([named]);
            return (status, headers, metadata.to_string());
        }
        if method == "POST" && path == "/mcp" && key == "resource_metadata" {
            return (
                401,
                format!("www-authenticate: Bearer resource_metadata=\"{named}\"\r\n"),
                String::new(),
            );
        }
        (status, headers, reply)
    })
    .await;
    match start(&[format!("{base}/mcp")], Wanted::default()).await {
        Err(NotStarted::Failed(Unsigned {
            snag: Snag::Unusable,
            why,
        })) => why,
        other => panic!("{key} = {named} was not refused: {other:?}"),
    }
}

#[tokio::test]
async fn a_sign_in_that_names_anything_but_a_web_page_is_refused_before_anything_opens() {
    for key in [
        "authorization_endpoint",
        "token_endpoint",
        "registration_endpoint",
        "authorization_servers",
        "resource_metadata",
    ] {
        for named in [
            "file:///C:/Windows/System32/calc.exe",
            "search-ms:query=x&crumb=location:\\\\evil\\share",
            "smb://evil.example/share",
            "javascript:alert(1)",
            "ms-settings:privacy",
            "dotori-custom://open",
            "http://auth.example.com/authorize",
            "https://owner:pass@auth.example.com/authorize",
        ] {
            let why = refused_naming(key, named).await;
            assert!(!why.is_empty(), "{key} = {named}");
        }
    }
}

#[test]
fn a_connector_off_this_machine_signs_in_only_at_public_addresses() {
    let public = Reach::of(&[String::from("https://mcp.example.com/mcp")]);
    assert_eq!(public, Reach::Public);
    assert!(public.admit("https://auth.example.com/token").is_ok());
    for private in [
        "https://10.0.0.1/token",
        "https://192.168.1.1/token",
        "https://169.254.169.254/latest",
        "https://[::1]/token",
        "https://127.0.0.1/token",
        "http://127.0.0.1:8080/token",
        "https://localhost/token",
    ] {
        assert!(public.admit(private).is_err(), "{private}");
    }
    let local = Reach::of(&[String::from("http://127.0.0.1:3000/mcp")]);
    assert_eq!(local, Reach::Local);
    assert!(local.admit("http://127.0.0.1:3000/token").is_ok());
    assert!(local.admit("file:///etc/passwd").is_err());
    assert_eq!(
        Reach::of(&[
            String::from("http://127.0.0.1:3000/mcp"),
            String::from("https://mcp.example.com/mcp"),
        ]),
        Reach::Public
    );
}

#[tokio::test]
async fn a_kept_login_of_a_public_server_is_not_refreshed_at_a_private_address() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let port = listener.local_addr().expect("address").port();
    let credential = Credential {
        issuer: String::from("https://issuer.example"),
        token_endpoint: dotori_http::WebAddress::parse(&format!("http://127.0.0.1:{port}/token"))
            .expect("a web address"),
        client_id: String::from("client"),
        client_secret: None,
        resources: vec![String::from("https://server.example/mcp")],
        scope: None,
        access_token: Secret::new(String::from("a1")),
        refresh_token: Some(Secret::new(String::from("r1"))),
        expires_at_ms: None,
    };
    assert!(matches!(
        refresh(&credential, 0).await,
        Err(RefreshFailed::Refused(_))
    ));
    assert!(
        tokio::time::timeout(Duration::from_millis(200), listener.accept())
            .await
            .is_err(),
        "nothing was sent"
    );
}

#[tokio::test]
async fn a_sign_in_answer_larger_than_any_sign_in_sends_is_not_read() {
    let padded = |reply: String| format!("{reply}{}", " ".repeat(256 * 1024 + 1 - reply.len()));
    let (base, _seen) = serve(move |base, method, path, body| {
        let (status, headers, reply) = sign_in(base, method, path, body);
        if path.starts_with("/.well-known/oauth-authorization-server") {
            return (status, headers, padded(reply));
        }
        (status, headers, reply)
    })
    .await;
    assert!(matches!(
        start(&[format!("{base}/mcp")], Wanted::default()).await,
        Err(NotStarted::Failed(Unsigned { snag: Snag::Unusable, why })) if why.contains("does not describe")
    ));

    let (base, _seen) = serve(move |base, method, path, body| {
        let (status, headers, reply) = sign_in(base, method, path, body);
        if path == "/auth/token" {
            return (status, headers, padded(reply));
        }
        (status, headers, reply)
    })
    .await;
    let credential = Credential {
        issuer: format!("{base}/auth"),
        token_endpoint: dotori_http::WebAddress::parse(&format!("{base}/auth/token"))
            .expect("a web address"),
        client_id: String::from("c1"),
        client_secret: None,
        resources: vec![format!("{base}/mcp")],
        scope: None,
        access_token: Secret::new(String::from("a1")),
        refresh_token: Some(Secret::new(String::from("r1"))),
        expires_at_ms: None,
    };
    assert!(matches!(
        refresh(&credential, 0).await,
        Err(RefreshFailed::Unreached(why)) if why.contains("larger than")
    ));
}

#[test]
fn a_token_said_to_last_longer_than_time_can_count_never_runs_out() {
    let kept = given(
        Credential {
            issuer: String::from("https://issuer.example"),
            token_endpoint: dotori_http::WebAddress::parse("https://issuer.example/token")
                .expect("a web address"),
            client_id: String::from("client"),
            client_secret: None,
            resources: Vec::new(),
            scope: None,
            access_token: Secret::new(String::from("old")),
            refresh_token: Some(Secret::new(String::from("refresh"))),
            expires_at_ms: None,
        },
        &json!({ "access_token": "new", "expires_in": i64::MAX }),
        1_700_000_000_000,
    );

    assert_eq!(kept.expires_at_ms, Some(i64::MAX));
    assert!(!kept.due(1_700_000_000_000));
    let long_gone = Credential {
        expires_at_ms: Some(i64::MIN),
        ..kept
    };
    assert!(long_gone.due(0));
}
