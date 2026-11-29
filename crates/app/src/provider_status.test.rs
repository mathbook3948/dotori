use super::*;

#[test]
fn a_signed_in_account_is_kept_and_named_by_its_email() {
    let root = std::env::temp_dir().join(format!("dotori-accounts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let ready = Status::Ready {
        version: String::from("2.1.332"),
        account: Some(String::from("owner@example.com")),
        plan: Some(String::from("max")),
    };
    remember(&root, RunnerKind::ClaudeCode, "claude-1", &ready);
    remember(
        &root,
        RunnerKind::Codex,
        "codex-1",
        &Status::SignedOut {
            version: String::from("0.147.0"),
        },
    );

    let found = accounts(&root, RunnerKind::ClaudeCode);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].id, "claude-1");
    assert_eq!(found[0].named().as_deref(), Some("owner@example.com"));
    assert_eq!(found[0].plan.as_deref(), Some("max"));
    assert!(
        accounts(&root, RunnerKind::Codex).is_empty(),
        "a signed out account"
    );
    assert!(accounts(&root, RunnerKind::Llm).is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_url_and_the_one_time_code_are_read_from_what_the_agent_says() {
    let mut seen = Seen::default();
    seen.follow(
        "\u{1b}[90mOpenAI's command-line coding agent\u{1b}[0m",
        RunnerKind::Codex,
    );
    seen.follow(
        "   \u{1b}[94mhttps://auth.openai.com/codex/device\u{1b}[0m",
        RunnerKind::Codex,
    );
    seen.follow(
        "2. Enter this one-time code \u{1b}[90m(expires in 15 minutes)\u{1b}[0m",
        RunnerKind::Codex,
    );
    seen.follow("   \u{1b}[94m9M59-G2P11\u{1b}[0m", RunnerKind::Codex);

    assert_eq!(
        seen.url.as_deref(),
        Some("https://auth.openai.com/codex/device")
    );
    assert_eq!(seen.code.as_deref(), Some("9M59-G2P11"));
    assert!(seen.said.contains("Enter this one-time code"));
    assert!(!seen.said.contains('\u{1b}'), "the colors are gone");
}

#[test]
fn claude_says_where_to_go_and_never_a_code_of_its_own() {
    let mut seen = Seen::default();
    seen.follow("Opening browser to sign in…", RunnerKind::ClaudeCode);
    seen.follow("If the browser didn't open, visit:", RunnerKind::ClaudeCode);
    seen.follow(
        "https://claude.ai/oauth/authorize?z-vkDbaiQJXLMpT6LD4WpcbqTxn3GFTVcbqT81G_DKccc",
        RunnerKind::ClaudeCode,
    );
    seen.follow("Paste code here if prompted > ", RunnerKind::ClaudeCode);

    assert_eq!(
        seen.url.as_deref(),
        Some("https://claude.ai/oauth/authorize?z-vkDbaiQJXLMpT6LD4WpcbqTxn3GFTVcbqT81G_DKccc")
    );
    assert_eq!(seen.code, None);
}

#[test]
fn only_a_signed_in_agent_writes_a_card() {
    let root = std::env::temp_dir().join(format!("dotori-accounts-none-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    remember(&root, RunnerKind::ClaudeCode, "claude-1", &Status::Checking);
    assert!(
        !root.join("accounts").join("claude-1").join(CARD).exists(),
        "nothing was signed in"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_card_without_an_email_is_named_by_its_plan() {
    let account = Account {
        id: String::from("codex-1"),
        kind: RunnerKind::Codex,
        email: None,
        plan: Some(String::from("ChatGPT")),
    };
    assert_eq!(account.named().as_deref(), Some("ChatGPT"));
    let unnamed = Account {
        id: String::from("codex-2"),
        kind: RunnerKind::Codex,
        email: None,
        plan: None,
    };
    assert_eq!(unnamed.named(), None);
}
