//! The skills page in words.

use std::collections::BTreeMap;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dotori_core::clock::now_ms;
use dotori_link::window::Hinted;
use dotori_link::window::SiteIcon;
use dotori_link::window::SkillFile;
use dotori_link::window::SkillList;
use dotori_link::window::SkillPage;
use dotori_link::window::SkillRow;
use dotori_mcp::skills;
use dotori_mcp::skills::Entry;
use dotori_mcp::skills::Listing;
use dotori_mcp::skills::Refusal;
use dotori_mcp::skills::Skill;
use dotori_mcp::skills::Trouble;

use crate::accounts;
use crate::site_icons;
use crate::site_icons::Kept;
use crate::site_icons::Source;
use crate::skill_secrets;
use crate::skills::Skills;
use crate::vault::Vault;
use crate::words::words;

/// The skills page worded for a window on another device, with why the owner's last change did
/// not take, if it did not.
pub(crate) fn listed(folder: &Path, failed: Option<String>) -> SkillList {
    let said = &words().skills;
    let listing = skills::list(folder);
    SkillList {
        about: (said.about)(),
        skills: listing
            .skills
            .iter()
            .map(|skill| SkillRow {
                name: skill.name.clone(),
                summary: skill.summary(),
                files: skill.files.len(),
                site: skill.origin.as_deref().map(accounts::host),
            })
            .collect(),
        broken: listing
            .broken
            .iter()
            .map(|broken| Hinted {
                title: broken.name.clone(),
                hint: String::from(said.broken),
            })
            .collect(),
        empty: Hinted {
            title: String::from(said.empty),
            hint: String::from(said.empty_hint),
        },
        failed,
    }
}

/// The origins the skills of `listing` are bound to, each once.
pub(crate) fn origins(listing: &Listing) -> Vec<String> {
    let mut origins: Vec<String> = listing
        .skills
        .iter()
        .filter_map(|skill| skill.origin.clone())
        .collect();
    origins.sort();
    origins.dedup();
    origins
}

/// The icon of each site the skills page names, as `icons` keeps it now, for a window on another
/// device. A site whose icon is still to be asked for says so, and one that gave none has no
/// picture.
pub(crate) fn icons(folder: &Path, icons: &Path) -> Vec<SiteIcon> {
    icons_for(origins(&skills::list(folder)), icons)
}

/// The icon of each site in `origins`, keyed by host, as `icons` keeps it now.
pub(crate) fn icons_for(origins: impl IntoIterator<Item = String>, icons: &Path) -> Vec<SiteIcon> {
    let mut sites: BTreeMap<String, SiteIcon> = BTreeMap::new();
    for origin in origins {
        let site = accounts::host(&origin);
        let (picture, reading) = match site_icons::kept(icons, &Source::Site(origin)) {
            Kept::Icon(path) => (std::fs::read(path).ok(), false),
            Kept::Nothing => (None, false),
            Kept::Due => (None, true),
        };
        let icon = sites.entry(site.clone()).or_insert(SiteIcon {
            site,
            picture: None,
            reading: false,
        });
        if icon.picture.is_none() {
            icon.picture = picture.map(|png| STANDARD.encode(png));
            icon.reading = icon.picture.is_none() && (icon.reading || reading);
        }
    }
    sites.into_values().collect()
}

/// The skill `name` opened for a window on another device, or `None` when there is none by that
/// name.
pub(crate) fn shown(folder: &Path, name: &str) -> Option<SkillPage> {
    let skill = skills::list(folder)
        .skills
        .into_iter()
        .find(|skill| skill.name == name)?;
    Some(SkillPage {
        base: skills::fingerprint(&skill.files),
        files: skill
            .files
            .iter()
            .filter(|entry| entry.path != skills::MAIN)
            .map(|entry| SkillFile {
                path: entry.path.clone(),
                text: entry.text.clone(),
            })
            .collect(),
        name: skill.name,
        description: skill.description,
        site: skill.origin.as_deref().map(accounts::host),
        confirmed: true,
        body: skill.body,
    })
}

/// Gives the skill `name`, whose files are `files`, the instructions `body`, if the store still
/// keeps the one `base` is the fingerprint of.
pub(crate) fn edited(
    store: &Skills,
    vault: &Vault,
    name: &str,
    base: &str,
    description: &str,
    mut files: Vec<Entry>,
    body: &str,
) -> Result<Skill, Refusal> {
    let format = |why: String| Refusal::new(Trouble::Format, why);
    let main = files
        .iter_mut()
        .find(|entry| entry.path == skills::MAIN)
        .ok_or_else(|| format(format!("there is no {}", skills::MAIN)))?;
    main.text = skills::rewritten(&main.text, description, body).map_err(format)?;
    let skill = skills::parse(name, files)?;
    skill_secrets::check(vault, &skill.files)?;
    store.keep(&skill, Some(base), now_ms())?;
    Ok(skill)
}

/// Gives the skill `name` the instructions `body`, as a window on another device asks, or says
/// why that did not take.
pub(crate) fn change(
    store: &Skills,
    vault: &Vault,
    name: &str,
    base: &str,
    body: &str,
) -> Result<(), String> {
    let said = |trouble| (words().skills.save_failed)(trouble).to_owned();
    let skill = skills::list(store.folder())
        .skills
        .into_iter()
        .find(|skill| skill.name == name)
        .ok_or_else(|| said(Trouble::Changed))?;
    edited(
        store,
        vault,
        name,
        base,
        &skill.description,
        skill.files,
        body,
    )
    .map(|_| ())
    .map_err(|refusal| {
        eprintln!("dotori: a skill was not saved: {refusal}");
        said(refusal.trouble)
    })
}

/// Why the skill was not removed, as the skills page says it.
pub(crate) fn not_removed(refusal: &Refusal) -> String {
    (words().skills.remove_failed)(refusal.trouble).to_owned()
}

#[cfg(test)]
#[path = "skills.test.rs"]
mod tests;
