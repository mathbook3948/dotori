/// Strings of the skills page: the skills dotori kept, one skill's text and files, and the
/// modal that asks before one is removed.
#[derive(Debug)]
pub(crate) struct Skills {
    /// The name of the page.
    pub(crate) title: &'static str,
    /// The title of the page while there is no skill.
    pub(crate) empty: &'static str,
    /// The names of the skills table's columns: the skill and its files.
    pub(crate) skill_column: &'static str,
    pub(crate) files_column: &'static str,
    /// How many files a skill holds.
    pub(crate) files: fn(usize) -> String,
    /// The name of a skill's site, in its details.
    pub(crate) site: &'static str,
    /// What a folder that is not a skill says under its name.
    pub(crate) broken: &'static str,
    /// The names of the parts of one skill: its text and its other files.
    pub(crate) body_title: &'static str,
    pub(crate) files_title: &'static str,
    /// The names of the icon buttons of one skill.
    pub(crate) edit: &'static str,
    pub(crate) copy: &'static str,
    pub(crate) remove: &'static str,
    /// The buttons that keep a changed text or let it go.
    pub(crate) save: &'static str,
    pub(crate) back: &'static str,
    /// The title of the modal that asks before a skill is removed, and its button.
    pub(crate) remove_title: &'static str,
    pub(crate) remove_ask: &'static str,
    /// Why a text was not saved, and why a skill was not removed, from the reason.
    pub(crate) save_failed: fn(&str) -> String,
    pub(crate) remove_failed: fn(&str) -> String,
}

pub(crate) const KOREAN: Skills = Skills {
    title: "스킬",
    empty: "아직 스킬이 없어요",
    skill_column: "스킬",
    files_column: "파일",
    files: |count| format!("{count}개"),
    site: "사이트",
    broken: "읽지 못했어요. 폴더 안의 파일을 고쳐 보세요.",
    body_title: "본문",
    files_title: "다른 파일",
    edit: "본문 고치기",
    copy: "본문 복사",
    remove: "스킬 지우기",
    save: "저장",
    back: "스킬 목록",
    remove_title: "이 스킬을 지울까요?",
    remove_ask: "지우기",
    save_failed: |reason| format!("저장하지 못했어요. {reason}"),
    remove_failed: |reason| format!("지우지 못했어요. {reason}"),
};

pub(crate) const ENGLISH: Skills = Skills {
    title: "Skills",
    empty: "No skills yet",
    skill_column: "Skill",
    files_column: "Files",
    files: |count| {
        if count == 1 {
            String::from("1 file")
        } else {
            format!("{count} files")
        }
    },
    site: "Site",
    broken: "I couldn't read it. Try fixing the files in the folder.",
    body_title: "Body",
    files_title: "Other files",
    edit: "Edit body",
    copy: "Copy body",
    remove: "Remove skill",
    save: "Save",
    back: "Skills",
    remove_title: "Remove this skill?",
    remove_ask: "Remove",
    save_failed: |reason| format!("Could not save. {reason}"),
    remove_failed: |reason| format!("Could not remove. {reason}"),
};
