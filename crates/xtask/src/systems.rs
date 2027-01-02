//! Which operating systems and workspace packages CI checks for a change.
//!
//! macOS and Windows runners are the expensive ones, so a pull request runs only on the operating
//! systems that a changed file can affect. A Rust source under `crates/` runs on Linux alone when
//! no build condition names a platform, neither inside the file nor on the `mod` line that brings
//! it in, and it is no build script. A file brought in solely under an OS-specific `mod` gate
//! runs only on that OS, and the Mac app bundle metadata and launch scripts run only on macOS.
//! Files that no Rust source embeds and that only the guard checks read stay in the guards scope.
//! Every other file that affects Rust builds maps to its workspace package and reverse dependents,
//! or the whole workspace for root manifests and tool configs. On `main`, a Rust-touching push
//! runs every system and the full workspace, while a push that changes only docs, mobile, or guard
//! files runs the guards alone.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::error::Error;
use std::io::Read;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

/// What `cargo metadata --no-deps --format-version 1 --offline` tells about the workspace.
pub fn workspace_metadata(workspace_root: &Path) -> Result<Value, Box<dyn Error>> {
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
    Ok(serde_json::from_slice(&output.stdout)?)
}

const PLATFORM_WORDS: [&str; 8] = [
    "target_os",
    "target_family",
    "target_vendor",
    "target_env",
    "target_arch",
    "target_pointer_width",
    "windows",
    "unix",
];
const BUILD_SCRIPT_CONDITION: &str = "CARGO_CFG_";
const READ_BY_RUST: [&str; 2] = ["mobile/src/character.gen.ts", "mobile/src/icons.gen.ts"];
const NOT_READ_BY_RUST: [&str; 3] = ["docs/", ".agents/", "mobile/"];
const GUARD_ONLY_DIRS: [&str; 4] = [".github/", "guards/", "guard-tests/", ".githooks/"];
const GUARD_ONLY_FILES: [&str; 1] = ["sgconfig.yml"];
const ROOT_WORKSPACE_FILES: [&str; 11] = [
    ".github/actions/check/action.yml",
    ".github/actions/tests-temp/action.yml",
    ".github/workflows/check.yml",
    ".github/workflows/mac.yml",
    "Cargo.toml",
    "Cargo.lock",
    "mise.toml",
    "clippy.toml",
    "rustfmt.toml",
    "deny.toml",
    ".config/nextest.toml",
];
const MAC_APP: [&str; 2] = [".github/assets/Info", ".github/scripts/mac-"];
const MAC_BUNDLE_PREFIXES: [&str; 5] = [
    "crates/app/src/daemon/",
    "crates/native/",
    "crates/starts/",
    ".github/assets/Info",
    ".github/scripts/mac-",
];
const MAC_BUNDLE_FILES: [&str; 9] = [
    "crates/app/src/main.rs",
    "crates/app/src/tray.rs",
    "crates/app/src/launch.rs",
    "crates/app/src/autostart.rs",
    "crates/app/src/daemon.rs",
    "crates/app/src/lock.rs",
    "crates/app/src/keychain.rs",
    "crates/app/build.rs",
    "crates/app/Cargo.toml",
];
const XTASK_FONT_INPUTS: [&str; 2] = ["crates/app/fonts/", "crates/app/src/window/parts.rs"];
const TOO_MANY_TO_LIST: usize = 3000;

/// Set of operating system runners the `check` matrix needs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Systems {
    /// Run on `ubuntu-latest`.
    pub linux: bool,
    /// Run on `macos-latest`.
    pub macos: bool,
    /// Run on `windows-latest`.
    pub windows: bool,
}

impl Systems {
    /// Linux runner only.
    pub const LINUX: Self = Self {
        linux: true,
        macos: false,
        windows: false,
    };

    /// macOS runner only.
    pub const MACOS: Self = Self {
        linux: false,
        macos: true,
        windows: false,
    };

    /// Windows runner only.
    pub const WINDOWS: Self = Self {
        linux: false,
        macos: false,
        windows: true,
    };

    /// Unix runners (Linux and macOS).
    pub const UNIX: Self = Self {
        linux: true,
        macos: true,
        windows: false,
    };

    /// All three runners (Linux, macOS, and Windows).
    pub const EVERY: Self = Self {
        linux: true,
        macos: true,
        windows: true,
    };

    /// Combines two runner sets.
    pub fn union(self, other: Self) -> Self {
        Self {
            linux: self.linux || other.linux,
            macos: self.macos || other.macos,
            windows: self.windows || other.windows,
        }
    }

    /// Whether all three runners are included.
    pub fn is_every(self) -> bool {
        self.linux && self.macos && self.windows
    }

    /// Runners from `EVERY` omitted by this set.
    pub fn spared(self) -> Self {
        Self {
            linux: !self.linux,
            macos: !self.macos,
            windows: !self.windows,
        }
    }

    /// JSON array of GitHub Actions runners in canonical order.
    pub fn json(self) -> String {
        let mut list = Vec::with_capacity(3);
        if self.linux {
            list.push("\"ubuntu-latest\"");
        }
        if self.macos {
            list.push("\"macos-latest\"");
        }
        if self.windows {
            list.push("\"windows-latest\"");
        }
        format!("[{}]", list.join(","))
    }
}

/// Which Cargo packages need linting and testing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Packages {
    /// No Rust packages need checking.
    None,
    /// Only the listed packages (already expanded with reverse dependents) need checking.
    Selected(BTreeSet<String>),
    /// The entire workspace needs checking.
    Workspace,
}

impl Packages {
    /// Whether `package` is covered by this selection.
    pub fn includes(&self, package: &str) -> bool {
        match self {
            Self::None => false,
            Self::Selected(set) => set.contains(package),
            Self::Workspace => true,
        }
    }

    /// Cargo package selection flags for `clippy` and `nextest`.
    pub fn cargo_args(&self) -> String {
        match self {
            Self::None => String::new(),
            Self::Workspace => "--workspace".to_owned(),
            Self::Selected(set) => set
                .iter()
                .map(|pkg| format!("-p {pkg}"))
                .collect::<Vec<_>>()
                .join(" "),
        }
    }

    /// Cargo package selection flags restricted to packages with a library target, for `--doc`.
    pub fn doc_args(&self, graph: &WorkspaceGraph) -> String {
        match self {
            Self::None => String::new(),
            Self::Workspace => "--workspace".to_owned(),
            Self::Selected(set) => set
                .iter()
                .filter(|pkg| graph.lib_packages.contains(pkg.as_str()))
                .map(|pkg| format!("-p {pkg}"))
                .collect::<Vec<_>>()
                .join(" "),
        }
    }
}

/// Complete CI decision for the `check` workflow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckScope {
    /// Whether any Rust compilation or test is required.
    pub rust: bool,
    /// Which OS runners to execute on.
    pub systems: Systems,
    /// Which Cargo packages to check.
    pub packages: Packages,
    /// Whether the full workspace is being verified on every OS.
    pub full: bool,
    /// Whether the GPUI window test suite must run.
    pub window: bool,
    /// Whether the headless Linux server clippy check must run.
    pub server: bool,
    /// Whether the macOS `.app`/`.dmg` startup check must run.
    pub mac_bundle: bool,
    /// Whether the Windows Google Chrome MCP test must run.
    pub windows_chrome: bool,
}

impl CheckScope {
    fn full_workspace() -> Self {
        Self {
            rust: true,
            systems: Systems::EVERY,
            packages: Packages::Workspace,
            full: true,
            window: true,
            server: true,
            mac_bundle: true,
            windows_chrome: true,
        }
    }

    fn guards_only() -> Self {
        Self {
            rust: false,
            systems: Systems::LINUX,
            packages: Packages::None,
            full: false,
            window: false,
            server: false,
            mac_bundle: false,
            windows_chrome: false,
        }
    }

    /// Formats the scope as `key=value` lines for `$GITHUB_OUTPUT`.
    pub fn format_outputs(&self, graph: &WorkspaceGraph) -> String {
        format!(
            "rust={}\nsystems={}\nspared_systems={}\nfull={}\npackages={}\ndoc_packages={}\nwindow={}\nserver={}\nmac_bundle={}\nwindows_chrome={}\n",
            self.rust,
            self.systems.json(),
            self.systems.spared().json(),
            self.full,
            self.packages.cargo_args(),
            self.packages.doc_args(graph),
            self.window,
            self.server,
            self.mac_bundle,
            self.windows_chrome,
        )
    }
}

/// Workspace package locations, reverse dependencies, and library target membership.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceGraph {
    /// Relative directory (for example `crates/app`) to Cargo package name.
    pub dir_to_pkg: BTreeMap<String, String>,
    /// Cargo package name to direct workspace reverse dependents (normal, build, and dev).
    pub reverse_deps: BTreeMap<String, BTreeSet<String>>,
    /// Workspace package names that have at least one library target (supporting `--doc`).
    pub lib_packages: BTreeSet<String>,
}

impl WorkspaceGraph {
    /// Builds the workspace graph from the JSON emitted by `cargo metadata --no-deps --format-version 1`.
    pub fn from_metadata(meta: &Value) -> Result<Self, String> {
        let root = meta["workspace_root"]
            .as_str()
            .ok_or("cargo metadata has no workspace_root")?;
        let root_path = Path::new(root);
        let packages = meta["packages"]
            .as_array()
            .ok_or("cargo metadata has no packages array")?;

        let mut graph = Self::default();
        let mut names = BTreeSet::new();

        for package in packages {
            let name = package["name"]
                .as_str()
                .ok_or("a workspace package has no name")?;
            let manifest = package["manifest_path"]
                .as_str()
                .ok_or("a workspace package has no manifest_path")?;
            let dir = Path::new(manifest)
                .parent()
                .and_then(|parent| parent.strip_prefix(root_path).ok())
                .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                .ok_or_else(|| format!("manifest {manifest} is not under {root}"))?;

            names.insert(name.to_owned());
            graph.dir_to_pkg.insert(dir, name.to_owned());

            let has_lib = package["targets"].as_array().is_some_and(|targets| {
                targets.iter().any(|target| {
                    target["kind"].as_array().is_some_and(|kinds| {
                        kinds.iter().any(|kind| {
                            matches!(
                                kind.as_str(),
                                Some(
                                    "lib"
                                        | "rlib"
                                        | "dylib"
                                        | "cdylib"
                                        | "staticlib"
                                        | "proc-macro"
                                )
                            )
                        })
                    })
                })
            });
            if has_lib {
                graph.lib_packages.insert(name.to_owned());
            }
        }

        for package in packages {
            let pkg_name = package["name"]
                .as_str()
                .ok_or("a workspace package has no name")?;
            let Some(deps) = package["dependencies"].as_array() else {
                continue;
            };
            for dep in deps {
                if dep["path"].as_str().is_none() {
                    continue;
                }
                let dep_name = dep["package"]
                    .as_str()
                    .or_else(|| dep["name"].as_str())
                    .unwrap_or_default();
                if names.contains(dep_name) {
                    graph
                        .reverse_deps
                        .entry(dep_name.to_owned())
                        .or_default()
                        .insert(pkg_name.to_owned());
                }
            }
        }

        Ok(graph)
    }

    /// Loads the workspace graph with [`workspace_metadata`].
    pub fn load(workspace_root: &Path) -> Result<Self, Box<dyn Error>> {
        Ok(Self::from_metadata(&workspace_metadata(workspace_root)?)?)
    }

    /// Returns the workspace package owning `path`, if `path` lies inside a member directory.
    pub fn package_of(&self, path: &str) -> Option<&str> {
        self.dir_to_pkg.iter().find_map(|(dir, pkg)| {
            (path == dir || path.starts_with(&format!("{dir}/"))).then_some(pkg.as_str())
        })
    }

    /// Expands `seeds` to include every transitive workspace reverse dependent.
    pub fn affected(&self, seeds: &BTreeSet<String>) -> BTreeSet<String> {
        let mut seen = seeds.clone();
        let mut stack: Vec<String> = seeds.iter().cloned().collect();
        while let Some(pkg) = stack.pop() {
            if let Some(dependents) = self.reverse_deps.get(&pkg) {
                for dep in dependents {
                    if seen.insert(dep.clone()) {
                        stack.push(dep.clone());
                    }
                }
            }
        }
        seen
    }
}

/// Platform-gated source files and module folders discovered in `crates/`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Platform {
    files: BTreeMap<String, Systems>,
    folders: Vec<(String, Systems)>,
}

impl Platform {
    /// Scans Rust sources to map each platform-gated file or folder to the OS runners it affects.
    pub fn of(sources: &BTreeMap<String, String>) -> Self {
        let mut platform = Self::default();
        for (path, text) in sources {
            let items = attributed(text);
            if names_a_platform(text) || path.ends_with("/build.rs") {
                platform.add_file(path, Systems::EVERY);
            }
            let (folder, stem) = match path.rsplit_once('/') {
                Some((folder, file)) => (folder, file.split('.').next().unwrap_or_default()),
                None => continue,
            };
            for module in items {
                if let Some(file) = module.path {
                    platform.add_file(&format!("{folder}/{file}"), module.systems);
                    continue;
                }
                for home in [folder.to_owned(), format!("{folder}/{stem}")] {
                    platform.add_file(&format!("{home}/{}.rs", module.name), module.systems);
                    platform
                        .folders
                        .push((format!("{home}/{}/", module.name), module.systems));
                }
            }
        }
        platform
    }

    fn add_file(&mut self, path: &str, systems: Systems) {
        self.files
            .entry(path.to_owned())
            .and_modify(|existing| *existing = existing.union(systems))
            .or_insert(systems);
    }

    fn systems_for(&self, path: &str) -> Option<Systems> {
        let mut found: Option<Systems> = self.files.get(path).copied();
        for (folder, systems) in &self.folders {
            if path.starts_with(folder) {
                found = Some(found.map_or(*systems, |cur| cur.union(*systems)));
            }
        }
        found
    }
}

/// Computes the OS runners, affected packages, and extra checks for a set of changed files.
pub fn scope(
    changed: &[&str],
    sources: &BTreeMap<String, String>,
    graph: &WorkspaceGraph,
    main_branch: bool,
) -> CheckScope {
    if changed.is_empty() || changed.len() >= TOO_MANY_TO_LIST {
        return CheckScope::full_workspace();
    }

    let platform = Platform::of(sources);
    let mut rust = false;
    let mut systems = Systems::default();
    let mut workspace_wide = false;
    let mut seeds = BTreeSet::new();
    let mut mac_bundle = false;

    for &path in changed {
        if ROOT_WORKSPACE_FILES.contains(&path) {
            rust = true;
            systems = Systems::EVERY;
            workspace_wide = true;
            mac_bundle = true;
        } else if MAC_APP.iter().any(|mac| path.starts_with(mac)) {
            rust = true;
            systems = systems.union(Systems::MACOS);
            mac_bundle = true;
            seeds.insert("dotori".to_owned());
            seeds.extend(embedded_in(path, sources, graph));
        } else if READ_BY_RUST.contains(&path) {
            rust = true;
            systems = Systems::EVERY;
            seeds.insert("dotori".to_owned());
        } else if NOT_READ_BY_RUST
            .iter()
            .any(|folder| path.starts_with(folder))
        {
            continue;
        } else if GUARD_ONLY_FILES.contains(&path)
            || GUARD_ONLY_DIRS.iter().any(|dir| path.starts_with(dir))
        {
            let embedded = embedded_in(path, sources, graph);
            if !embedded.is_empty() {
                rust = true;
                systems = systems.union(Systems::LINUX);
                seeds.extend(embedded);
            }
        } else if path == "DESIGN.md" {
            rust = true;
            systems = systems.union(Systems::LINUX);
            seeds.insert("dotori".to_owned());
            seeds.insert("xtask".to_owned());
            seeds.extend(embedded_in(path, sources, graph));
        } else if path.ends_with(".md") {
            let embedded = embedded_in(path, sources, graph);
            if !embedded.is_empty() {
                rust = true;
                systems = systems.union(Systems::LINUX);
                seeds.extend(embedded);
            }
        } else if let Some(pkg) = graph.package_of(path) {
            rust = true;
            seeds.insert(pkg.to_owned());
            if XTASK_FONT_INPUTS
                .iter()
                .any(|input| path == *input || path.starts_with(input))
            {
                seeds.insert("xtask".to_owned());
            }
            if is_mac_bundle_input(path) {
                mac_bundle = true;
            }
            if sources.contains_key(path) {
                let target = platform.systems_for(path).unwrap_or(Systems::LINUX);
                systems = systems.union(target);
            } else {
                systems = Systems::EVERY;
            }
        } else {
            rust = true;
            systems = Systems::EVERY;
            workspace_wide = true;
            mac_bundle = true;
        }
    }

    if !rust {
        return CheckScope::guards_only();
    }
    if main_branch {
        return CheckScope::full_workspace();
    }

    let packages = if workspace_wide {
        Packages::Workspace
    } else {
        let affected = graph.affected(&seeds);
        if affected.is_empty()
            || (!graph.dir_to_pkg.is_empty() && affected.len() >= graph.dir_to_pkg.len())
        {
            Packages::Workspace
        } else {
            Packages::Selected(affected)
        }
    };

    let has_dotori = packages.includes("dotori");
    let has_mcp = packages.includes("dotori-mcp");
    let full = systems.is_every() && matches!(packages, Packages::Workspace) && mac_bundle;

    CheckScope {
        rust: true,
        systems,
        packages,
        full,
        window: has_dotori,
        server: systems.linux && has_dotori,
        mac_bundle: mac_bundle && systems.macos && has_dotori,
        windows_chrome: systems.windows && has_mcp,
    }
}

fn is_mac_bundle_input(path: &str) -> bool {
    MAC_BUNDLE_FILES.contains(&path)
        || MAC_BUNDLE_PREFIXES
            .iter()
            .any(|prefix| path.starts_with(prefix))
}

fn embedded_in(
    path: &str,
    sources: &BTreeMap<String, String>,
    graph: &WorkspaceGraph,
) -> BTreeSet<String> {
    let mut pkgs = BTreeSet::new();
    for (source, text) in sources {
        let folder = source.rsplit_once('/').map_or("", |(folder, _)| folder);
        let embeds = ["include_str!(", "include_bytes!("]
            .iter()
            .any(|macro_call| {
                text.split(macro_call)
                    .skip(1)
                    .filter_map(|after| after.split('"').nth(1))
                    .any(|named| beside(folder, named) == path)
            });
        if embeds && let Some(pkg) = graph.package_of(source) {
            pkgs.insert(pkg.to_owned());
        }
    }
    pkgs
}

fn beside(folder: &str, named: &str) -> String {
    let mut parts: Vec<&str> = if folder.is_empty() {
        Vec::new()
    } else {
        folder.split('/').collect()
    };
    for part in named.split('/') {
        if part == ".." {
            parts.pop();
        } else if part != "." {
            parts.push(part);
        }
    }
    parts.join("/")
}

fn names_a_platform(text: &str) -> bool {
    if text.contains(BUILD_SCRIPT_CONDITION) {
        return true;
    }
    let mut rest = text;
    while let Some(at) = rest.find("cfg") {
        let after = &rest[at + 3..];
        let condition = after
            .strip_prefix("_attr")
            .unwrap_or(after)
            .trim_start_matches('!')
            .trim_start();
        if let Some(inside) = enclosed(condition, '(', ')')
            && has_platform_word(inside)
        {
            return true;
        }
        rest = after;
    }
    false
}

fn attribute_systems(attribute: &str) -> Option<Systems> {
    if !names_a_platform(attribute) {
        return None;
    }
    let trimmed = attribute.trim();
    let inner = trimmed
        .strip_prefix("cfg")
        .and_then(|rest| enclosed(rest.trim_start(), '(', ')'))
        .map(str::trim)?;

    let compact: String = inner.chars().filter(|ch| !ch.is_whitespace()).collect();
    let matched = match compact.as_str() {
        "target_os=\"linux\"" => Systems::LINUX,
        "target_os=\"macos\"" => Systems::MACOS,
        "target_os=\"windows\"" | "windows" => Systems::WINDOWS,
        "unix" | "target_family=\"unix\"" => Systems::UNIX,
        _ => Systems::EVERY,
    };
    Some(matched)
}

fn has_platform_word(condition: &str) -> bool {
    condition
        .split(|letter: char| !(letter.is_alphanumeric() || letter == '_'))
        .any(|word| PLATFORM_WORDS.contains(&word))
}

fn enclosed(text: &str, open: char, close: char) -> Option<&str> {
    let inner = text.strip_prefix(open)?;
    let mut depth = 1_usize;
    for (at, letter) in inner.char_indices() {
        if letter == open {
            depth += 1;
        } else if letter == close {
            depth -= 1;
            if depth == 0 {
                return Some(&inner[..at]);
            }
        }
    }
    None
}

#[derive(Debug, PartialEq, Eq)]
struct Module {
    name: String,
    path: Option<String>,
    systems: Systems,
}

fn attributed(text: &str) -> Vec<Module> {
    let mut modules = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("#[") {
        rest = &rest[at..];
        let run = rest;
        let mut gated: Option<Systems> = None;
        let mut path = None;
        loop {
            let trimmed = rest.trim_start();
            if let Some(comment) = trimmed.strip_prefix("//") {
                rest = comment.split_once('\n').map_or("", |(_, next)| next);
            } else if let Some(attribute) = trimmed
                .strip_prefix('#')
                .and_then(|bracket| enclosed(bracket, '[', ']'))
            {
                if let Some(sys) = attribute_systems(attribute) {
                    gated = Some(gated.map_or(sys, |cur| cur.union(sys)));
                }
                if let Some(file) = attribute
                    .trim_start()
                    .strip_prefix("path")
                    .and_then(|value| value.split('"').nth(1))
                {
                    path = Some(file.to_owned());
                }
                rest = &trimmed[attribute.len() + 3..];
            } else {
                rest = trimmed;
                break;
            }
        }
        if std::ptr::eq(rest, run) {
            rest = &rest[2..];
        }
        let Some(systems) = gated else {
            continue;
        };
        let item = rest.strip_prefix("pub").map_or(rest, |visible| {
            let visible = visible.trim_start();
            enclosed(visible, '(', ')')
                .map_or(visible, |scope| &visible[scope.len() + 2..])
                .trim_start()
        });
        let Some(declared) = item.strip_prefix("mod ") else {
            continue;
        };
        let name: String = declared
            .trim_start()
            .chars()
            .take_while(|letter| letter.is_alphanumeric() || *letter == '_')
            .collect();
        if declared.trim_start()[name.len()..]
            .trim_start()
            .starts_with(';')
        {
            modules.push(Module {
                name,
                path,
                systems,
            });
        }
    }
    modules
}

fn sources(
    folder: &Path,
    root: &Path,
    found: &mut BTreeMap<String, String>,
) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            sources(&path, root, found)?;
        } else if path.extension().is_some_and(|extension| extension == "rs")
            && let Ok(relative) = path.strip_prefix(root)
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            let relative = relative.to_string_lossy().replace('\\', "/");
            found.insert(relative, text);
        }
    }
    Ok(())
}

/// Runs `xtask systems [--main]`, reading changed paths from stdin and printing `$GITHUB_OUTPUT` lines.
pub fn run(workspace_root: &Path, main_branch: bool) -> Result<Vec<String>, Box<dyn Error>> {
    let mut listing = String::new();
    std::io::stdin().read_to_string(&mut listing)?;
    let changed: Vec<&str> = listing
        .lines()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .collect();
    let mut found = BTreeMap::new();
    sources(&workspace_root.join("crates"), workspace_root, &mut found)?;
    let graph = WorkspaceGraph::load(workspace_root)?;
    let decided = scope(&changed, &found, &graph, main_branch);
    print!("{}", decided.format_outputs(&graph));
    Ok(Vec::new())
}

#[cfg(test)]
#[path = "systems.test.rs"]
mod tests;
