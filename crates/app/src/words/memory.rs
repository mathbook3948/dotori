use crate::window::identity;

/// Strings of the memory part of the settings: what dotori remembers and the words it heard.
#[derive(Debug)]
pub(crate) struct Memory {
    pub(crate) title: &'static str,
    pub(crate) about: &'static str,
    pub(crate) search: &'static str,
    /// The app channel, where the owner talks in the window, as the heard words name it.
    pub(crate) here: &'static str,
    pub(crate) recent: &'static str,
    pub(crate) results: &'static str,
    pub(crate) empty: &'static str,
    pub(crate) empty_hint: &'static str,
    pub(crate) no_match: &'static str,
    pub(crate) failed: &'static str,
    pub(crate) loading: &'static str,
    pub(crate) started: &'static str,
    pub(crate) ended_at: &'static str,
    pub(crate) source_told: &'static str,
    pub(crate) source_extracted: &'static str,
    /// The label over the words the fact was heard in.
    pub(crate) evidence: &'static str,
    pub(crate) no_evidence: &'static str,
    /// The fact this one replaced.
    pub(crate) previous: &'static str,
    /// The fact that replaced this one.
    pub(crate) next: &'static str,
    pub(crate) about_entity: &'static str,
    /// What the memory part says it holds, given its records, facts, and unread records.
    pub(crate) overview: fn(u64, u64, u64) -> String,
}

pub(crate) const KOREAN: Memory = Memory {
    title: "기억",
    about: "대화에서 뽑은 사실과 그 말이에요.",
    search: "기억 검색",
    here: "채팅",
    recent: "최근 사실",
    results: "찾은 사실",
    empty: "아직 기억이 없어요.",
    empty_hint: "대화를 하면 여기에 쌓여요.",
    no_match: "찾는 기억이 없어요.",
    failed: "기억을 읽지 못했어요.",
    loading: "불러오는 중이에요.",
    started: "시작",
    ended_at: "끝",
    source_told: "직접 말했어요",
    source_extracted: "대화에서 알게 됐어요",
    evidence: "들은 말",
    no_evidence: "들은 말이 없어요.",
    previous: "바뀐 사실",
    next: "대신한 사실",
    about_entity: "관련",
    overview: |records, facts, unread| {
        let mut said = if records == 0 {
            String::from("아직 읽은 기록이 없어요.")
        } else if facts == 0 {
            format!(
                "기록 {}개를 읽었지만 아직 기억하는 사실은 없어요.",
                count(records)
            )
        } else {
            format!(
                "기록 {}개에서 사실 {}개를 기억하고 있어요.",
                count(records),
                count(facts)
            )
        };
        if unread > 0 && records > 0 {
            said.push_str(&format!(
                " 아직 읽지 않은 기록이 {}개 있어요.",
                count(unread)
            ));
        }
        said
    },
};

pub(crate) const ENGLISH: Memory = Memory {
    title: "Memory",
    about: "Facts from the conversation, and the words they came from.",
    search: "Search memory",
    here: "Chat",
    recent: "Recent facts",
    results: "Found facts",
    empty: "Nothing is remembered yet.",
    empty_hint: "Talk to Dotori and it will gather here.",
    no_match: "No memory matches.",
    failed: "Memory could not be read.",
    loading: "Loading.",
    started: "Since",
    ended_at: "Until",
    source_told: "You said it",
    source_extracted: "Heard in conversation",
    evidence: "What I heard",
    no_evidence: "No words were heard.",
    previous: "Replaced",
    next: "Replaced by",
    about_entity: "About",
    overview: |records, facts, unread| {
        let mut said = if records == 0 {
            String::from("Nothing is read yet.")
        } else if facts == 0 {
            format!(
                "{} read {} records, but no facts yet.",
                identity::name(),
                count(records)
            )
        } else {
            let facts_word = if facts == 1 { "fact" } else { "facts" };
            let records_word = if records == 1 { "record" } else { "records" };
            format!(
                "{} remembers {} {} from {} {}.",
                identity::name(),
                count(facts),
                facts_word,
                count(records),
                records_word
            )
        };
        if unread > 0 && records > 0 {
            said.push_str(&format!(
                " {} {} {} still unread.",
                count(unread),
                if unread == 1 { "record" } else { "records" },
                if unread == 1 { "is" } else { "are" }
            ));
        }
        said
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
