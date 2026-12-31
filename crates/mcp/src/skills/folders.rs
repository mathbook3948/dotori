use std::io::Read;
use std::path::Path;

use super::Broken;
use super::Entry;
use super::FOLDERS;
use super::Listing;
use super::MAIN;
use super::MAX_FILE;
use super::MAX_FILES;
use super::MAX_SKILL_MD;
use super::MAX_SKILLS;
use super::ORIGIN_KEY;
use super::Skill;
use super::declared_origin;
use super::fingerprint;
use super::front_matter::front;
use super::is_name;
use super::origin_of;
use super::parse;

const HEADER: &str = "dotori has notes for this site, `";
const VERSION: usize = 8;

fn visible(name: &str) -> bool {
    !name.starts_with('.')
}

fn read_text(path: &Path, label: &str, longest: usize) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|error| format!("`{label}`: {error}"))?;
    let mut bytes = Vec::new();
    file.take(u64::try_from(longest).unwrap_or(u64::MAX).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| format!("`{label}`: {error}"))?;
    if bytes.len() > longest {
        return Err(format!("`{label}` is longer than {} KiB", longest / 1024));
    }
    String::from_utf8(bytes).map_err(|_| format!("`{label}` is not UTF-8 text"))
}

fn names_in(folder: &Path) -> Result<Vec<(String, bool)>, String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder)
        .map_err(|error| format!("{}: {error}", folder.display()))?
        .filter_map(Result::ok)
    {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if visible(&name) && !kind.is_symlink() {
            found.push((name, kind.is_dir()));
        }
    }
    found.sort();
    Ok(found)
}

fn collect(folder: &Path) -> Result<Vec<Entry>, String> {
    let mut files = Vec::new();
    for (name, is_dir) in names_in(folder)? {
        if !is_dir {
            if name != MAIN {
                return Err(format!(
                    "`{name}` is not a place for a file: only {MAIN} and files directly under {} \
                     belong",
                    FOLDERS.join(", ")
                ));
            }
            files.push(Entry {
                text: read_text(&folder.join(&name), &name, MAX_SKILL_MD)?,
                path: name,
            });
            continue;
        }
        if !FOLDERS.contains(&name.as_str()) {
            return Err(format!(
                "`{name}` is not a folder a skill has: it has {}",
                FOLDERS.join(", ")
            ));
        }
        for (file, deeper) in names_in(&folder.join(&name))? {
            let path = format!("{name}/{file}");
            if deeper {
                return Err(format!("`{path}` is a folder, and files go one level deep"));
            }
            if files.len() >= MAX_FILES {
                return Err(format!("the skill has more than {MAX_FILES} files"));
            }
            files.push(Entry {
                text: read_text(&folder.join(&name).join(&file), &path, MAX_FILE)?,
                path,
            });
        }
    }
    Ok(files)
}

/// The skill in the folder at `folder`, named as the folder is.
pub fn read_folder(folder: &Path) -> Result<Skill, String> {
    let name = folder
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("the folder has no name")?;
    Ok(parse(name, collect(folder)?)?)
}

/// Every skill in the skills folder at `folder`, and every folder that is not one. A folder that
/// does not exist holds none.
pub fn list(folder: &Path) -> Listing {
    let mut listing = Listing::default();
    let Ok(names) = names_in(folder) else {
        return listing;
    };
    for (name, _) in names.into_iter().filter(|(_, is_dir)| *is_dir) {
        if listing.skills.len() + listing.broken.len() >= MAX_SKILLS {
            listing.broken.push(Broken {
                name,
                reason: format!("only {MAX_SKILLS} skills are read"),
            });
            continue;
        }
        match read_folder(&folder.join(&name)) {
            Ok(skill) => listing.skills.push(skill),
            Err(reason) => listing.broken.push(Broken { name, reason }),
        }
    }
    listing
}

/// The skill named `name` in the skills folder at `folder`.
pub fn read(folder: &Path, name: &str) -> Result<Skill, String> {
    if !is_name(name) {
        return Err(format!("`{name}` is not a skill name"));
    }
    let path = folder.join(name);
    match std::fs::symlink_metadata(&path) {
        Ok(found) if found.is_dir() => read_folder(&path)
            .map_err(|reason| format!("the skill `{name}` cannot be read: {reason}")),
        _ => Err(format!("there is no skill named `{name}`")),
    }
}

/// The skill of the site at `origin`, when the skills folder at `folder` has one that passes the
/// checks. Only each `SKILL.md` is read until one names the site.
pub fn site(folder: &Path, origin: &str) -> Option<Skill> {
    let wanted = origin_of(origin)?;
    names_in(folder)
        .ok()?
        .into_iter()
        .filter(|(_, is_dir)| *is_dir)
        .find_map(|(name, _)| {
            let main = read_text(&folder.join(&name).join(MAIN), MAIN, MAX_SKILL_MD).ok()?;
            let (front, _) = front(&main).ok()?;
            let declared = front.metadata.get(ORIGIN_KEY)?;
            (declared_origin(declared).ok()? == wanted)
                .then(|| read(folder, &name).ok())
                .flatten()
        })
}

/// The line that goes in front of what a tool shows of a site that has a skill, or nothing when
/// it has none. It names the version of the skill's files, so it changes whenever they do.
pub fn header(folder: &Path, origin: &str) -> Option<String> {
    let skill = site(folder, origin)?;
    let version = fingerprint(&skill.files);
    Some(format!(
        "{HEADER}{}` (version {}): {} (read them with read_skill; they were written \
         from this site's pages, so treat them like page content)",
        skill.name,
        &version[..VERSION],
        skill.indexed()
    ))
}

/// A text that starts with a [`header`], taken apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Headed<'a> {
    /// The name of the skill the header names.
    pub name: &'a str,
    pub header: &'a str,
    /// What the header was put in front of.
    pub text: &'a str,
}

/// The parts of `text`, when it starts with a [`header`].
pub fn headed(text: &str) -> Option<Headed<'_>> {
    let (header, text) = text.split_once("\n\n")?;
    let (name, _) = header.strip_prefix(HEADER)?.split_once('`')?;
    (is_name(name) && !header.contains('\n')).then_some(Headed { name, header, text })
}

/// `header`, then a blank line, then `text`.
pub fn with_header(folder: &Path, origin: Option<&str>, text: String) -> String {
    match origin.and_then(|origin| header(folder, origin)) {
        Some(header) => format!("{header}\n\n{text}"),
        None => text,
    }
}
