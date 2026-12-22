use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use serde_json::json;

use super::*;

static NEXT: AtomicU64 = AtomicU64::new(0);

fn vault() -> Vault {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let root: PathBuf =
        std::env::temp_dir().join(format!("dotori-skill-secrets-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a folder");
    Vault::without_keychain(&root)
}

fn file(text: &str) -> Vec<Entry> {
    vec![Entry {
        path: String::from("SKILL.md"),
        text: text.to_owned(),
    }]
}

fn account(password: &str) -> String {
    json!({
        "site": "Example",
        "origin": "https://example.com",
        "id": "minji@example.com",
        "password_label": "Password",
        "password": password,
    })
    .to_string()
}

fn login() -> String {
    json!({
        "issuer": "https://issuer.example.com",
        "token_endpoint": "https://issuer.example.com/token",
        "client_id": "client-1234567",
        "client_secret": "client-secret-value",
        "resources": ["https://mcp.example.com"],
        "access_token": "access-token-value",
        "refresh_token": "refresh-token-value",
    })
    .to_string()
}

#[test]
fn a_skill_without_a_vault_secret_passes_and_an_empty_vault_refuses_nothing() {
    let vault = vault();
    assert!(
        check(
            &vault,
            &file("Open the page and log in with the vault account.")
        )
        .is_ok()
    );
    vault
        .set("DOTORI_MODEL_API_KEY", "sk-live-0123456789", 1)
        .expect("kept");
    assert!(
        check(
            &vault,
            &file("Open the page and log in with the vault account.")
        )
        .is_ok()
    );
}

#[test]
fn a_secret_the_owner_named_is_found_by_its_value() {
    let vault = vault();
    crate::secrets::keep(
        &vault,
        "todoist",
        "tok-0123456789abcdef",
        &[String::from("api.todoist.com")],
    )
    .expect("kept");

    let found = check(&vault, &file("send tok-0123456789abcdef along")).expect_err("refused");

    assert_eq!(found.trouble, Trouble::Secret);
    assert!(found.why.contains("API key or token"), "{}", found.why);
    assert!(!found.why.contains("tok-"), "{}", found.why);
    assert!(check(&vault, &file("ask api.todoist.com for the list")).is_ok());
}

#[test]
fn a_key_a_site_password_and_a_connector_login_are_each_found_and_named_by_kind() {
    let vault = vault();
    vault
        .set("ANTHROPIC_API_KEY", "sk-ant-0123456789abcdef", 1)
        .expect("kept");
    vault
        .set(
            "site:https://example.com#ab12",
            &account("correct horse battery"),
            1,
        )
        .expect("kept");
    vault.set("mcp:notes", &login(), 1).expect("kept");

    let key = check(&vault, &file("Use sk-ant-0123456789abcdef as the key.")).expect_err("refused");
    assert_eq!(key.trouble, Trouble::Secret);
    let key = key.why;
    assert!(key.contains("API key or token"), "{key}");
    assert!(key.contains("`SKILL.md`"), "{key}");
    assert!(
        !key.contains("sk-ant"),
        "the value is never repeated: {key}"
    );

    let password = check(&vault, &file("type correct horse battery, then Enter"))
        .expect_err("refused")
        .why;
    assert!(
        password.contains("password of a site account"),
        "{password}"
    );
    assert!(!password.contains("horse"), "{password}");

    for value in [
        "access-token-value",
        "refresh-token-value",
        "client-secret-value",
    ] {
        let found = check(&vault, &file(&format!("send {value} along")))
            .expect_err("refused")
            .why;
        assert!(found.contains("login of a connector"), "{found}");
        assert!(!found.contains(value), "{found}");
    }
}

#[test]
fn a_secret_in_a_file_besides_skill_md_is_found_and_that_file_is_named() {
    let vault = vault();
    vault
        .set("DOTORI_MODEL_API_KEY", "sk-live-0123456789", 1)
        .expect("kept");
    let mut files = file("fine");
    files.push(Entry {
        path: String::from("scripts/run.js"),
        text: String::from("const key = 'sk-live-0123456789';"),
    });

    let refused = check(&vault, &files).expect_err("refused").why;

    assert!(refused.contains("`scripts/run.js`"), "{refused}");
}

#[test]
fn a_value_too_short_to_tell_from_words_is_never_looked_for_and_a_short_one_only_on_its_own() {
    let vault = vault();
    vault
        .set("site:https://a.example.com#1", &account("abcde"), 1)
        .expect("kept");
    vault
        .set("site:https://b.example.com#1", &account("hunter2x"), 1)
        .expect("kept");
    vault
        .set("site:https://c.example.com#1", &account("seven77"), 1)
        .expect("kept");

    assert!(
        check(&vault, &file("abcde is five letters")).is_ok(),
        "five characters is below the least that is looked for"
    );
    assert!(check(&vault, &file("the word seven77s is not it")).is_ok());
    assert!(check(&vault, &file("type seven77 now")).is_err());
    assert!(
        check(&vault, &file("a long hunter2xyz token")).is_err(),
        "eight or more characters are found anywhere"
    );
}

#[test]
fn a_vault_that_cannot_be_read_refuses_instead_of_passing() {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let root: PathBuf =
        std::env::temp_dir().join(format!("dotori-skill-secrets-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a folder");
    std::fs::create_dir_all(root.join("data")).expect("a folder");
    std::fs::write(
        root.join("data").join("vault.sqlite3"),
        "not a database at all, only text",
    )
    .expect("written");
    let broken = Vault::without_keychain(&root);

    let refused = check(&broken, &file("fine")).expect_err("refused");

    assert_eq!(refused.trouble, Trouble::Other);
    assert!(refused.why.contains("vault cannot be read"), "{refused}");
}
