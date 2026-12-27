use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use dotori_link::window::VaultField;
use dotori_link::window::VaultItem;
use dotori_mcp::card::Account;
use dotori_mcp::card::Accounts;
use dotori_secret::Secret;

use super::*;
use crate::accounts::VaultAccounts;
use crate::vault::Vault;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct TempFolder(PathBuf);

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn test_vault() -> (TempFolder, Arc<Vault>) {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let folder =
        std::env::temp_dir().join(format!("dotori-worded-vault-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let vault = Arc::new(Vault::without_keychain(&folder));
    (TempFolder(folder), vault)
}

fn keep_site(vault: &Arc<Vault>, site: &str, origin: &str, id: Option<&str>, page: Option<&str>) {
    VaultAccounts {
        vault: Arc::clone(vault),
    }
    .keep(&Account {
        site: site.to_owned(),
        origin: origin.to_owned(),
        id_label: Some(String::from("아이디")),
        id: id.map(str::to_owned),
        password_label: String::from("비밀번호"),
        password: Secret::new(String::from("pw-1")),
        trusted: false,
        page: page.map(str::to_owned),
        kept_ms: 0,
    })
    .unwrap();
}

#[test]
fn lists_secrets_and_sites_and_edits_each_like_pc_vault() {
    let (_dir, vault) = test_vault();
    secrets::keep(
        &vault,
        "todoist",
        "tok-1",
        &[String::from("api.todoist.com")],
    )
    .unwrap();
    keep_site(
        &vault,
        "GitHub",
        "https://github.com",
        Some("alice"),
        Some("https://github.com/login"),
    );

    let initial = listed(&vault, None);
    assert_eq!(initial.items.len(), 2);
    assert!(matches!(
        &initial.items[0],
        VaultItem::Secret { name, hosts, .. }
            if name == "todoist" && hosts == &["api.todoist.com"]
    ));
    let site_id = match &initial.items[1] {
        VaultItem::Site {
            id,
            site,
            host,
            username,
            trusted,
            can_trust,
            ..
        } => {
            assert_eq!(site, "GitHub");
            assert_eq!(host, "github.com");
            assert_eq!(username.as_deref(), Some("alice"));
            assert!(!trusted);
            assert!(*can_trust);
            id.clone()
        }
        other => panic!("expected site item, got {other:?}"),
    };

    let refused = change_secret(
        &vault,
        "todoist",
        &[
            String::from("api.todoist.com"),
            String::from("evil.example.com"),
        ],
        &Secret::new(String::new()),
    );
    assert_eq!(
        refused.note.as_ref().and_then(|n| n.field),
        Some(VaultField::Value)
    );

    let widened = change_secret(
        &vault,
        "todoist",
        &[
            String::from("api.todoist.com"),
            String::from("sync.todoist.com"),
        ],
        &Secret::new(String::from("tok-2")),
    );
    assert!(widened.note.is_none());
    assert!(matches!(
        &widened.items[0],
        VaultItem::Secret { hosts, .. }
            if hosts == &["api.todoist.com", "sync.todoist.com"]
    ));

    let bad_label = change_site(
        &vault,
        &site_id,
        "   ",
        "alice",
        &Secret::new(String::new()),
        true,
    );
    assert_eq!(
        bad_label.note.as_ref().and_then(|n| n.field),
        Some(VaultField::Label)
    );

    let updated = change_site(
        &vault,
        &site_id,
        "GitHub Work",
        "alice-work",
        &Secret::new(String::new()),
        true,
    );
    assert!(updated.note.is_none());
    assert!(matches!(
        &updated.items[1],
        VaultItem::Site { site, username, trusted, .. }
            if site == "GitHub Work" && username.as_deref() == Some("alice-work") && *trusted
    ));

    let after_forget = forget_secret(&vault, "todoist");
    assert!(after_forget.note.is_none());
    assert_eq!(after_forget.items.len(), 1);

    let after_unlink = unlink_site(&vault, &site_id);
    assert!(after_unlink.note.is_none());
    assert!(after_unlink.items.is_empty());
}
