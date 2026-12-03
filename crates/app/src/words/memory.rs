use crate::window::identity;

/// Strings of the memory part of the settings: what dotori remembers and the words it heard.
#[derive(Debug)]
pub(crate) struct Memory {
    pub(crate) title: &'static str,
    /// What the memory part holds, naming the assistant.
    pub(crate) about: fn() -> String,
    pub(crate) search: &'static str,
    pub(crate) empty: &'static str,
    /// Where memories come from, naming the assistant.
    pub(crate) empty_hint: fn() -> String,
    pub(crate) no_match: &'static str,
    pub(crate) failed: &'static str,
    pub(crate) loading: &'static str,
    /// The fact this one replaced.
    pub(crate) previous: &'static str,
    /// The fact that replaced this one.
    pub(crate) next: &'static str,
    /// What the memory part says it holds, given its records and facts.
    pub(crate) overview: fn(u64, u64) -> String,
}

pub(crate) const KOREAN: Memory = Memory {
    title: "기억",
    about: || String::from("대화에서 알게 된 것들을 모아 뒀어요."),
    search: "기억 검색",
    empty: "아직 기억이 없어요.",
    empty_hint: || String::from("대화를 하면 여기에 쌓여요."),
    no_match: "찾는 기억이 없어요.",
    failed: "기억을 읽지 못했어요.",
    loading: "불러오는 중이에요.",
    previous: "바뀐 사실",
    next: "대신한 사실",
    overview: |records, facts| {
        if records == 0 {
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
        }
    },
};

pub(crate) const ENGLISH: Memory = Memory {
    title: "Memory",
    about: || format!("What {} learned from your conversations.", identity::name()),
    search: "Search memory",
    empty: "Nothing is remembered yet.",
    empty_hint: || format!("Talk to {} and it will gather here.", identity::name()),
    no_match: "No memory matches.",
    failed: "Memory could not be read.",
    loading: "Loading.",
    previous: "Replaced",
    next: "Replaced by",
    overview: |records, facts| {
        if records == 0 {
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
