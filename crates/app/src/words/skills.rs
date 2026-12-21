use dotori_mcp::skills::Trouble;

use crate::window::identity::Particle;
use crate::window::identity::called;

/// Strings of the skills page: the skills dotori kept, one skill's text and files, and the
/// modal that asks before one is removed.
#[derive(Debug)]
pub(crate) struct Skills {
    /// The name of the page.
    pub(crate) title: &'static str,
    /// What a skill is, under the title, which names the assistant.
    pub(crate) about: fn() -> String,
    /// The title of the page while there is no skill.
    pub(crate) empty: &'static str,
    /// Under that title: how to make one.
    pub(crate) empty_hint: &'static str,
    /// What the search field above the skills says while empty, and what shows when it finds none.
    pub(crate) search: &'static str,
    pub(crate) no_match: &'static str,
    /// The names of the skills table's columns: the skill and its files.
    pub(crate) skill_column: &'static str,
    pub(crate) files_column: &'static str,
    /// How many files a skill holds.
    pub(crate) files: fn(usize) -> String,
    /// The name of a skill's site, in its details.
    pub(crate) site: &'static str,
    /// What a folder that is not a skill says under its name.
    pub(crate) broken: &'static str,
    /// What a skill written from a site's pages says under its name until the owner confirms it.
    pub(crate) unconfirmed: &'static str,
    /// The names of the parts of one skill: its text and its other files.
    pub(crate) body_title: &'static str,
    pub(crate) files_title: &'static str,
    /// The names of the icon buttons of one skill.
    pub(crate) confirm: &'static str,
    pub(crate) edit: &'static str,
    pub(crate) copy: &'static str,
    pub(crate) remove: &'static str,
    /// The icon buttons that keep a changed text or let it go, and the way back to the list.
    pub(crate) save: &'static str,
    pub(crate) cancel: &'static str,
    pub(crate) back: &'static str,
    /// The title of the modal that asks before a changed text is let go, and its buttons.
    pub(crate) discard_title: &'static str,
    pub(crate) discard: &'static str,
    pub(crate) keep_editing: &'static str,
    /// The title of the modal that asks before a skill is removed, and its button.
    pub(crate) remove_title: &'static str,
    pub(crate) remove_ask: &'static str,
    /// Why a text was not saved, and why a skill was not removed, by the kind of trouble. The
    /// reason in full goes to the log, never to the window.
    pub(crate) save_failed: fn(Trouble) -> &'static str,
    pub(crate) remove_failed: fn(Trouble) -> &'static str,
}

pub(crate) const KOREAN: Skills = Skills {
    title: "스킬",
    about: || {
        format!(
            "{} 일하는 방법을 적어 둔 메모예요. 사이트를 다루다 익힌 방법은 알아서 적어 두고, 다른 스킬은 물어보고 더해요.",
            called(Particle::Subject)
        )
    },
    empty: "아직 스킬이 없어요",
    empty_hint: "채팅창에서 \"경비 보고서 올리는 법을 스킬로 만들어 줘\"처럼 부탁해 보세요",
    search: "스킬 찾기",
    no_match: "찾는 스킬이 없어요",
    skill_column: "스킬",
    files_column: "파일",
    files: |count| format!("{count}개"),
    site: "사이트",
    broken: "읽지 못했어요. 폴더 안의 파일을 고쳐 보세요.",
    unconfirmed: "확인 전",
    body_title: "본문",
    files_title: "다른 파일",
    confirm: "확인",
    edit: "본문 고치기",
    copy: "본문 복사",
    remove: "스킬 지우기",
    save: "저장",
    cancel: "취소",
    back: "스킬 목록",
    discard_title: "고친 내용을 버릴까요?",
    discard: "버리기",
    keep_editing: "계속 고치기",
    remove_title: "이 스킬을 지울까요?",
    remove_ask: "지우기",
    save_failed: |trouble| match trouble {
        Trouble::Changed => "다른 곳에서 이 스킬이 바뀌었어요. 스킬 목록에서 다시 열어 보세요.",
        Trouble::Secret => {
            "금고에 있는 비밀번호나 키가 들어 있어요. 그 값을 빼고 다시 저장해 보세요."
        }
        Trouble::Format => "스킬 형식에 맞지 않아요. 본문을 고쳐서 다시 저장해 보세요.",
        Trouble::Other => "저장하지 못했어요. 잠시 뒤에 다시 해 보세요.",
    },
    remove_failed: |trouble| match trouble {
        Trouble::Changed => "다른 곳에서 이 스킬이 바뀌었어요. 스킬 목록에서 다시 열어 보세요.",
        Trouble::Secret | Trouble::Format | Trouble::Other => {
            "지우지 못했어요. 잠시 뒤에 다시 해 보세요."
        }
    },
};

pub(crate) const ENGLISH: Skills = Skills {
    title: "Skills",
    about: || {
        String::from(
            "Notes on how I get things done. I write down what I learn on a site myself, and ask before adding any other skill.",
        )
    },
    empty: "No skills yet",
    empty_hint: "Ask in the chat, like \"Make a skill for filing expense reports\".",
    search: "Find a skill",
    no_match: "No skill matches.",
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
    unconfirmed: "Not confirmed",
    body_title: "Body",
    files_title: "Other files",
    confirm: "Confirm",
    edit: "Edit body",
    copy: "Copy body",
    remove: "Remove skill",
    save: "Save",
    cancel: "Cancel",
    back: "Skills",
    discard_title: "Discard your changes?",
    discard: "Discard",
    keep_editing: "Keep editing",
    remove_title: "Remove this skill?",
    remove_ask: "Remove",
    save_failed: |trouble| match trouble {
        Trouble::Changed => "This skill was changed elsewhere. Open it again from the skills list.",
        Trouble::Secret => {
            "The text holds a password or key from the vault. Take the value out and save again."
        }
        Trouble::Format => "The text doesn't fit the skill format. Fix the body and save again.",
        Trouble::Other => "I couldn't save it. Try again in a moment.",
    },
    remove_failed: |trouble| match trouble {
        Trouble::Changed => "This skill was changed elsewhere. Open it again from the skills list.",
        Trouble::Secret | Trouble::Format | Trouble::Other => {
            "I couldn't remove it. Try again in a moment."
        }
    },
};
