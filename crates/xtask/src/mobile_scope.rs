//! Which jobs the `mobile` workflow needs for a set of changed files.
//!
//! On pull requests, test-only and tooling changes under `mobile/` run the Linux bun and
//! Playwright checks alone; app sources under `mobile/src/` and `mobile/app/` also run the Linux
//! `native` job so `tsconfig.ios.json` and `tsconfig.android.json` always check platform module
//! resolution against generated FFI bindings without building Android APKs or occupying macOS
//! runners. Native config, plugins, Expo modules, FFI bindings, platform-specific sources, and
//! Reanimated motion files trigger the native app builds they can break. Changes under Rust crates
//! that `dotori-mobile-ffi` depends on without touching `mobile/` run the Linux native integration
//! test and cross-check the Rust library for both iOS and Android on pull requests. Changes to
//! `Cargo.lock` trigger mobile builds only when the transitive normal dependency graph of
//! `dotori-mobile-ffi` actually changed. On `main`, any push that affects mobile runs the full
//! suite (`js`, `native`, `android`, `ios`) so caches stay fresh and failure reporting accurately
//! tracks `main` health, while unrelated pushes (such as desktop-only `Cargo.lock` updates) skip
//! every mobile job.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::error::Error;
use std::io::Read;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

const MOBILE_FFI_PACKAGE: &str = "dotori-mobile-ffi";
const TOO_MANY_TO_LIST: usize = 3000;
const MOBILE_JS_EXTERNAL: [&str; 3] = [
    "DESIGN.md",
    "guards/mobile-deps.txt",
    "guards/mobile-entries.txt",
];
const ALL_MOBILE_ROOT_FILES: [&str; 5] = [
    "Cargo.toml",
    "mise.toml",
    ".github/actions/ios/action.yml",
    ".github/workflows/mac.yml",
    ".github/workflows/mobile.yml",
];
const TEST_PC_PREFIXES: [&str; 2] = [
    "crates/connectors/src/peer/",
    "crates/connectors/src/channel/app/",
];
const TEST_PC_FILES: [&str; 1] = ["crates/connectors/src/channel/app.rs"];
const NATIVE_BRIDGE_FILES: [&str; 5] = [
    "mobile/tools/ffi.ts",
    "mobile/tools/ubrn.ts",
    "mobile/tools/ubrn.Cargo.lock",
    "mobile/src/link/index.native.ts",
    "mobile/src/notices/task.native.ts",
];

/// Complete CI decision for the `mobile` workflow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MobileScope {
    /// Run `mise run mobile` and `mise run mobile-e2e` on Linux.
    pub js: bool,
    /// Run `mise run mobile-native` against a test PC on Linux.
    pub native: bool,
    /// Run `mise run mobile-android` debug APK build on Linux.
    pub android: bool,
    /// Run `mise run mobile-ios` simulator build on macOS.
    pub ios: bool,
    /// Cross-check `dotori-mobile-ffi` for iOS and Android targets on Linux.
    pub compiled: bool,
}

impl MobileScope {
    fn all() -> Self {
        Self {
            js: true,
            native: true,
            android: true,
            ios: true,
            compiled: false,
        }
    }

    /// Whether at least one mobile workflow job is required.
    pub fn any(self) -> bool {
        self.js || self.native || self.android || self.ios || self.compiled
    }

    /// Formats the scope as `key=value` lines for `$GITHUB_OUTPUT`.
    pub fn format_outputs(self) -> String {
        format!(
            "js={}\nnative={}\nandroid={}\nios={}\ncompiled={}\n",
            self.js, self.native, self.android, self.ios, self.compiled
        )
    }
}

/// Workspace dependency metadata needed to resolve `dotori-mobile-ffi`'s Rust footprint.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MobileMetadata {
    /// Relative workspace crate directories transitively required by `dotori-mobile-ffi` (non-dev).
    pub linked_dirs: BTreeSet<String>,
    /// Workspace package name to its direct non-dev dependency names.
    pub normal_deps: BTreeMap<String, BTreeSet<String>>,
}

impl MobileMetadata {
    /// Extracts `dotori-mobile-ffi`'s non-dev workspace dependency closure from `cargo metadata`.
    pub fn from_metadata(meta: &Value) -> Result<Self, String> {
        let root = meta["workspace_root"]
            .as_str()
            .ok_or("cargo metadata has no workspace_root")?;
        let root_path = Path::new(root);
        let packages = meta["packages"]
            .as_array()
            .ok_or("cargo metadata has no packages array")?;

        let mut by_name: BTreeMap<String, &Value> = BTreeMap::new();
        let mut normal_deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        for package in packages {
            let name = package["name"]
                .as_str()
                .ok_or("a workspace package has no name")?;
            by_name.insert(name.to_owned(), package);
            let mut deps = BTreeSet::new();
            if let Some(list) = package["dependencies"].as_array() {
                for dep in list {
                    if dep["kind"].as_str() == Some("dev") {
                        continue;
                    }
                    if let Some(dep_name) = dep["package"].as_str().or_else(|| dep["name"].as_str())
                    {
                        deps.insert(dep_name.to_owned());
                    }
                }
            }
            normal_deps.insert(name.to_owned(), deps);
        }

        if !by_name.contains_key(MOBILE_FFI_PACKAGE) {
            return Err(format!(
                "{MOBILE_FFI_PACKAGE} is missing from cargo metadata"
            ));
        }

        let mut seen = BTreeSet::from([MOBILE_FFI_PACKAGE.to_owned()]);
        let mut todo = vec![MOBILE_FFI_PACKAGE.to_owned()];
        while let Some(name) = todo.pop() {
            let Some(package) = by_name.get(&name) else {
                continue;
            };
            let Some(deps) = package["dependencies"].as_array() else {
                continue;
            };
            for dep in deps {
                if dep["path"].as_str().is_none() || dep["kind"].as_str() == Some("dev") {
                    continue;
                }
                let dep_name = dep["package"]
                    .as_str()
                    .or_else(|| dep["name"].as_str())
                    .unwrap_or_default();
                if by_name.contains_key(dep_name) && seen.insert(dep_name.to_owned()) {
                    todo.push(dep_name.to_owned());
                }
            }
        }

        let mut linked_dirs = BTreeSet::new();
        for name in seen {
            let manifest = by_name[&name]["manifest_path"]
                .as_str()
                .ok_or("a workspace package has no manifest_path")?;
            let dir = Path::new(manifest)
                .parent()
                .and_then(|parent| parent.strip_prefix(root_path).ok())
                .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                .ok_or_else(|| format!("manifest {manifest} is not under {root}"))?;
            linked_dirs.insert(dir);
        }

        Ok(Self {
            linked_dirs,
            normal_deps,
        })
    }

    /// Loads mobile metadata by running `cargo metadata --no-deps --format-version 1 --offline`.
    pub fn load(workspace_root: &Path) -> Result<Self, Box<dyn Error>> {
        let output = Command::new("cargo")
            .args([
                "metadata",
                "--no-deps",
                "--format-version",
                "1",
                "--offline",
            ])
            .current_dir(workspace_root)
            .output()?;
        if !output.status.success() {
            return Err(format!(
                "cargo metadata failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        let meta: Value = serde_json::from_slice(&output.stdout)?;
        Ok(Self::from_metadata(&meta)?)
    }
}

/// Computes which `mobile` workflow jobs must run for `changed`.
pub fn decide(
    changed: &[&str],
    linked_dirs: &BTreeSet<String>,
    reanimated_files: &BTreeSet<String>,
    lock_changed: bool,
    main_branch: bool,
) -> MobileScope {
    if changed.is_empty() || changed.len() >= TOO_MANY_TO_LIST {
        return MobileScope::all();
    }

    let has_mobile_code = changed
        .iter()
        .any(|path| path.starts_with("mobile/") && !path.ends_with(".md"));

    let mut scope = MobileScope::default();

    for &path in changed {
        if ALL_MOBILE_ROOT_FILES.contains(&path) {
            scope = MobileScope::all();
            continue;
        }
        if path == "Cargo.lock" {
            if lock_changed {
                scope.native = true;
                scope.android = true;
                scope.ios = true;
            }
            continue;
        }
        if MOBILE_JS_EXTERNAL.contains(&path) {
            scope.js = true;
            continue;
        }
        if path.ends_with(".md") {
            continue;
        }
        if path.starts_with("crates/app/fonts/") {
            scope.js = true;
            scope.android = true;
            scope.ios = true;
            continue;
        }
        if path.starts_with("crates/mobile-ffi/") {
            scope.native = true;
            scope.android = true;
            scope.ios = true;
            continue;
        }
        if linked_dirs
            .iter()
            .any(|dir| path.starts_with(&format!("{dir}/")))
        {
            scope.native = true;
            if has_mobile_code {
                scope.android = true;
                scope.ios = true;
            } else {
                scope.compiled = true;
            }
            continue;
        }
        if TEST_PC_FILES.contains(&path)
            || TEST_PC_PREFIXES
                .iter()
                .any(|prefix| path.starts_with(prefix))
        {
            scope.native = true;
            continue;
        }
        if let Some(rest) = path.strip_prefix("mobile/") {
            scope.js = true;
            classify_mobile_file(path, rest, reanimated_files, &mut scope);
        }
    }

    if !scope.any() {
        return MobileScope::default();
    }
    if main_branch {
        return MobileScope::all();
    }
    if scope.ios && scope.android {
        scope.compiled = false;
    }

    scope
}

fn classify_mobile_file(
    full_path: &str,
    rest: &str,
    reanimated_files: &BTreeSet<String>,
    scope: &mut MobileScope,
) {
    if rest.starts_with("native/") {
        scope.native = true;
        return;
    }
    if is_test_source(rest) {
        return;
    }
    if NATIVE_BRIDGE_FILES.contains(&full_path)
        || rest.starts_with("link/")
        || rest.starts_with("modules/")
    {
        scope.native = true;
        scope.android = true;
        scope.ios = true;
        return;
    }
    if rest == "tsconfig.ios.json" {
        scope.native = true;
        scope.ios = true;
        return;
    }
    if rest == "tsconfig.android.json" {
        scope.native = true;
        scope.android = true;
        return;
    }
    if !rest.contains('/') {
        scope.native = true;
        scope.android = true;
        scope.ios = true;
        return;
    }
    if rest == "tools/device.ts" || rest.starts_with("plugins/") {
        scope.android = true;
        scope.ios = true;
        return;
    }
    if rest.starts_with("ios/") {
        scope.ios = true;
        return;
    }
    if rest.starts_with("android/") {
        scope.android = true;
        return;
    }
    if rest.starts_with("src/") || rest.starts_with("app/") {
        scope.native = true;
        if has_platform_suffix(rest, "ios") {
            scope.ios = true;
        } else if has_platform_suffix(rest, "android") {
            scope.android = true;
        } else if has_platform_suffix(rest, "native") || reanimated_files.contains(full_path) {
            scope.android = true;
            scope.ios = true;
        }
    }
}

fn is_test_source(path: &str) -> bool {
    path.ends_with(".test.ts") || path.ends_with(".test.tsx")
}

fn has_platform_suffix(rest: &str, suffix: &str) -> bool {
    if !(rest.starts_with("src/") || rest.starts_with("app/")) {
        return false;
    }
    rest.ends_with(&format!(".{suffix}.ts")) || rest.ends_with(&format!(".{suffix}.tsx"))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct LockEntry {
    name: String,
    version: String,
    source: Option<String>,
    checksum: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct LockPackage {
    entry: LockEntry,
    dependencies: Vec<String>,
}

fn parse_lockfile(content: &str) -> Vec<LockPackage> {
    let mut packages = Vec::new();
    let mut current: Option<LockPackage> = None;
    let mut in_deps = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[package]]" {
            if let Some(pkg) = current.take() {
                packages.push(pkg);
            }
            current = Some(LockPackage::default());
            in_deps = false;
            continue;
        }
        if line.starts_with('[') {
            if let Some(pkg) = current.take() {
                packages.push(pkg);
            }
            in_deps = false;
            continue;
        }
        let Some(pkg) = current.as_mut() else {
            continue;
        };
        if in_deps {
            if line == "]" {
                in_deps = false;
            } else if let Some(dep) = quoted_value(line) {
                pkg.dependencies.push(dep);
            }
            continue;
        }
        if let Some(value) = line.strip_prefix("name = ") {
            if let Some(parsed) = quoted_value(value) {
                pkg.entry.name = parsed;
            }
        } else if let Some(value) = line.strip_prefix("version = ") {
            if let Some(parsed) = quoted_value(value) {
                pkg.entry.version = parsed;
            }
        } else if let Some(value) = line.strip_prefix("source = ") {
            pkg.entry.source = quoted_value(value);
        } else if let Some(value) = line.strip_prefix("checksum = ") {
            pkg.entry.checksum = quoted_value(value);
        } else if let Some(value) = line.strip_prefix("dependencies = ") {
            if value.starts_with('[') && value.ends_with(']') {
                for item in value[1..value.len() - 1].split(',') {
                    if let Some(dep) = quoted_value(item.trim()) {
                        pkg.dependencies.push(dep);
                    }
                }
            } else if value == "[" {
                in_deps = true;
            }
        }
    }

    if let Some(pkg) = current {
        packages.push(pkg);
    }

    packages
}

fn quoted_value(text: &str) -> Option<String> {
    let trimmed = text.trim().trim_end_matches(',');
    let inner = trimmed.strip_prefix('"')?.strip_suffix('"')?;
    Some(inner.to_owned())
}

fn reached_packages(
    content: &str,
    normal_deps: &BTreeMap<String, BTreeSet<String>>,
) -> Result<Option<BTreeSet<LockEntry>>, String> {
    let packages = parse_lockfile(content);
    let mut named: BTreeMap<&str, Vec<&LockPackage>> = BTreeMap::new();
    for pkg in &packages {
        named.entry(pkg.entry.name.as_str()).or_default().push(pkg);
    }

    let find = |spec: &str| -> Result<Vec<&LockPackage>, String> {
        let mut parts = spec.split(' ');
        let name = parts.next().unwrap_or_default();
        let version = parts.next();
        let source = parts
            .next()
            .map(|value| value.trim_start_matches('(').trim_end_matches(')'));
        let candidates = named
            .get(name)
            .ok_or_else(|| format!("Cargo.lock names {spec} but has no such package"))?;
        let found: Vec<&LockPackage> = candidates
            .iter()
            .copied()
            .filter(|pkg| version.is_none_or(|ver| pkg.entry.version == ver))
            .filter(|pkg| source.is_none_or(|src| pkg.entry.source.as_deref() == Some(src)))
            .collect();
        if found.is_empty() {
            return Err(format!(
                "Cargo.lock names {spec} but has no matching package"
            ));
        }
        Ok(found)
    };

    if !named.contains_key(MOBILE_FFI_PACKAGE) {
        return Ok(None);
    }

    let mut seen = BTreeSet::new();
    let mut todo = find(MOBILE_FFI_PACKAGE)?;
    while let Some(pkg) = todo.pop() {
        if !seen.insert(pkg.entry.clone()) {
            continue;
        }
        for spec in &pkg.dependencies {
            let dep_name = spec.split(' ').next().unwrap_or_default();
            if pkg.entry.source.is_none()
                && !normal_deps
                    .get(pkg.entry.name.as_str())
                    .is_some_and(|deps| deps.contains(dep_name))
            {
                continue;
            }
            todo.extend(find(spec)?);
        }
    }

    Ok(Some(seen))
}

/// Returns whether the transitive normal dependencies of `dotori-mobile-ffi` differ between two lockfiles.
pub fn lock_affects_mobile(
    before: &str,
    after: &str,
    normal_deps: &BTreeMap<String, BTreeSet<String>>,
) -> Result<bool, String> {
    let after_set = reached_packages(after, normal_deps)?
        .ok_or_else(|| format!("{MOBILE_FFI_PACKAGE} is missing from Cargo.lock"))?;
    let before_set = reached_packages(before, normal_deps)?;
    Ok(before_set.as_ref() != Some(&after_set))
}

fn find_reanimated(workspace_root: &Path, changed: &[&str]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for &path in changed {
        let Some(rest) = path.strip_prefix("mobile/") else {
            continue;
        };
        if !(rest.starts_with("src/") || rest.starts_with("app/"))
            || !(rest.ends_with(".ts") || rest.ends_with(".tsx"))
            || is_test_source(rest)
        {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(workspace_root.join(path))
            && text.contains("react-native-reanimated")
        {
            found.insert(path.to_owned());
        }
    }
    found
}

/// Runs `xtask mobile-scope [--main] [--base-lock <path>]`, printing `$GITHUB_OUTPUT` lines.
pub fn run(workspace_root: &Path, args: &[String]) -> Result<Vec<String>, Box<dyn Error>> {
    let mut main_branch = false;
    let mut base_lock: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--main" => main_branch = true,
            "--base-lock" => {
                index += 1;
                let value = args.get(index).ok_or("--base-lock requires a file path")?;
                base_lock = Some(value.clone());
            }
            other => return Err(format!("unknown mobile-scope flag: {other}").into()),
        }
        index += 1;
    }

    let mut listing = String::new();
    std::io::stdin().read_to_string(&mut listing)?;
    let changed: Vec<&str> = listing
        .lines()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .collect();

    let meta = MobileMetadata::load(workspace_root)?;
    let reanimated = find_reanimated(workspace_root, &changed);
    let lock_changed = if changed.contains(&"Cargo.lock") {
        match base_lock {
            Some(base_path) => {
                let before = std::fs::read_to_string(base_path)?;
                let after = std::fs::read_to_string(workspace_root.join("Cargo.lock"))?;
                lock_affects_mobile(&before, &after, &meta.normal_deps)?
            }
            None => true,
        }
    } else {
        false
    };

    let decided = decide(
        &changed,
        &meta.linked_dirs,
        &reanimated,
        lock_changed,
        main_branch,
    );
    print!("{}", decided.format_outputs());
    Ok(Vec::new())
}

#[cfg(test)]
#[path = "mobile_scope.test.rs"]
mod tests;
