//! Which operating systems a pull request's checks run on.
//!
//! macOS runners are the scarce ones, so a pull request takes one only when a file it changes can
//! behave differently there. A Rust source under `crates/` cannot when no build condition names a
//! platform, neither inside the file nor on the `mod` line that brings it in, and it is no build
//! script. Guard rules, the
//! design tokens and the other workflows are read the same way on every system. What the Mac app
//! bundle is made of and the scripts that build and start it are not: only macOS reads them, and
//! the check there starts dotori from the bundle. So is a text
//! that a source builds in with `include_str!` under a path written out as one string, which still
//! needs the Rust checks. Every other file
//! that the Rust checks read, such as a manifest, a tool version or a fixture, counts as able to.
//! The main branch runs every system on every push, so what this lets through is seen there.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::error::Error;
use std::io::Read;
use std::path::Path;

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
const READ_BY_RUST: &str = "mobile/src/character.gen.ts";
const NOT_READ_BY_RUST: [&str; 3] = ["docs/", ".claude/", "mobile/"];
const SAME_ON_EVERY_SYSTEM: [&str; 4] = [".github/", "guards/", "guard-tests/", "DESIGN.md"];
const CHECK_WORKFLOW: &str = ".github/workflows/check.yml";
const MAC_APP: [&str; 2] = [".github/assets/Info", ".github/scripts/mac-"];
const TOO_MANY_TO_LIST: usize = 3000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reach {
    Guards,
    Linux,
    Every,
}

impl Reach {
    fn rust(self) -> bool {
        self != Self::Guards
    }

    fn systems(self) -> &'static str {
        match self {
            Self::Guards | Self::Linux => r#"["ubuntu-latest"]"#,
            Self::Every => r#"["ubuntu-latest","macos-latest","windows-latest"]"#,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Platform {
    files: BTreeSet<String>,
    folders: Vec<String>,
}

impl Platform {
    pub fn of(sources: &BTreeMap<String, String>) -> Self {
        let mut platform = Self::default();
        for (path, text) in sources {
            let items = attributed(text);
            if names_a_platform(text) || path.ends_with("/build.rs") {
                platform.files.insert(path.clone());
            }
            let (folder, stem) = match path.rsplit_once('/') {
                Some((folder, file)) => (folder, file.split('.').next().unwrap_or_default()),
                None => continue,
            };
            for module in items {
                if let Some(file) = module.path {
                    platform.files.insert(format!("{folder}/{file}"));
                    continue;
                }
                for home in [folder.to_owned(), format!("{folder}/{stem}")] {
                    platform.files.insert(format!("{home}/{}.rs", module.name));
                    platform.folders.push(format!("{home}/{}/", module.name));
                }
            }
        }
        platform
    }

    fn holds(&self, path: &str) -> bool {
        self.files.contains(path) || self.folders.iter().any(|folder| path.starts_with(folder))
    }
}

pub fn reach(changed: &[&str], sources: &BTreeMap<String, String>) -> Reach {
    if changed.is_empty() || changed.len() >= TOO_MANY_TO_LIST {
        return Reach::Every;
    }
    let platform = Platform::of(sources);
    changed
        .iter()
        .map(|path| {
            if *path == CHECK_WORKFLOW || MAC_APP.iter().any(|mac| path.starts_with(mac)) {
                Reach::Every
            } else if SAME_ON_EVERY_SYSTEM
                .iter()
                .any(|same| path.starts_with(same))
            {
                Reach::Linux
            } else if *path == READ_BY_RUST {
                Reach::Every
            } else if NOT_READ_BY_RUST
                .iter()
                .any(|folder| path.starts_with(folder))
            {
                Reach::Guards
            } else if path.ends_with(".md") {
                if built_in(path, sources) {
                    Reach::Linux
                } else {
                    Reach::Guards
                }
            } else if sources.contains_key(*path) && !platform.holds(path) {
                Reach::Linux
            } else {
                Reach::Every
            }
        })
        .max()
        .unwrap_or(Reach::Every)
}

fn built_in(path: &str, sources: &BTreeMap<String, String>) -> bool {
    sources.iter().any(|(source, text)| {
        let folder = source.rsplit_once('/').map_or("", |(folder, _)| folder);
        text.split("include_str!(")
            .skip(1)
            .filter_map(|after| after.split('"').nth(1))
            .any(|named| beside(folder, named) == path)
    })
}

fn beside(folder: &str, named: &str) -> String {
    let mut parts: Vec<&str> = folder.split('/').collect();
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
}

fn attributed(text: &str) -> Vec<Module> {
    let mut modules = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("#[") {
        rest = &rest[at..];
        let run = rest;
        let mut gated = false;
        let mut path = None;
        loop {
            let trimmed = rest.trim_start();
            if let Some(comment) = trimmed.strip_prefix("//") {
                rest = comment.split_once('\n').map_or("", |(_, next)| next);
            } else if let Some(attribute) = trimmed
                .strip_prefix('#')
                .and_then(|bracket| enclosed(bracket, '[', ']'))
            {
                gated |= names_a_platform(attribute);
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
        if !gated {
            continue;
        }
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
            modules.push(Module { name, path });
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

pub fn run(workspace_root: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let mut listing = String::new();
    std::io::stdin().read_to_string(&mut listing)?;
    let changed: Vec<&str> = listing
        .lines()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .collect();
    let mut found = BTreeMap::new();
    sources(&workspace_root.join("crates"), workspace_root, &mut found)?;
    let reach = reach(&changed, &found);
    println!("rust={}", reach.rust());
    println!("systems={}", reach.systems());
    Ok(Vec::new())
}

#[cfg(test)]
#[path = "systems.test.rs"]
mod tests;
