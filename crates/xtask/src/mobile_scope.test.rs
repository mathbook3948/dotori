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
fn test_only_checks_and_external_js_guard_changes_run_js_alone() {
    for path in [
        "mobile/src/chat/ChatLine.test.tsx",
        "mobile/e2e/chat.test.ts",
        "mobile/checks/tidy.ts",
        "mobile/tools/shot.ts",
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
fn plain_mobile_app_sources_run_js_and_native_typechecks_without_device_builds() {
    for path in [
        "mobile/src/chat/ChatLine.tsx",
        "mobile/src/chat/look.ts",
        "mobile/src/words.ts",
        "mobile/src/theme.ts",
        "mobile/src/theme.gen.ts",
        "mobile/src/ink.ts",
        "mobile/app/settings.tsx",
    ] {
        let got = decide(&[path], &linked(), &no_reanimated(), false, false);
        assert_eq!(
            got,
            MobileScope {
                js: true,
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
    assert_eq!(
        decide(&changed, &linked(), &no_reanimated(), false, true),
        MobileScope::default()
    );
}

#[test]
fn rust_ffi_dependency_alone_runs_native_and_compiled_on_pr_and_full_suite_on_main() {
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
    assert_eq!(on_main, MobileScope::all());
}

#[test]
fn main_push_runs_full_suite_for_any_mobile_affecting_change_and_skips_unrelated_lock_updates() {
    for path in [
        "mobile/src/chat/PictureView.tsx",
        "mobile/src/page/Glass.ios.tsx",
        "mobile/e2e/chat.test.ts",
        "crates/connectors/src/peer/frame.rs",
        "crates/mobile-ffi/src/lib.rs",
        "DESIGN.md",
    ] {
        let got = decide(&[path], &linked(), &no_reanimated(), false, true);
        assert_eq!(got, MobileScope::all(), "{path}");
    }

    assert_eq!(
        decide(&["Cargo.lock"], &linked(), &no_reanimated(), false, true),
        MobileScope::default()
    );
    assert_eq!(
        decide(&["Cargo.lock"], &linked(), &no_reanimated(), true, true),
        MobileScope::all()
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
fn what_a_page_calls_in_rust_is_compiled_without_building_the_phone_app() {
    let got = decide(
        &["crates/web-ffi/src/lib.rs"],
        &linked(),
        &no_reanimated(),
        false,
        false,
    );
    assert_eq!(
        got,
        MobileScope {
            native: true,
            ..MobileScope::default()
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
fn platform_specific_mobile_files_run_native_typechecks_and_stay_scoped_to_their_platform() {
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
            native: true,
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
            native: true,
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
            native: true,
            android: true,
            ios: true,
            compiled: false,
        }
    );
}

#[test]
fn reanimated_source_triggers_native_typechecks_and_both_device_builds() {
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
            native: true,
            android: true,
            ios: true,
            compiled: false,
        }
    );
}

#[test]
fn native_bridge_modules_and_config_files_trigger_full_mobile_suite() {
    for path in [
        "mobile/bun.lock",
        "mobile/package.json",
        "mobile/tools/ffi.ts",
        "mobile/tools/ubrn.Cargo.lock",
        "mobile/link/index.ts",
        "mobile/modules/stay/index.ts",
        "mobile/src/link/index.native.ts",
        "Cargo.toml",
        "mise.toml",
        ".github/actions/ios/action.yml",
        ".github/workflows/mac.yml",
        ".github/workflows/mobile.yml",
    ] {
        let got = decide(&[path], &linked(), &no_reanimated(), false, false);
        assert_eq!(got, MobileScope::all(), "{path}");
    }
}

#[test]
fn what_builds_the_page_for_browsers_runs_no_build_of_the_phone_app() {
    for path in ["mobile/tools/page.ts", "mobile/native/page.test.ts"] {
        let got = decide(&[path], &linked(), &no_reanimated(), false, false);
        assert!(got.native && !got.android && !got.ios, "{path}");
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

#[test]
fn mobile_workflow_scope_outputs_and_references_match_format_outputs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let yaml = std::fs::read_to_string(root.join(".github/workflows/mobile.yml"))
        .expect("read .github/workflows/mobile.yml");
    let contract = crate::workflow_contract::WorkflowContract::parse(&yaml);

    let all_keys = crate::workflow_contract::output_keys(&MobileScope::all().format_outputs());
    let empty_keys =
        crate::workflow_contract::output_keys(&MobileScope::default().format_outputs());

    assert_eq!(all_keys, empty_keys);
    assert!(!contract.scope_outputs.is_empty());
    assert_eq!(all_keys, contract.scope_outputs);
    assert!(!contract.scope_output_refs.is_empty());
    for referenced in &contract.scope_output_refs {
        assert!(
            all_keys.contains(referenced),
            "mobile.yml references needs.scope.outputs.{referenced}, which MobileScope::format_outputs does not emit"
        );
    }
}

#[test]
fn mobile_workflow_path_filters_stay_in_sync_and_cover_every_scope_trigger() {
    use crate::workflow_contract::TriggerPath;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let yaml = std::fs::read_to_string(root.join(".github/workflows/mobile.yml"))
        .expect("read .github/workflows/mobile.yml");
    let contract = crate::workflow_contract::WorkflowContract::parse(&yaml);
    let meta = MobileMetadata::load(&root).expect("load mobile metadata");

    assert!(!contract.push_paths.is_empty());
    assert_eq!(
        contract.push_paths, contract.pull_request_paths,
        "on.push.paths and on.pull_request.paths in mobile.yml must stay identical"
    );

    let mut required: Vec<TriggerPath<'_>> = Vec::new();
    for dir in &meta.linked_dirs {
        required.push(TriggerPath::Dir(dir));
    }
    for file in ALL_MOBILE_ROOT_FILES {
        required.push(TriggerPath::File(file));
    }
    for file in MOBILE_JS_EXTERNAL {
        required.push(TriggerPath::File(file));
    }
    for file in TEST_PC_FILES {
        required.push(TriggerPath::File(file));
    }
    for prefix in TEST_PC_PREFIXES {
        required.push(TriggerPath::Dir(prefix));
    }
    required.push(TriggerPath::Dir("crates/app/fonts/"));
    required.push(TriggerPath::Dir("mobile/"));
    required.push(TriggerPath::File("Cargo.lock"));

    for trigger in required {
        let label = match trigger {
            TriggerPath::File(path) | TriggerPath::Dir(path) => path,
        };
        assert!(
            trigger.is_covered_by(&contract.push_paths),
            "mobile.yml paths filter does not cover mobile_scope trigger `{label}`"
        );
    }
}
