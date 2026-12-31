use std::path::PathBuf;
use std::time::Duration;

use dotori_link::window::ToWindow;
use tokio::time;

use super::*;

fn folder() -> PathBuf {
    dotori_testing::place("forms")
}

fn forms(folder: &std::path::Path) -> (Arc<Forms>, Arc<AppChannel>, Arc<Vault>) {
    let (app, _) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let vault = Arc::new(Vault::without_keychain(folder));
    (
        Arc::new(Forms::new(
            Arc::clone(&app),
            Arc::clone(&vault),
            folder.join("settings.sqlite3"),
        )),
        app,
        vault,
    )
}

async fn shown(
    lines: &mut tokio::sync::broadcast::Receiver<dotori_connectors::channel::app::Published>,
) -> ToWindow {
    let published = time::timeout(Duration::from_secs(5), lines.recv())
        .await
        .expect("in time")
        .expect("published");
    serde_json::from_str(&published.line).expect("a window line")
}

fn happened(said: &str) -> &str {
    let (_, told) = said.split_once('\n').expect("headed by the card");
    let happened = told
        .split_once("\n<next>")
        .map_or(told, |(happened, _)| happened);
    assert!(
        !happened.contains('`') && !happened.contains("vault("),
        "what happened names no code: {happened}"
    );
    happened
}

fn typed(pairs: &[(&str, &str)]) -> Typed {
    Some(
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), Secret::from(*value)))
            .collect(),
    )
}

#[tokio::test]
async fn a_token_the_owner_types_goes_to_the_vault_and_the_model_hears_only_its_name() {
    let folder = folder();
    let (forms, app, vault) = forms(&folder);
    let mut lines = app.published();
    let running = {
        let forms = Arc::clone(&forms);
        tokio::spawn(async move {
            let asked =
                Asked::parse(r#"{"what":"secret","name":"todoist","hosts":["API.todoist.com"]}"#)
                    .expect("asked");
            forms.run(7, asked).await
        })
    };
    let ToWindow::Form { id, form, .. } = shown(&mut lines).await else {
        panic!("a form card is shown");
    };
    assert_eq!(id, 7);
    assert_eq!(
        form,
        Form::Secret {
            name: String::from("todoist"),
            hosts: vec![String::from("api.todoist.com")],
            login: false,
            commands: false,
            replaces: None,
        }
    );
    forms.fill((8, typed(&[(form::VALUE, "wrong card")])));
    forms.fill((7, typed(&[(form::VALUE, "tok-123")])));

    let said = running
        .await
        .expect("ran")
        .expect("said")
        .expect("answered");
    let happened = happened(&said);
    assert!(
        happened.contains("todoist") && happened.contains("api.todoist.com"),
        "{said}"
    );
    assert!(!said.contains("tok-123"), "{said}");
    assert_eq!(closed_of(shown(&mut lines).await), (7, Closed::Kept));
    assert_eq!(
        secrets::named(&vault).expect("listed"),
        vec![secrets::Named {
            name: String::from("todoist"),
            hosts: vec![String::from("api.todoist.com")],
            id: None,
            commands: false
        }]
    );
}

#[tokio::test]
async fn a_card_put_off_or_left_empty_keeps_nothing_and_says_so() {
    let folder = folder();
    let (forms, app, vault) = forms(&folder);
    let mut lines = app.published();
    for (id, answer, closed) in [
        (1, None, Closed::Later),
        (
            2,
            typed(&[(form::ID, "me"), (form::PASSWORD, "")]),
            Closed::Failed {
                why: String::from("the owner left the id or password empty, so nothing was kept"),
            },
        ),
    ] {
        let running = {
            let forms = Arc::clone(&forms);
            tokio::spawn(async move {
                let asked = Asked::parse(
                    r#"{"what":"secret","name":"shop","hosts":["www.shop.com"],"login":true}"#,
                )
                .expect("asked");
                forms.run(id, asked).await
            })
        };
        assert!(matches!(shown(&mut lines).await, ToWindow::Form { .. }));
        forms.fill((id, answer));
        running.await.expect("ran").expect("said");
        assert_eq!(closed_of(shown(&mut lines).await), (id, closed));
    }
    assert!(crate::accounts::sites(&vault).expect("sites").is_empty());
}

#[tokio::test]
async fn a_login_for_a_linked_site_shows_the_name_the_owner_gave_it_and_adds_an_account() {
    let folder = folder();
    let (forms, app, vault) = forms(&folder);
    secrets::keep_login(&vault, "장보기", "www.shop.com", "me", "pw").expect("kept");
    let mut lines = app.published();
    let running = {
        let forms = Arc::clone(&forms);
        tokio::spawn(async move {
            let asked = Asked::parse(
                r#"{"what":"secret","name":"shop","hosts":["www.shop.com"],"login":true}"#,
            )
            .expect("asked");
            forms.run(3, asked).await
        })
    };
    let ToWindow::Form { form, .. } = shown(&mut lines).await else {
        panic!("a form card is shown");
    };
    assert_eq!(
        form,
        Form::Secret {
            name: String::from("장보기"),
            hosts: vec![String::from("www.shop.com")],
            login: true,
            commands: false,
            replaces: None,
        }
    );
    forms.fill((3, typed(&[(form::ID, "you"), (form::PASSWORD, "pw2")])));
    let said = running
        .await
        .expect("ran")
        .expect("said")
        .expect("answered");
    assert!(said.contains("vault('www.shop.com')"), "{said}");
    let named: Vec<(String, Option<String>)> = crate::accounts::sites(&vault)
        .expect("sites")
        .into_iter()
        .map(|site| (site.site, site.id))
        .collect();
    assert_eq!(
        named,
        [
            (String::from("장보기"), Some(String::from("me"))),
            (String::from("장보기"), Some(String::from("you")))
        ]
    );
}

#[tokio::test]
async fn an_id_and_password_for_a_mailbox_go_to_all_its_hosts_from_one_card() {
    let folder = folder();
    let (forms, app, vault) = forms(&folder);
    let mut lines = app.published();
    for (id, input, replaces) in [
        (
            1,
            r#"{"what":"secret","name":"mail","hosts":["imap.mail.example","smtp.mail.example"],"login":true}"#,
            None,
        ),
        (
            2,
            r#"{"what":"secret","name":"mail","hosts":["imap.mail.example"],"login":true}"#,
            Some(2),
        ),
    ] {
        let running = {
            let forms = Arc::clone(&forms);
            tokio::spawn(async move { forms.run(id, Asked::parse(input).expect("asked")).await })
        };
        let ToWindow::Form { form, .. } = shown(&mut lines).await else {
            panic!("a form card is shown");
        };
        let Form::Secret {
            login: true,
            commands: false,
            replaces: shown_replaces,
            hosts,
            ..
        } = form
        else {
            panic!("the card asks for an id and password");
        };
        assert_eq!(shown_replaces.map(|hosts| hosts.len()), replaces);
        forms.fill((
            id,
            typed(&[(form::ID, "me@mail.example"), (form::PASSWORD, "pw-7788")]),
        ));
        let said = running
            .await
            .expect("ran")
            .expect("said")
            .expect("answered");
        assert!(said.contains("vault('mail')"), "{said}");
        assert!(!said.contains("pw-7788"), "{said}");
        assert_eq!(closed_of(shown(&mut lines).await), (id, Closed::Kept));
        assert_eq!(
            secrets::named(&vault).expect("listed"),
            vec![secrets::Named {
                name: String::from("mail"),
                hosts,
                id: Some(String::from("me@mail.example")),
                commands: false
            }]
        );
    }
    assert!(crate::accounts::sites(&vault).expect("sites").is_empty());
}

#[test]
fn a_card_the_model_asked_for_wrongly_is_refused() {
    for input in [
        r#"{"what":"connector","name":"x","hosts":["a.com"]}"#,
        r#"{"what":"connector","name":"My Server","address":"https://a.com/mcp"}"#,
        r#"{"what":"connector","name":"x","address":"a.com/mcp"}"#,
        r#"{"what":"connector","name":"x","address":"http://a.com/mcp","token":true}"#,
        r#"{"what":"secret","name":"x","hosts":["https://a.com"]}"#,
        r#"{"what":"secret","name":"a:b","hosts":["a.com"]}"#,
    ] {
        assert!(Asked::parse(input).is_err(), "{input} is refused");
    }
}

async fn connector_card(
    forms: &Arc<Forms>,
    lines: &mut tokio::sync::broadcast::Receiver<dotori_connectors::channel::app::Published>,
    id: u64,
    input: &'static str,
    typed: Typed,
) -> (Form, Result<String, String>) {
    let running = {
        let forms = Arc::clone(forms);
        tokio::spawn(async move { forms.run(id, Asked::parse(input).expect("asked")).await })
    };
    let ToWindow::Form { form, .. } = shown(lines).await else {
        panic!("a form card is shown");
    };
    forms.fill((id, typed));
    let said = running.await.expect("ran");
    (form, said.map(|said| said.expect("answered")))
}

fn connectors(folder: &std::path::Path) -> Vec<crate::settings::RelaySettings> {
    crate::settings::Settings::load(&folder.join("settings.sqlite3"))
        .expect("loaded")
        .mcp
}

#[tokio::test]
async fn a_connector_that_takes_a_token_keeps_it_in_the_vault_and_joins_the_settings() {
    let folder = folder();
    let (forms, app, vault) = forms(&folder);
    let mut lines = app.published();
    let (form, said) = connector_card(
        &forms,
        &mut lines,
        3,
        r#"{"what":"connector","name":"github","address":"https://api.githubcopilot.com/mcp/"}"#,
        typed(&[(form::VALUE, "ghp-123")]),
    )
    .await;

    assert_eq!(
        form,
        Form::Connector {
            name: String::from("github"),
            address: String::from("https://api.githubcopilot.com/mcp/"),
            token: true,
        }
    );
    let said = said.expect("said");
    let happened = happened(&said);
    assert!(happened.contains("github"), "{said}");
    assert!(!happened.contains("__"), "{said}");
    assert!(!said.contains("ghp-123"), "{said}");
    let kept = connectors(&folder);
    assert_eq!(kept.len(), 1);
    assert_eq!(
        kept[0].url.as_deref(),
        Some("https://api.githubcopilot.com/mcp/")
    );
    let token = kept[0].token_name.as_deref().expect("a token name");
    assert_eq!(
        vault
            .get(token)
            .expect("read")
            .map(|token| token.expose().clone()),
        Some(String::from("ghp-123"))
    );
}

#[tokio::test]
async fn a_connector_signed_in_through_the_browser_keeps_its_login_and_is_judged() {
    let folder = folder();
    let (forms, app, vault) = forms(&folder);
    let mut lines = app.published();
    let login = dotori_mcp::oauth::Credential {
        issuer: String::from("https://auth.example.com"),
        token_endpoint: dotori_http::WebAddress::parse("https://auth.example.com/token")
            .expect("a web address"),
        client_id: String::from("client"),
        client_secret: None,
        resources: vec![String::from("https://mcp.example.com/mcp")],
        scope: None,
        access_token: Secret::from("access-1"),
        refresh_token: None,
        expires_at_ms: None,
    };
    let signed_in = login.text();
    let (form, said) = connector_card(
        &forms,
        &mut lines,
        4,
        r#"{"what":"connector","name":"example","address":"https://mcp.example.com/mcp","token":false}"#,
        Some(BTreeMap::from([(
            String::from(form::SIGNED_IN),
            Secret::new(signed_in),
        )])),
    )
    .await;

    assert!(matches!(form, Form::Connector { token: false, .. }));
    let said = said.expect("said");
    assert!(
        said.contains("The owner added the connector example"),
        "{said}"
    );
    let kept = connectors(&folder);
    assert_eq!(kept[0].ask, Ask::Auto);
    assert!(kept[0].token_name.is_none());
    let stored = vault
        .get(kept[0].login.as_deref().expect("a login"))
        .expect("read")
        .expect("kept");
    assert_eq!(
        dotori_mcp::oauth::Credential::read(stored.expose()),
        Some(login)
    );
}

#[tokio::test]
async fn a_connector_card_is_refused_for_a_taken_name_and_closes_without_a_token() {
    let folder = folder();
    let (forms, app, vault) = forms(&folder);
    let mut lines = app.published();
    let (_, said) = connector_card(
        &forms,
        &mut lines,
        5,
        r#"{"what":"connector","name":"tools","address":"https://tools.example.com/mcp","token":true}"#,
        typed(&[(form::VALUE, " ")]),
    )
    .await;
    assert!(said.expect("said").contains("no token was typed"));
    assert_eq!(
        closed_of(shown(&mut lines).await),
        (
            5,
            Closed::Failed {
                why: String::from("no token was typed")
            }
        )
    );
    assert!(connectors(&folder).is_empty());

    let (_, said) = connector_card(
        &forms,
        &mut lines,
        6,
        r#"{"what":"connector","name":"tools","address":"https://tools.example.com/mcp"}"#,
        Some(BTreeMap::new()),
    )
    .await;
    said.expect("said");
    assert_eq!(connectors(&folder).len(), 1);
    let _ = shown(&mut lines).await;

    let again = forms
        .run(
            7,
            Asked::parse(
                r#"{"what":"connector","name":"tools","address":"https://other.example.com/mcp"}"#,
            )
            .expect("asked"),
        )
        .await;
    assert!(again.expect_err("refused").contains("already added"));
    assert!(vault.names().expect("names").is_empty());
}

fn closed_of(line: ToWindow) -> (u64, Closed) {
    let ToWindow::FormClosed { id, closed, said } = line else {
        panic!("not a closed card: {line:?}");
    };
    assert!(said.is_some_and(|said| !said.is_empty()));
    (id, closed)
}

#[tokio::test]
async fn a_form_card_waits_for_the_owner_until_it_is_answered() {
    let folder = folder();
    let (forms, app, _vault) = forms(&folder);
    let mut lines = app.published();
    assert!(!forms.waits());
    let running = {
        let forms = Arc::clone(&forms);
        tokio::spawn(async move {
            let asked = Asked::parse(
                r#"{"what":"connector","name":"notes","address":"https://notes.example/mcp"}"#,
            )
            .expect("asked");
            forms.run(9, asked).await
        })
    };
    let ToWindow::Form { id, .. } = shown(&mut lines).await else {
        panic!("a form card is shown");
    };
    assert!(forms.waits(), "the card waits while it shows");

    forms.fill((id, None));
    running.await.expect("ran").expect("answered");
    assert!(!forms.waits());
}

#[tokio::test]
async fn a_form_card_goes_on_showing_when_the_main_session_ends_here() {
    let folder = folder();
    let (forms, app, _vault) = forms(&folder);
    let mut lines = app.published();
    let running = {
        let forms = Arc::clone(&forms);
        tokio::spawn(async move {
            let asked = Asked::parse(
                r#"{"what":"connector","name":"notes","address":"https://notes.example/mcp"}"#,
            )
            .expect("asked");
            forms.run(9, asked).await
        })
    };
    assert!(matches!(shown(&mut lines).await, ToWindow::Form { .. }));

    forms.let_go();

    assert_eq!(running.await.expect("ran").expect("let go"), None);
    assert!(lines.try_recv().is_err());
    assert!(!forms.waits());
}

#[tokio::test]
async fn an_answer_to_a_card_from_before_dotori_started_again_closes_it() {
    let folder = folder();
    let (forms, app, _vault) = forms(&folder);
    let mut lines = app.published();
    let form = Form::Secret {
        name: String::from("github"),
        hosts: vec![String::from("api.github.com")],
        login: false,
        commands: false,
        replaces: None,
    };
    app.form(Some("dev"), 4, form.clone(), crate::asked::form_face(&form));
    assert!(matches!(shown(&mut lines).await, ToWindow::Form { .. }));

    forms.fill((4, None));

    assert_eq!(closed_of(shown(&mut lines).await), (4, Closed::Lapsed));
}

#[tokio::test]
async fn a_secret_for_commands_says_so_on_its_card_and_goes_to_the_vault_for_them() {
    let folder = folder();
    let (forms, app, vault) = forms(&folder);
    let mut lines = app.published();
    for (id, input, line) in [
        (
            1,
            r#"{"what":"secret","name":"office","hosts":["10.0.0.8"],"login":true,"commands":true}"#,
            (crate::words::words().chat.form_commands_at)("10.0.0.8"),
        ),
        (
            2,
            r#"{"what":"secret","name":"office","login":true,"commands":true}"#,
            String::from(crate::words::words().chat.form_commands),
        ),
    ] {
        let running = {
            let forms = Arc::clone(&forms);
            tokio::spawn(async move { forms.run(id, Asked::parse(input).expect("asked")).await })
        };
        let ToWindow::Form { form, .. } = shown(&mut lines).await else {
            panic!("a form card is shown");
        };
        assert_eq!(crate::asked::form_lines(&form)[0], line);
        forms.fill((id, typed(&[(form::ID, "mina"), (form::PASSWORD, "pw-1")])));
        let said = running
            .await
            .expect("ran")
            .expect("said")
            .expect("answered");
        assert!(!happened(&said).contains("pw-1"), "{said}");
        let _ = shown(&mut lines).await;
        let lent = secrets::lend(&vault, "office").expect("for commands");
        assert_eq!(lent.id.as_deref(), Some("mina"));
    }
    assert!(crate::accounts::sites(&vault).expect("sites").is_empty());
    assert!(Asked::parse(r#"{"what":"secret","name":"x"}"#).is_err());
}
