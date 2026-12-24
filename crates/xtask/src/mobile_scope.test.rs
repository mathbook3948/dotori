use super::*;

fn linked() -> BTreeSet<String> {
    [
        "crates/core",
        "crates/link",
        "crates/mobile-ffi",
        "crates/secret",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

fn no_reanimated() -> BTreeSet<String> {
    BTreeSet::new()
}

#[test]
fn plain_mobile_ui_words_and_theme_changes_run_js_alone() {
    for path in [
        "mobile/src/chat/ChatLine.tsx",
        "mobile/src/chat/look.ts",
        "mobile/src/words.ts",
        "mobile/src/theme.ts",
        "mobile/src/theme.gen.ts",
        "mobile/src/ink.ts",
        "mobile/app/settings.tsx",
        "mobile/e2e/chat.test.ts",
        "DESIGN.md",
        "guards/mobile-deps.txt",
        "guards/mobile-entries.txt",
    ] {
        let got = decide(&[path], &linked(), &no_reanimated(), false, false);
        assert_eq!(
            got,
            MobileScope {
                js: true,
                native: false,
                android: false,
                ios: false,
                compiled: false,
            },
            "{path}"
        );
    }
}

#[test]
fn unrelated_guards_docs_and_desktop_crates_skip_every_mobile_job() {
    let changed = [
        "docs/engineering/mobile.md",
        "mobile/README.md",
        "guards/root-entries.txt",
        "guards/react.yml",
        "crates/app/src/chat.rs",
        "crates/mcp/src/browser.rs",
    ];

    assert_eq!(
        decide(&changed, &linked(), &no_reanimated(), false, false),
        MobileScope::default()
    );
}

#[test]
fn rust_ffi_dependency_alone_runs_native_and_compiled_on_pr_and_full_builds_on_main() {
    let pr = decide(
        &["crates/core/src/lib.rs"],
        &linked(),
        &no_reanimated(),
        false,
        false,
    );
    assert_eq!(
        pr,
        MobileScope {
            js: false,
            native: true,
            android: false,
            ios: false,
            compiled: true,
        }
    );

    let on_main = decide(
        &["crates/core/src/lib.rs"],
        &linked(),
        &no_reanimated(),
        false,
        true,
    );
    assert_eq!(
        on_main,
        MobileScope {
            js: false,
            native: true,
            android: true,
            ios: true,
            compiled: false,
        }
    );
}

#[test]
fn rust_ffi_dependency_with_mobile_change_triggers_native_builds() {
    let got = decide(
        &["crates/link/src/wire.rs", "mobile/src/chat/ChatLine.tsx"],
        &linked(),
        &no_reanimated(),
        false,
        false,
    );
    assert_eq!(
        got,
        MobileScope {
            js: true,
            native: true,
            android: true,
            ios: true,
            compiled: false,
        }
    );
}

#[test]
fn mobile_ffi_crate_triggers_native_android_and_ios_without_js() {
    let got = decide(
        &["crates/mobile-ffi/src/lib.rs"],
        &linked(),
        &no_reanimated(),
        false,
        false,
    );
    assert_eq!(
        got,
        MobileScope {
            js: false,
            native: true,
            android: true,
            ios: true,
            compiled: false,
        }
    );
}

#[test]
fn test_pc_connector_files_run_native_alone() {
    for path in [
        "crates/connectors/src/peer/frame.rs",
        "crates/connectors/src/channel/app.rs",
        "crates/connectors/src/channel/app/sync.rs",
    ] {
        let got = decide(&[path], &linked(), &no_reanimated(), false, false);
        assert_eq!(
            got,
            MobileScope {
                js: false,
                native: true,
                android: false,
                ios: false,
                compiled: false,
            },
            "{path}"
        );
    }
}

#[test]
fn platform_specific_mobile_files_stay_scoped_to_their_platform() {
    let ios_only = decide(
        &["mobile/src/page/Glass.ios.tsx"],
        &linked(),
        &no_reanimated(),
        false,
        false,
    );
    assert_eq!(
        ios_only,
        MobileScope {
            js: true,
            native: false,
            android: false,
            ios: true,
            compiled: false,
        }
    );

    let android_only = decide(
        &["mobile/src/page/Glass.android.tsx"],
        &linked(),
        &no_reanimated(),
        false,
        false,
    );
    assert_eq!(
        android_only,
        MobileScope {
            js: true,
            native: false,
            android: true,
            ios: false,
            compiled: false,
        }
    );

    let shared_native = decide(
        &["mobile/src/page/Sheet.native.tsx"],
        &linked(),
        &no_reanimated(),
        false,
        false,
    );
    assert_eq!(
        shared_native,
        MobileScope {
            js: true,
            native: false,
            android: true,
            ios: true,
            compiled: false,
        }
    );
}

#[test]
fn reanimated_source_triggers_both_native_app_builds() {
    let reanimated = BTreeSet::from(["mobile/src/chat/motion.ts".to_owned()]);
    let got = decide(
        &["mobile/src/chat/motion.ts"],
        &linked(),
        &reanimated,
        false,
        false,
    );
    assert_eq!(
        got,
        MobileScope {
            js: true,
            native: false,
            android: true,
            ios: true,
            compiled: false,
        }
    );
}

#[test]
fn native_bridge_and_config_files_trigger_full_mobile_suite() {
    for path in [
        "mobile/bun.lock",
        "mobile/package.json",
        "mobile/tools/ffi.ts",
        "mobile/tools/ubrn.Cargo.lock",
        "mobile/link/index.ts",
        "mobile/src/link/index.native.ts",
        "Cargo.toml",
        "mise.toml",
        ".github/workflows/mobile.yml",
    ] {
        let got = decide(&[path], &linked(), &no_reanimated(), false, false);
        assert_eq!(got, MobileScope::all(), "{path}");
    }
}

#[test]
fn cargo_lock_change_triggers_only_when_mobile_ffi_closure_changed() {
    let unchanged = decide(&["Cargo.lock"], &linked(), &no_reanimated(), false, false);
    assert_eq!(unchanged, MobileScope::default());

    let changed = decide(&["Cargo.lock"], &linked(), &no_reanimated(), true, false);
    assert_eq!(
        changed,
        MobileScope {
            js: false,
            native: true,
            android: true,
            ios: true,
            compiled: false,
        }
    );
}

#[test]
fn empty_or_truncated_change_list_runs_everything() {
    let many = vec!["mobile/src/chat/ChatLine.tsx"; TOO_MANY_TO_LIST];
    assert_eq!(
        decide(&[], &linked(), &no_reanimated(), false, false),
        MobileScope::all()
    );
    assert_eq!(
        decide(&many, &linked(), &no_reanimated(), false, false),
        MobileScope::all()
    );
}

#[test]
fn lock_affects_mobile_ignores_dev_and_desktop_dependencies() {
    let normal = BTreeMap::from([
        (
            "dotori-mobile-ffi".to_owned(),
            BTreeSet::from(["dotori-core".to_owned()]),
        ),
        (
            "dotori-core".to_owned(),
            BTreeSet::from(["serde".to_owned()]),
        ),
    ]);

    let base = r#"
version = 4

[[package]]
name = "dotori-mobile-ffi"
version = "0.1.0"
dependencies = [
 "dotori-connectors",
 "dotori-core",
]

[[package]]
name = "dotori-core"
version = "0.1.0"
dependencies = [
 "serde 1.0.0",
]

[[package]]
name = "dotori-connectors"
version = "0.1.0"
dependencies = [
 "desktop-only",
]

[[package]]
name = "desktop-only"
version = "0.1.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "aaa"

[[package]]
name = "serde"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "111"
"#;

    let desktop_bumped = base.replace("checksum = \"aaa\"", "checksum = \"bbb\"");
    assert!(!lock_affects_mobile(base, &desktop_bumped, &normal).unwrap());

    let serde_bumped = base.replace("checksum = \"111\"", "checksum = \"222\"");
    assert!(lock_affects_mobile(base, &serde_bumped, &normal).unwrap());
}

#[test]
fn real_repository_metadata_and_lockfile_resolve_cleanly() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let meta = MobileMetadata::load(&root).expect("load mobile metadata");

    assert!(meta.linked_dirs.contains("crates/mobile-ffi"));
    assert!(meta.linked_dirs.contains("crates/core"));
    assert!(meta.linked_dirs.contains("crates/link"));
    assert!(meta.linked_dirs.contains("crates/secret"));
    assert!(!meta.linked_dirs.contains("crates/app"));

    let lock = std::fs::read_to_string(root.join("Cargo.lock")).expect("read Cargo.lock");
    assert!(!lock_affects_mobile(&lock, &lock, &meta.normal_deps).unwrap());
}
