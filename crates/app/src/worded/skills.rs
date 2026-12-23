//! The skills page in words.

use std::path::Path;

use dotori_link::window::Hinted;
use dotori_link::window::SkillFile;
use dotori_link::window::SkillList;
use dotori_link::window::SkillPage;
use dotori_link::window::SkillRow;
use dotori_mcp::skills;
use dotori_mcp::skills::Refusal;

use crate::accounts;
use crate::words::words;

/// The skills page worded for a window on another device, with why the owner's last change did
/// not take, if it did not.
pub(crate) fn listed(folder: &Path, failed: Option<String>) -> SkillList {
    let said = &words().skills;
    let listing = skills::list(folder);
    SkillList {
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

/// Why the skill was not removed, as the skills page says it.
pub(crate) fn not_removed(refusal: &Refusal) -> String {
    (words().skills.remove_failed)(refusal.trouble).to_owned()
}
