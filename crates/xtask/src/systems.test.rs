use super::*;

fn tree(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect()
}

fn plain() -> BTreeMap<String, String> {
    tree(&[
        ("crates/app/src/chat.rs", "pub fn say() {}\n"),
        (
            "crates/app/src/home.rs",
            "#[cfg(target_os = \"macos\")]\nfn folder() {}\n",
        ),
        (
            "crates/native/src/notice.rs",
            "#[cfg(target_os = \"linux\")]\nmod linux_bus;\n#[cfg(test)]\n#[path = \"notice.test.rs\"]\nmod tests;\n",
        ),
        (
            "crates/native/src/notice/linux_bus.rs",
            "pub fn send() {}\n",
        ),
        (
            "crates/native/src/notice.test.rs",
            "#[test]\nfn sends() {}\n",
        ),
    ])
}

#[test]
fn a_source_with_no_platform_condition_runs_on_linux_alone() {
    assert_eq!(reach(&["crates/app/src/chat.rs"], &plain()), Reach::Linux);
}

#[test]
fn a_source_with_a_platform_condition_runs_everywhere() {
    assert_eq!(reach(&["crates/app/src/home.rs"], &plain()), Reach::Every);
}

#[test]
fn one_platform_file_among_plain_ones_is_enough() {
    let changed = [
        "crates/app/src/chat.rs",
        "crates/app/src/home.rs",
        "docs/a.md",
    ];

    assert_eq!(reach(&changed, &plain()), Reach::Every);
}

#[test]
fn a_module_brought_in_under_a_platform_condition_runs_everywhere() {
    let changed = ["crates/native/src/notice/linux_bus.rs"];

    assert_eq!(reach(&changed, &plain()), Reach::Every);
}

#[test]
fn a_module_under_a_test_condition_is_not_a_platform_module() {
    let changed = ["crates/native/src/notice.test.rs"];

    assert_eq!(reach(&changed, &plain()), Reach::Linux);
}

#[test]
fn a_file_below_a_platform_module_runs_everywhere() {
    let sources = tree(&[
        (
            "crates/native/src/lib.rs",
            "#[cfg(windows)]\npub(crate) mod pipes;\n",
        ),
        ("crates/native/src/pipes/named.rs", "pub fn open() {}\n"),
    ]);

    assert_eq!(
        reach(&["crates/native/src/pipes/named.rs"], &sources),
        Reach::Every
    );
}

#[test]
fn a_platform_module_with_its_own_path_runs_everywhere() {
    let sources = tree(&[
        (
            "crates/native/src/desktop.rs",
            "#[cfg(target_os = \"macos\")]\n// the reader\n#[path = \"mac/reader.rs\"]\nmod reader;\n",
        ),
        ("crates/native/src/mac/reader.rs", "pub fn read() {}\n"),
    ]);

    assert_eq!(
        reach(&["crates/native/src/mac/reader.rs"], &sources),
        Reach::Every
    );
}

#[test]
fn every_way_of_writing_a_platform_condition_counts() {
    for text in [
        "#![cfg(unix)]",
        "#[cfg(not(windows))]\nfn a() {}",
        "#[cfg(any(test, all(target_family = \"unix\", debug_assertions)))]\nfn a() {}",
        "#[cfg_attr(target_os = \"windows\", allow(dead_code))]\nfn a() {}",
        "fn a() -> bool { cfg!(target_arch = \"aarch64\") }",
        "fn a() -> bool { cfg! ( windows ) }",
    ] {
        let sources = tree(&[("crates/app/src/a.rs", text)]);

        assert_eq!(
            reach(&["crates/app/src/a.rs"], &sources),
            Reach::Every,
            "{text}"
        );
    }
}

#[test]
fn a_condition_that_names_no_platform_does_not_count() {
    for text in [
        "#[cfg(test)]\nmod tests;",
        "#[cfg(debug_assertions)]\nfn a() {}",
        "#[cfg(feature = \"windows_like\")]\nfn a() {}",
        "fn windows() {}\nfn unix() {}",
    ] {
        let sources = tree(&[("crates/app/src/a.rs", text)]);

        assert_eq!(
            reach(&["crates/app/src/a.rs"], &sources),
            Reach::Linux,
            "{text}"
        );
    }
}

#[test]
fn a_file_that_is_not_a_known_source_runs_everywhere() {
    for path in [
        "Cargo.lock",
        "crates/app/Cargo.toml",
        ".github/workflows/check.yml",
        "crates/desktop/fixtures/window.py",
        "crates/app/src/removed.rs",
        "mise.toml",
        "mobile/src/character.gen.ts",
    ] {
        assert_eq!(reach(&[path], &plain()), Reach::Every, "{path}");
    }
}

#[test]
fn docs_agent_notes_and_the_phone_app_need_the_guards_alone() {
    let changed = [
        "docs/engineering/testing.md",
        ".claude/skills/a/SKILL.md",
        "mobile/app/index.tsx",
        "README.md",
    ];

    assert_eq!(reach(&changed, &plain()), Reach::Guards);
    assert!(!Reach::Guards.rust());
    assert_eq!(Reach::Guards.systems(), r#"["ubuntu-latest"]"#);
}

#[test]
fn an_empty_or_cut_off_list_runs_everywhere() {
    let many = vec!["crates/app/src/chat.rs"; TOO_MANY_TO_LIST];

    assert_eq!(reach(&[], &plain()), Reach::Every);
    assert_eq!(reach(&many, &plain()), Reach::Every);
}

#[test]
fn an_attribute_that_never_closes_is_read_past() {
    let sources = tree(&[(
        "crates/app/src/a.rs",
        "const OPEN: &str = \"#[\";\n#[cfg(unix)]\nmod posix;\n",
    )]);

    assert_eq!(reach(&["crates/app/src/posix.rs"], &sources), Reach::Every);
}

#[test]
fn what_every_system_reads_the_same_way_runs_on_linux_alone() {
    for path in [
        "guards/root-entries.txt",
        "guard-tests/typescript-test.yml",
        ".github/workflows/mobile.yml",
        "DESIGN.md",
    ] {
        assert_eq!(reach(&[path], &plain()), Reach::Linux, "{path}");
    }
}

#[test]
fn a_build_script_runs_everywhere() {
    let sources = tree(&[
        ("crates/app/build.rs", "fn main() {}\n"),
        (
            "crates/app/src/icon.rs",
            "fn os() -> String { std::env::var(\"CARGO_CFG_TARGET_OS\").unwrap_or_default() }\n",
        ),
    ]);

    assert_eq!(reach(&["crates/app/build.rs"], &sources), Reach::Every);
    assert_eq!(reach(&["crates/app/src/icon.rs"], &sources), Reach::Every);
}

#[test]
fn a_text_that_a_source_builds_in_needs_the_rust_checks() {
    let sources = tree(&[
        (
            "crates/app/src/judge/mod.rs",
            "const INSTRUCTIONS: &str = include_str!(\"instructions.md\");\n",
        ),
        (
            "crates/app/src/window/art.rs",
            "const NOTE: &str = include_str!(\"../note.md\");\n",
        ),
    ]);

    for path in [
        "crates/app/src/judge/instructions.md",
        "crates/app/src/note.md",
    ] {
        assert_eq!(reach(&[path], &sources), Reach::Linux, "{path}");
    }
    assert_eq!(
        reach(&["crates/document/fixtures/README.md"], &sources),
        Reach::Guards
    );
}

#[test]
fn what_the_mac_app_bundle_is_made_of_runs_everywhere() {
    for path in [
        ".github/assets/Info.plist",
        ".github/assets/InfoPlist.ko.strings",
        ".github/scripts/mac-image.sh",
        ".github/scripts/mac-starts.sh",
    ] {
        assert_eq!(reach(&[path], &plain()), Reach::Every, "{path}");
    }
}
