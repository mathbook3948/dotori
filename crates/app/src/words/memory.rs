use crate::identity;

/// Strings of the memory page: what dotori remembers and the words it heard.
#[derive(Debug)]
pub(crate) struct Memory {
    /// The name of the page.
    pub(crate) title: &'static str,
    pub(crate) search: &'static str,
    /// The title of the part while it remembers nothing.
    pub(crate) empty: &'static str,
    /// Under that title: where memories will come from.
    pub(crate) empty_hint: &'static str,
    pub(crate) no_match: &'static str,
    pub(crate) failed: &'static str,
    pub(crate) loading: &'static str,
    /// The fact this one replaced.
    pub(crate) previous: &'static str,
    /// The fact that replaced this one.
    pub(crate) next: &'static str,
    /// A fact that said the same and was taken into this one.
    pub(crate) absorbed: &'static str,
    /// The tooltip of the button that takes such a fact or name back out.
    pub(crate) split: &'static str,
    /// The tooltip of the button that brings back a fact tidying ended: one a newer one changed,
    /// or one whose last day passed.
    pub(crate) undo_change: &'static str,
    /// The last day a fact held, once it passed.
    pub(crate) last_day: &'static str,
    /// Another name of a person, place or thing that was taken into it.
    pub(crate) alias: &'static str,
    /// The groups a person, place or thing is in, such as the owner's family.
    pub(crate) groups: &'static str,
    /// The tooltip of the button that takes it out of one.
    pub(crate) leave_group: &'static str,
    /// The people, places and things in a group.
    pub(crate) members: &'static str,
    /// The title of the modal that asks before the screen erases a fact.
    pub(crate) erase_title: &'static str,
    /// The button of that modal that erases for good.
    pub(crate) erase: &'static str,
    /// What the memory part says it holds, given its records and facts.
    pub(crate) overview: fn(u64, u64) -> String,
    /// The page of the newest facts.
    pub(crate) recent: &'static str,
    /// The names of the parts of the owner's life.
    pub(crate) work: &'static str,
    pub(crate) projects: &'static str,
    pub(crate) people: &'static str,
    pub(crate) life: &'static str,
    pub(crate) money: &'static str,
    pub(crate) devices: &'static str,
    /// What is in none of those parts, and the facts of a part that share no heading.
    pub(crate) other: &'static str,
    /// How many facts dotori learned on a day, given the day's name.
    pub(crate) learned_on: fn(&str, usize) -> String,
}

pub(crate) const KOREAN: Memory = Memory {
    title: "기억",
    search: "기억 검색",
    empty: "아직 기억이 없어요",
    empty_hint: "대화하면서 알게 된 내용을 여기에 모아 둘게요",
    no_match: "일치하는 기억이 없어요",
    failed: "기억을 불러오지 못했어요",
    loading: "불러오고 있어요",
    previous: "이전 기억",
    next: "새 기억",
    absorbed: "합친 기억",
    split: "분리",
    undo_change: "되돌리기",
    last_day: "마지막 날",
    alias: "다른 이름",
    groups: "그룹",
    leave_group: "제거",
    members: "구성원",
    erase_title: "이 기억을 삭제할까요?",
    erase: "삭제",
    recent: "최근",
    work: "일",
    projects: "프로젝트",
    people: "사람",
    life: "생활",
    money: "돈",
    devices: "기기와 계정",
    other: "그 밖",
    learned_on: |day, facts| format!("{day} {facts}개"),
    overview: |records, facts| {
        if records == 0 {
            String::from("아직 읽은 기록이 없어요")
        } else if facts == 0 {
            format!("기록 {}개를 읽었지만 아직 기억은 없어요", count(records))
        } else {
            format!(
                "기록 {}개에서 알게 된 기억 {}개를 보관하고 있어요",
                count(records),
                count(facts)
            )
        }
    },
};

pub(crate) const ENGLISH: Memory = Memory {
    title: "Memory",
    search: "Search memory",
    empty: "Nothing remembered yet",
    empty_hint: "What I learn from our chats gathers here.",
    no_match: "No matches",
    failed: "Couldn't load memory.",
    loading: "Loading…",
    previous: "Replaced",
    next: "Replaced by",
    absorbed: "Merged",
    split: "Split",
    undo_change: "Undo",
    last_day: "Last day",
    alias: "Also called",
    groups: "Groups",
    leave_group: "Remove",
    members: "Members",
    erase_title: "Delete this memory?",
    erase: "Delete",
    recent: "Recent",
    work: "Work",
    projects: "Projects",
    people: "People",
    life: "Life",
    money: "Money",
    devices: "Devices",
    other: "Other",
    learned_on: |day, facts| format!("{day} {facts}"),
    overview: |records, facts| {
        if records == 0 {
            String::from("No records read yet.")
        } else if facts == 0 {
            format!(
                "{} read {} records, but has no memories yet.",
                identity::name(),
                count(records)
            )
        } else {
            let memory_word = if facts == 1 { "memory" } else { "memories" };
            let records_word = if records == 1 { "record" } else { "records" };
            format!(
                "{} keeps {} {} from {} {}.",
                identity::name(),
                count(facts),
                memory_word,
                count(records),
                records_word
            )
        }
    },
};

fn count(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}
