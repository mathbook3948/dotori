use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use dotori_connectors::channel::app::ToWindow;

use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn folder() -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let folder = std::env::temp_dir().join(format!("dotori-forms-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn forms(folder: &std::path::Path) -> (Arc<Forms>, Arc<AppChannel>, Arc<Vault>) {
    let (app, _) = AppChannel::bind(Secret::from("token")).expect("bound");
    let app = Arc::new(app);
    let vault = Arc::new(Vault::without_keychain(folder));
    (
        Arc::new(Forms::new(Arc::clone(&app), Arc::clone(&vault))),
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
            replaces: false,
        }
    );
    forms.fill((8, typed(&[(form::VALUE, "wrong card")])));
    forms.fill((7, typed(&[(form::VALUE, "tok-123")])));

    let said = running.await.expect("ran").expect("said");
    assert!(
        said.contains("`todoist`") && said.contains("api.todoist.com"),
        "{said}"
    );
    assert!(!said.contains("tok-123"), "{said}");
    assert_eq!(
        shown(&mut lines).await,
        ToWindow::FormClosed {
            id: 7,
            closed: Closed::Kept
        }
    );
    assert_eq!(
        secrets::named(&vault).expect("listed"),
        vec![secrets::Named {
            name: String::from("todoist"),
            hosts: vec![String::from("api.todoist.com")],
        }]
    );
    let _ = std::fs::remove_dir_all(folder);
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
        assert_eq!(shown(&mut lines).await, ToWindow::FormClosed { id, closed });
    }
    assert!(crate::accounts::sites(&vault).expect("sites").is_empty());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_card_the_model_asked_for_wrongly_is_refused() {
    for input in [
        r#"{"what":"connector","name":"x","hosts":["a.com"]}"#,
        r#"{"what":"secret","name":"x","hosts":["https://a.com"]}"#,
        r#"{"what":"secret","name":"x","hosts":["a.com","b.com"],"login":true}"#,
        r#"{"what":"secret","name":"a:b","hosts":["a.com"]}"#,
    ] {
        assert!(Asked::parse(input).is_err(), "{input} is refused");
    }
}
