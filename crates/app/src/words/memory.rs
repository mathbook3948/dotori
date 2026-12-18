use crate::window::identity;

/// Strings of the memory page: what dotori remembers and the words it heard.
#[derive(Debug)]
pub(crate) struct Memory {
    /// The name of the page.
    pub(crate) title: &'static str,
    /// What the memory part holds, naming the assistant.
    pub(crate) about: fn() -> String,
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
    /// The names of the memory table's columns: the fact, and the day dotori learned it.
    pub(crate) fact_column: &'static str,
    pub(crate) learned_column: &'static str,
    /// The tooltips of the buttons that show the memory as a list or as a map.
    pub(crate) as_list: &'static str,
    pub(crate) as_map: &'static str,
    /// The owner, in the middle of the map.
    pub(crate) me: &'static str,
    /// Where the owner's PCs meet on the map.
    pub(crate) pcs: &'static str,
    /// The tooltips of the map's zoom buttons.
    pub(crate) zoom_in: &'static str,
    pub(crate) zoom_out: &'static str,
    pub(crate) fit: &'static str,
    /// The tooltip of the button that closes a fact on the map.
    pub(crate) close_fact: &'static str,
}

pub(crate) const KOREAN: Memory = Memory {
    title: "기억",
    about: || String::from("대화에서 알게 된 것들을 모아 뒀어요"),
    search: "기억 검색",
    empty: "아직 기억이 없어요",
    empty_hint: "대화하면서 알게 된 것을 여기에 모아 둘게요",
    no_match: "찾는 기억이 없어요",
    failed: "기억을 읽지 못했어요",
    loading: "불러오는 중이에요",
    previous: "옛 기억",
    next: "새 기억",
    absorbed: "합친 기억",
    split: "나누기",
    undo_change: "되돌리기",
    last_day: "마지막 날",
    alias: "다른 이름",
    groups: "그룹",
    leave_group: "빼기",
    members: "구성원",
    erase_title: "이 기억을 지울까요?",
    erase: "지우기",
    fact_column: "기억",
    learned_column: "알게 된 날",
    as_list: "목록으로 보기",
    as_map: "그래프로 보기",
    me: "나",
    pcs: "PC",
    zoom_in: "확대",
    zoom_out: "축소",
    fit: "한눈에 보기",
    close_fact: "닫기",
    overview: |records, facts| {
        if records == 0 {
            String::from("아직 읽은 기록이 없어요")
        } else if facts == 0 {
            format!("기록 {}개를 읽었지만 아직 기억은 없어요", count(records))
        } else {
            format!(
                "기록 {}개에서 기억 {}개를 간직하고 있어요",
                count(records),
                count(facts)
            )
        }
    },
};

pub(crate) const ENGLISH: Memory = Memory {
    title: "Memory",
    about: || format!("What {} learned from your conversations.", identity::name()),
    search: "Search memory",
    empty: "Nothing remembered yet",
    empty_hint: "What I learn as we talk will gather here.",
    no_match: "No memory matches.",
    failed: "Memory could not be read.",
    loading: "Loading.",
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
    erase_title: "Erase this memory?",
    erase: "Erase",
    fact_column: "Memory",
    learned_column: "Learned",
    as_list: "Show as a list",
    as_map: "Show as a graph",
    me: "Me",
    pcs: "PCs",
    zoom_in: "Zoom in",
    zoom_out: "Zoom out",
    fit: "Fit to view",
    close_fact: "Close",
    overview: |records, facts| {
        if records == 0 {
            String::from("Nothing is read yet.")
        } else if facts == 0 {
            format!(
                "{} read {} records, but keeps no memories yet.",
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
