use super::*;

fn tree(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect()
}

fn graph() -> WorkspaceGraph {
    let mut dir_to_pkg = BTreeMap::new();
    for (dir, pkg) in [
        ("crates/app", "dotori"),
        ("crates/connectors", "dotori-connectors"),
        ("crates/core", "dotori-core"),
        ("crates/desktop", "dotori-desktop"),
        ("crates/document", "dotori-document"),
        ("crates/link", "dotori-link"),
        ("crates/mobile-ffi", "dotori-mobile-ffi"),
        ("crates/native", "dotori-native"),
        ("crates/xtask", "xtask"),
    ] {
        dir_to_pkg.insert(dir.to_owned(), pkg.to_owned());
    }

    let mut reverse_deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (dep, dependents) in [
        (
            "dotori-core",
            &[
                "dotori",
                "dotori-connectors",
                "dotori-link",
                "dotori-mobile-ffi",
            ][..],
        ),
        ("dotori-connectors", &["dotori", "dotori-mobile-ffi"][..]),
        ("dotori-desktop", &["dotori", "dotori-connectors"][..]),
        ("dotori-document", &["dotori", "dotori-connectors"][..]),
        (
            "dotori-link",
            &["dotori", "dotori-connectors", "dotori-mobile-ffi"][..],
        ),
        (
            "dotori-native",
            &["dotori", "dotori-connectors", "dotori-desktop"][..],
        ),
    ] {
        reverse_deps.insert(
            dep.to_owned(),
            dependents.iter().map(|s| (*s).to_owned()).collect(),
        );
    }

    let lib_packages = [
        "dotori-connectors",
        "dotori-core",
        "dotori-desktop",
        "dotori-document",
        "dotori-link",
        "dotori-mobile-ffi",
        "dotori-native",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();

    WorkspaceGraph {
        dir_to_pkg,
        reverse_deps,
        lib_packages,
    }
}

fn plain() -> BTreeMap<String, String> {
    tree(&[
        ("crates/app/src/chat.rs", "pub fn say() {}\n"),
        (
            "crates/app/src/home.rs",
            "#[cfg(target_os = \"macos\")]\nfn folder() {}\n",
        ),
        (
            "crates/app/src/words/words.test.rs",
            "const OFFHAND: &str = include_str!(\"../../../../guards/offhand-words.txt\");\n",
        ),
        (
            "crates/app/src/releases.test.rs",
            "const PEM: &str = include_str!(\"../../../.github/assets/release-key.pem\");\n",
        ),
        ("crates/connectors/src/llm.rs", "pub fn call() {}\n"),
        (
            "crates/native/src/notice.rs",
            "#[cfg(target_os = \"linux\")]\nmod linux_bus;\n#[cfg(target_os = \"macos\")]\nmod macos_center;\n#[cfg(target_os = \"windows\")]\nmod windows_toast;\n#[cfg(test)]\n#[path = \"notice.test.rs\"]\nmod tests;\n",
        ),
        (
            "crates/native/src/notice/linux_bus.rs",
            "pub fn send() {}\n",
        ),
        (
            "crates/native/src/notice/macos_center.rs",
            "pub fn send() {}\n",
        ),
        (
            "crates/native/src/notice/windows_toast.rs",
            "pub fn send() {}\n",
        ),
        (
            "crates/native/src/notice.test.rs",
            "#[test]\nfn sends() {}\n",
        ),
        ("crates/xtask/src/docs.rs", "pub fn check() {}\n"),
    ])
}

fn selected(pkgs: &[&str]) -> Packages {
    Packages::Selected(pkgs.iter().map(|s| (*s).to_owned()).collect())
}

#[test]
fn a_source_with_no_platform_condition_runs_on_linux_alone_for_its_affected_packages() {
    let decided = scope(&["crates/app/src/chat.rs"], &plain(), &graph(), false);

    assert!(decided.rust);
    assert_eq!(decided.systems, Systems::LINUX);
    assert_eq!(decided.systems.json(), r#"["ubuntu-latest"]"#);
    assert_eq!(decided.packages, selected(&["dotori"]));
    assert!(decided.window);
    assert!(decided.server);
    assert!(!decided.mac_bundle);
    assert!(!decided.full);
    assert_eq!(decided.packages.doc_args(&graph()), "");
}

#[test]
fn changing_a_mid_tier_crate_expands_to_reverse_dependents_and_doc_targets() {
    let decided = scope(&["crates/connectors/src/llm.rs"], &plain(), &graph(), false);

    assert!(decided.rust);
    assert_eq!(decided.systems, Systems::LINUX);
    assert_eq!(
        decided.packages,
        selected(&["dotori", "dotori-connectors", "dotori-mobile-ffi"])
    );
    assert_eq!(
        decided.packages.cargo_args(),
        "-p dotori -p dotori-connectors -p dotori-mobile-ffi"
    );
    assert_eq!(
        decided.packages.doc_args(&graph()),
        "-p dotori-connectors -p dotori-mobile-ffi"
    );
    assert!(decided.window);
    assert!(decided.server);
}

#[test]
fn changing_xtask_alone_skips_dotori_window_and_server_checks() {
    let decided = scope(&["crates/xtask/src/docs.rs"], &plain(), &graph(), false);

    assert!(decided.rust);
    assert_eq!(decided.systems, Systems::LINUX);
    assert_eq!(decided.packages, selected(&["xtask"]));
    assert!(!decided.window);
    assert!(!decided.server);
    assert!(!decided.mac_bundle);
    assert_eq!(decided.packages.doc_args(&graph()), "");
}

#[test]
fn a_source_with_inline_platform_condition_runs_everywhere() {
    let decided = scope(&["crates/app/src/home.rs"], &plain(), &graph(), false);

    assert_eq!(decided.systems, Systems::EVERY);
    assert_eq!(decided.packages, selected(&["dotori"]));
    assert!(!decided.mac_bundle);
}

#[test]
fn os_specific_module_files_run_only_on_their_target_os() {
    let linux = scope(
        &["crates/native/src/notice/linux_bus.rs"],
        &plain(),
        &graph(),
        false,
    );
    assert_eq!(linux.systems, Systems::LINUX);
    assert!(linux.server);
    assert!(!linux.mac_bundle);

    let macos = scope(
        &["crates/native/src/notice/macos_center.rs"],
        &plain(),
        &graph(),
        false,
    );
    assert_eq!(macos.systems, Systems::MACOS);
    assert_eq!(macos.systems.json(), r#"["macos-latest"]"#);
    assert!(!macos.server);
    assert!(macos.mac_bundle);

    let windows = scope(
        &["crates/native/src/notice/windows_toast.rs"],
        &plain(),
        &graph(),
        false,
    );
    assert_eq!(windows.systems, Systems::WINDOWS);
    assert_eq!(windows.systems.json(), r#"["windows-latest"]"#);
    assert!(!windows.server);
    assert!(!windows.mac_bundle);
}

#[test]
fn combining_changes_across_os_targets_unions_only_those_runners() {
    let changed = [
        "crates/app/src/chat.rs",
        "crates/native/src/notice/macos_center.rs",
    ];
    let decided = scope(&changed, &plain(), &graph(), false);

    assert_eq!(decided.systems, Systems::UNIX);
    assert_eq!(
        decided.systems.json(),
        r#"["ubuntu-latest","macos-latest"]"#
    );
    assert!(decided.server);
    assert!(decided.mac_bundle);
}

#[test]
fn a_module_under_a_test_condition_is_not_a_platform_module() {
    let changed = ["crates/native/src/notice.test.rs"];

    assert_eq!(
        scope(&changed, &plain(), &graph(), false).systems,
        Systems::LINUX
    );
}

#[test]
fn a_file_below_a_windows_module_runs_on_windows_alone() {
    let sources = tree(&[
        (
            "crates/native/src/lib.rs",
            "#[cfg(windows)]\npub(crate) mod pipes;\n",
        ),
        ("crates/native/src/pipes/named.rs", "pub fn open() {}\n"),
    ]);

    assert_eq!(
        scope(
            &["crates/native/src/pipes/named.rs"],
            &sources,
            &graph(),
            false
        )
        .systems,
        Systems::WINDOWS
    );
}

#[test]
fn a_macos_module_with_its_own_path_runs_on_macos_alone() {
    let sources = tree(&[
        (
            "crates/native/src/desktop.rs",
            "#[cfg(target_os = \"macos\")]\n// the reader\n#[path = \"mac/reader.rs\"]\nmod reader;\n",
        ),
        ("crates/native/src/mac/reader.rs", "pub fn read() {}\n"),
    ]);

    assert_eq!(
        scope(
            &["crates/native/src/mac/reader.rs"],
            &sources,
            &graph(),
            false
        )
        .systems,
        Systems::MACOS
    );
}

#[test]
fn a_unix_module_runs_on_linux_and_macos_without_windows() {
    let sources = tree(&[
        ("crates/app/src/a.rs", "#[cfg(unix)]\nmod posix;\n"),
        ("crates/app/src/posix.rs", "pub fn open() {}\n"),
    ]);

    assert_eq!(
        scope(&["crates/app/src/posix.rs"], &sources, &graph(), false).systems,
        Systems::UNIX
    );
}

#[test]
fn every_way_of_writing_a_platform_condition_inside_a_file_runs_everywhere() {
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
            scope(&["crates/app/src/a.rs"], &sources, &graph(), false).systems,
            Systems::EVERY,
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
            scope(&["crates/app/src/a.rs"], &sources, &graph(), false).systems,
            Systems::LINUX,
            "{text}"
        );
    }
}

#[test]
fn root_manifests_and_unknown_files_run_the_whole_workspace_everywhere() {
    for path in [
        "Cargo.lock",
        "Cargo.toml",
        ".github/actions/check/action.yml",
        ".github/actions/tests-temp/action.yml",
        ".github/workflows/check.yml",
        ".github/workflows/mac.yml",
        "mise.toml",
        "LICENSE-MIT",
    ] {
        let decided = scope(&[path], &plain(), &graph(), false);
        assert_eq!(decided.systems, Systems::EVERY, "{path}");
        assert_eq!(decided.packages, Packages::Workspace, "{path}");
        assert!(decided.full, "{path}");
        assert!(decided.mac_bundle, "{path}");
    }
}

#[test]
fn a_crate_manifest_or_fixture_runs_everywhere_but_stays_scoped_to_affected_crates() {
    let fixture = scope(
        &["crates/desktop/fixtures/window.py"],
        &plain(),
        &graph(),
        false,
    );
    assert_eq!(fixture.systems, Systems::EVERY);
    assert_eq!(
        fixture.packages,
        selected(&[
            "dotori",
            "dotori-connectors",
            "dotori-desktop",
            "dotori-mobile-ffi"
        ])
    );

    let removed = scope(&["crates/app/src/removed.rs"], &plain(), &graph(), false);
    assert_eq!(removed.systems, Systems::EVERY);
    assert_eq!(removed.packages, selected(&["dotori"]));

    let manifest = scope(&["crates/app/Cargo.toml"], &plain(), &graph(), false);
    assert_eq!(manifest.systems, Systems::EVERY);
    assert_eq!(manifest.packages, selected(&["dotori"]));
    assert!(manifest.mac_bundle);

    for made in ["mobile/src/character.gen.ts", "mobile/src/icons.gen.ts"] {
        let drawn = scope(&[made], &plain(), &graph(), false);
        assert_eq!(drawn.systems, Systems::EVERY, "{made}");
        assert_eq!(drawn.packages, selected(&["dotori"]), "{made}");
    }
}

#[test]
fn docs_agent_notes_mobile_and_unembedded_guards_need_the_guards_alone() {
    let changed = [
        "docs/engineering/testing.md",
        ".agents/skills/a/SKILL.md",
        "mobile/app/index.tsx",
        "README.md",
        "guards/root-entries.txt",
        "guard-tests/typescript-test.yml",
        ".github/workflows/mobile.yml",
        "sgconfig.yml",
        ".githooks/commit-msg",
    ];

    let decided = scope(&changed, &plain(), &graph(), false);
    assert!(!decided.rust);
    assert_eq!(decided.systems, Systems::LINUX);
    assert_eq!(decided.systems.json(), r#"["ubuntu-latest"]"#);
    assert_eq!(decided.packages, Packages::None);
    assert!(!decided.window);
    assert!(!decided.server);
    assert!(!decided.mac_bundle);
}

#[test]
fn embedded_guard_or_asset_files_run_the_embedding_crate_on_linux() {
    let offhand = scope(&["guards/offhand-words.txt"], &plain(), &graph(), false);
    assert_eq!(offhand.systems, Systems::LINUX);
    assert_eq!(offhand.packages, selected(&["dotori"]));

    let key = scope(
        &[".github/assets/release-key.pem"],
        &plain(),
        &graph(),
        false,
    );
    assert_eq!(key.systems, Systems::LINUX);
    assert_eq!(key.packages, selected(&["dotori"]));

    let design = scope(&["DESIGN.md"], &plain(), &graph(), false);
    assert_eq!(design.systems, Systems::LINUX);
    assert_eq!(design.packages, selected(&["dotori", "xtask"]));
}

#[test]
fn main_push_runs_guards_alone_when_no_rust_file_changed_and_full_workspace_otherwise() {
    let mobile_only = scope(&["mobile/src/chat/ChatLine.tsx"], &plain(), &graph(), true);
    assert!(!mobile_only.rust);
    assert!(!mobile_only.full);
    assert_eq!(mobile_only.systems, Systems::LINUX);
    assert_eq!(mobile_only.packages, Packages::None);

    let rust_change = scope(&["crates/app/src/chat.rs"], &plain(), &graph(), true);
    assert!(rust_change.rust);
    assert_eq!(rust_change.systems, Systems::EVERY);
    assert!(rust_change.full);
    assert_eq!(rust_change.packages, Packages::Workspace);
    assert!(rust_change.window);
    assert!(rust_change.server);
    assert!(rust_change.mac_bundle);
}

#[test]
fn an_empty_or_cut_off_list_runs_the_whole_workspace_everywhere() {
    let many = vec!["crates/app/src/chat.rs"; TOO_MANY_TO_LIST];

    assert!(scope(&[], &plain(), &graph(), false).full);
    assert!(scope(&many, &plain(), &graph(), false).full);
}

#[test]
fn an_attribute_that_never_closes_is_read_past() {
    let sources = tree(&[
        (
            "crates/app/src/a.rs",
            "const OPEN: &str = \"#[\";\n#[cfg(unix)]\nmod posix;\n",
        ),
        ("crates/app/src/posix.rs", "pub fn open() {}\n"),
    ]);

    assert_eq!(
        scope(&["crates/app/src/posix.rs"], &sources, &graph(), false).systems,
        Systems::UNIX
    );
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

    let build = scope(&["crates/app/build.rs"], &sources, &graph(), false);
    assert_eq!(build.systems, Systems::EVERY);
    assert!(build.mac_bundle);
    assert_eq!(
        scope(&["crates/app/src/icon.rs"], &sources, &graph(), false).systems,
        Systems::EVERY
    );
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
        let decided = scope(&[path], &sources, &graph(), false);
        assert!(decided.rust, "{path}");
        assert_eq!(decided.systems, Systems::LINUX, "{path}");
        assert_eq!(decided.packages, selected(&["dotori"]), "{path}");
    }
    assert!(
        !scope(
            &["crates/document/fixtures/README.md"],
            &sources,
            &graph(),
            false
        )
        .rust
    );
}

#[test]
fn font_inputs_also_trigger_xtask() {
    let sources = tree(&[("crates/app/src/window/parts.rs", "pub fn draw() {}\n")]);

    let font = scope(
        &["crates/app/fonts/DotoriSans-Regular.ttf"],
        &sources,
        &graph(),
        false,
    );
    assert_eq!(font.systems, Systems::EVERY);
    assert_eq!(font.packages, selected(&["dotori", "xtask"]));

    let parts = scope(
        &["crates/app/src/window/parts.rs"],
        &sources,
        &graph(),
        false,
    );
    assert_eq!(parts.systems, Systems::LINUX);
    assert_eq!(parts.packages, selected(&["dotori", "xtask"]));
}

#[test]
fn what_the_mac_app_bundle_is_made_of_runs_on_macos_alone_with_mac_bundle_check() {
    for path in [
        ".github/assets/Info.plist",
        ".github/assets/InfoPlist.ko.strings",
        ".github/scripts/mac-image.sh",
        ".github/scripts/mac-starts.sh",
    ] {
        let decided = scope(&[path], &plain(), &graph(), false);
        assert_eq!(decided.systems, Systems::MACOS, "{path}");
        assert!(decided.mac_bundle, "{path}");
        assert!(!decided.server, "{path}");
        assert_eq!(decided.packages, selected(&["dotori"]), "{path}");
    }
}

#[test]
fn windows_chrome_runs_when_dotori_mcp_is_affected_on_windows_including_non_full_workspace() {
    let mut mcp_graph = graph();
    mcp_graph
        .dir_to_pkg
        .insert("crates/mcp".to_owned(), "dotori-mcp".to_owned());
    mcp_graph.lib_packages.insert("dotori-mcp".to_owned());
    mcp_graph
        .reverse_deps
        .entry("dotori-core".to_owned())
        .or_default()
        .insert("dotori-mcp".to_owned());
    mcp_graph.reverse_deps.insert(
        "dotori-mcp".to_owned(),
        BTreeSet::from(["dotori".to_owned()]),
    );

    let sources = tree(&[
        ("crates/mcp/src/plain.rs", "pub fn ok() {}\n"),
        (
            "crates/mcp/src/browser.rs",
            "#[cfg(windows)]\npub fn chrome() {}\n",
        ),
        ("crates/mcp/src/lib.rs", "#[cfg(windows)]\nmod win_only;\n"),
        ("crates/mcp/src/win_only.rs", "pub fn launch() {}\n"),
        (
            "crates/app/src/home.rs",
            "#[cfg(target_os = \"macos\")]\nfn folder() {}\n",
        ),
        (
            "crates/core/src/lib.rs",
            "#[cfg(windows)]\npub fn path() {}\n",
        ),
    ]);

    let mcp_plain = scope(&["crates/mcp/src/plain.rs"], &sources, &mcp_graph, false);
    assert_eq!(mcp_plain.systems, Systems::LINUX);
    assert!(!mcp_plain.windows_chrome);

    let mcp_win_only = scope(&["crates/mcp/src/win_only.rs"], &sources, &mcp_graph, false);
    assert_eq!(mcp_win_only.systems, Systems::WINDOWS);
    assert!(mcp_win_only.windows_chrome);
    assert!(
        mcp_win_only
            .format_outputs(&mcp_graph)
            .contains("windows_chrome=true\n")
    );

    let mcp_platform = scope(&["crates/mcp/src/browser.rs"], &sources, &mcp_graph, false);
    assert_eq!(mcp_platform.systems, Systems::EVERY);
    assert!(mcp_platform.windows_chrome);
    assert!(
        mcp_platform
            .format_outputs(&mcp_graph)
            .contains("windows_chrome=true\n")
    );

    let app_platform = scope(&["crates/app/src/home.rs"], &sources, &mcp_graph, false);
    assert_eq!(app_platform.systems, Systems::EVERY);
    assert!(!app_platform.windows_chrome);
    assert!(
        app_platform
            .format_outputs(&mcp_graph)
            .contains("windows_chrome=false\n")
    );

    let mut all_core_graph = WorkspaceGraph {
        dir_to_pkg: BTreeMap::from([
            ("crates/core".to_owned(), "dotori-core".to_owned()),
            ("crates/mcp".to_owned(), "dotori-mcp".to_owned()),
            ("crates/app".to_owned(), "dotori".to_owned()),
        ]),
        reverse_deps: BTreeMap::from([
            (
                "dotori-core".to_owned(),
                BTreeSet::from(["dotori-mcp".to_owned(), "dotori".to_owned()]),
            ),
            (
                "dotori-mcp".to_owned(),
                BTreeSet::from(["dotori".to_owned()]),
            ),
        ]),
        lib_packages: BTreeSet::from(["dotori-core".to_owned(), "dotori-mcp".to_owned()]),
    };
    let core_platform = scope(
        &["crates/core/src/lib.rs"],
        &sources,
        &all_core_graph,
        false,
    );
    assert_eq!(core_platform.systems, Systems::EVERY);
    assert_eq!(core_platform.packages, Packages::Workspace);
    assert_eq!(core_platform.packages.cargo_args(), "--workspace");
    assert!(!core_platform.mac_bundle);
    assert!(!core_platform.full);
    assert!(core_platform.windows_chrome);
    assert!(
        core_platform
            .format_outputs(&all_core_graph)
            .contains("windows_chrome=true\n")
    );

    all_core_graph.dir_to_pkg.remove("crates/mcp");
    let main_rust = scope(&["crates/core/src/lib.rs"], &sources, &all_core_graph, true);
    assert!(main_rust.full);
    assert!(main_rust.windows_chrome);
}

#[test]
fn spared_systems_always_complements_scheduled_systems() {
    assert_eq!(Systems::EVERY.spared().json(), r#"[]"#);
    assert_eq!(
        Systems::LINUX.spared().json(),
        r#"["macos-latest","windows-latest"]"#
    );
    assert_eq!(
        Systems::MACOS.spared().json(),
        r#"["ubuntu-latest","windows-latest"]"#
    );
    assert_eq!(
        Systems::WINDOWS.spared().json(),
        r#"["ubuntu-latest","macos-latest"]"#
    );
    assert_eq!(Systems::UNIX.spared().json(), r#"["windows-latest"]"#);

    let g = graph();
    let linux_only = scope(&["crates/app/src/chat.rs"], &plain(), &g, false);
    assert!(
        linux_only
            .format_outputs(&g)
            .contains("spared_systems=[\"macos-latest\",\"windows-latest\"]\n")
    );

    let macos_only = scope(&[".github/assets/Info.plist"], &plain(), &g, false);
    assert!(
        macos_only
            .format_outputs(&g)
            .contains("spared_systems=[\"ubuntu-latest\",\"windows-latest\"]\n")
    );

    let main_full = scope(&["crates/app/src/chat.rs"], &plain(), &g, true);
    assert!(main_full.format_outputs(&g).contains("spared_systems=[]\n"));
}

#[test]
fn workspace_graph_loads_from_the_real_repository() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let loaded = WorkspaceGraph::load(&root).expect("load workspace metadata");

    assert_eq!(loaded.package_of("crates/app/src/main.rs"), Some("dotori"));
    assert_eq!(loaded.package_of("crates/xtask/src/main.rs"), Some("xtask"));
    assert!(!loaded.lib_packages.contains("dotori"));
    assert!(!loaded.lib_packages.contains("xtask"));
    assert!(loaded.lib_packages.contains("dotori-core"));

    let core_affected = loaded.affected(&BTreeSet::from(["dotori-core".to_owned()]));
    assert!(core_affected.contains("dotori"));
    assert!(core_affected.contains("dotori-mobile-ffi"));
    assert!(!core_affected.contains("xtask"));
}

#[test]
fn check_workflow_scope_outputs_and_references_match_format_outputs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let yaml = std::fs::read_to_string(root.join(".github/workflows/check.yml"))
        .expect("read .github/workflows/check.yml");
    let contract = crate::workflow_contract::WorkflowContract::parse(&yaml);
    let graph = WorkspaceGraph::load(&root).expect("load workspace metadata");

    let full_keys =
        crate::workflow_contract::output_keys(&CheckScope::full_workspace().format_outputs(&graph));
    let guards_keys =
        crate::workflow_contract::output_keys(&CheckScope::guards_only().format_outputs(&graph));

    assert_eq!(full_keys, guards_keys);
    assert!(!contract.scope_outputs.is_empty());
    assert_eq!(full_keys, contract.scope_outputs);
    assert!(!contract.scope_output_refs.is_empty());
    for referenced in &contract.scope_output_refs {
        assert!(
            full_keys.contains(referenced),
            "check.yml references needs.scope.outputs.{referenced}, which CheckScope::format_outputs does not emit"
        );
    }
}
