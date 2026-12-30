use super::*;

struct Pc {
    home: PathBuf,
    dotori: PathBuf,
    reach: Reach,
}

impl Pc {
    fn new() -> Self {
        let base = dotori_testing::folder("reach");
        let base = base.canonicalize().expect("real");
        let home = base.join("home");
        let dotori = home.join(".dotori");
        for folder in [
            home.join(".ssh"),
            home.join(".aws"),
            home.join(".config/gh"),
            home.join(".config/google-chrome/Default"),
            home.join(".codex"),
            home.join("Documents"),
            dotori.join("data"),
            dotori.join("agents/work"),
        ] {
            std::fs::create_dir_all(folder).expect("made");
        }
        for (file, text) in [
            (".ssh/id_ed25519", "PRIVATE KEY"),
            (".ssh/id_ed25519.pub", "ssh-ed25519 AAAA"),
            (".ssh/known_hosts", "github.com ssh-ed25519"),
            (".aws/credentials", "aws_secret_access_key"),
            (".config/gh/hosts.yml", "oauth_token"),
            (".config/google-chrome/Default/Cookies", "cookies"),
            (".codex/auth.json", "{}"),
            (".netrc", "machine x password y"),
            ("Documents/notes.txt", "notes"),
            (".dotori/data/vault.key", "key"),
            (".dotori/agents/work/drawing.png", "png"),
        ] {
            std::fs::write(home.join(file), text).expect("written");
        }
        let bases = Bases {
            home: Some(home.clone()),
            config: Some(home.join(".config")),
            data: Some(home.join(".local/share")),
            ..Bases::default()
        };
        let reach = Reach::new(
            Some(Private {
                folder: dotori.clone(),
                open: dotori.join("agents/work"),
            }),
            &bases,
        );
        Self {
            home,
            dotori,
            reach,
        }
    }
}

#[test]
fn credentials_are_not_reached_and_the_refusal_says_why() {
    let pc = Pc::new();
    let mut secret = vec![
        ".ssh/id_ed25519",
        ".aws/credentials",
        ".netrc",
        ".codex/auth.json",
        ".ssh",
    ];
    if cfg!(target_os = "linux") {
        secret.extend([
            ".config/gh/hosts.yml",
            ".config/google-chrome/Default/Cookies",
        ]);
    }
    for path in secret {
        let refused = pc
            .reach
            .open(&pc.home.join(path))
            .expect_err("credentials stay where they are");
        assert!(
            refused.contains("keys, tokens or logins"),
            "{path}: {refused}"
        );
    }
}

#[test]
fn public_keys_and_known_hosts_and_ordinary_files_are_reached() {
    let pc = Pc::new();
    for path in [
        ".ssh/id_ed25519.pub",
        ".ssh/known_hosts",
        "Documents/notes.txt",
        ".dotori/agents/work/drawing.png",
    ] {
        pc.reach.open(&pc.home.join(path)).expect(path);
    }
}

#[test]
fn a_folder_holds_a_secret_when_one_is_at_it_or_in_it() {
    let pc = Pc::new();
    let mut holding = vec![".ssh", ".aws", ".codex", ""];
    if cfg!(target_os = "linux") {
        holding.extend([".config", ".config/google-chrome/Default"]);
    }
    for folder in holding {
        assert!(pc.reach.secret_within(&pc.home.join(folder)), "{folder}");
    }
    for folder in ["Documents", ".config/nvim", ".dotori/agents"] {
        assert!(!pc.reach.secret_within(&pc.home.join(folder)), "{folder}");
    }
}

#[test]
fn dotori_own_folder_is_not_reached() {
    let pc = Pc::new();
    let refused = pc
        .reach
        .open(&pc.dotori.join("data/vault.key"))
        .expect_err("the vault's key stays");
    assert!(refused.contains("dotori's own"), "{refused}");
}

#[cfg(unix)]
#[test]
fn a_link_to_credentials_is_followed_and_refused() {
    let pc = Pc::new();
    let documents = pc.home.join("Documents");
    std::os::unix::fs::symlink(pc.home.join(".ssh/id_ed25519"), documents.join("key.txt"))
        .expect("linked");
    std::os::unix::fs::symlink(pc.home.join(".aws"), documents.join("cloud")).expect("linked");
    std::os::unix::fs::symlink(
        pc.home.join(".ssh/id_ed25519"),
        pc.home.join(".ssh/innocent.pub"),
    )
    .expect("linked");
    for path in [
        documents.join("key.txt"),
        documents.join("cloud/credentials"),
        pc.home.join(".ssh/innocent.pub"),
    ] {
        let refused = pc
            .reach
            .open(&path)
            .expect_err("the link leads to credentials");
        assert!(refused.contains("keys, tokens or logins"), "{refused}");
    }
}

#[cfg(unix)]
#[test]
fn a_secret_folder_reached_through_a_linked_home_is_refused() {
    let pc = Pc::new();
    let elsewhere = dotori_testing::place("reach-elsewhere");
    std::os::unix::fs::symlink(&pc.home, &elsewhere).expect("linked");
    let refused = pc
        .reach
        .open(&elsewhere.join(".aws/credentials"))
        .expect_err("same place, other name");
    assert!(refused.contains("keys, tokens or logins"), "{refused}");
}

#[test]
fn places_that_are_not_there_are_not_listed_for_hiding() {
    let pc = Pc::new();
    let listed: Vec<PathBuf> = pc
        .reach
        .secrets()
        .into_iter()
        .map(|secret| secret.at)
        .collect();
    assert!(listed.contains(&pc.home.join(".ssh")), "{listed:?}");
    assert!(listed.contains(&pc.home.join(".netrc")), "{listed:?}");
    assert!(!listed.contains(&pc.home.join(".gnupg")), "{listed:?}");
}
