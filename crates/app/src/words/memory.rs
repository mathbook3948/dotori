use crate::window::identity;

/// Strings of the memory part of the settings: what dotori remembers and the words it heard.
#[derive(Debug)]
pub(crate) struct Memory {
    pub(crate) title: &'static str,
    pub(crate) about: &'static str,
    pub(crate) search: &'static str,
    pub(crate) empty: &'static str,
    pub(crate) empty_hint: &'static str,
    pub(crate) no_match: &'static str,
    pub(crate) failed: &'static str,
    pub(crate) loading: &'static str,
    /// The fact this one replaced.
    pub(crate) previous: &'static str,
    /// The fact that replaced this one.
    pub(crate) next: &'static str,
    /// What the memory part says it holds, given its records and facts.
    pub(crate) overview: fn(u64, u64) -> String,
    /// The label over the entities the chosen fact is about.
    pub(crate) related: &'static str,
    pub(crate) person: &'static str,
    pub(crate) place: &'static str,
    pub(crate) thing: &'static str,
    pub(crate) about_label: &'static str,
    pub(crate) mentioned_label: &'static str,
    /// How many memories are about one of those entities.
    pub(crate) related_facts: fn(u64) -> String,
}

pub(crate) const KOREAN: Memory = Memory {
    title: "기억",
    about: "대화에서 알게 된 것들을 모아 뒀어요.",
    search: "기억 검색",
    empty: "아직 기억이 없어요.",
    empty_hint: "대화를 하면 여기에 쌓여요.",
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
    related: "이 사실이 가리키는 것",
    person: "사람",
    place: "장소",
    thing: "것",
    about_label: "대상",
    mentioned_label: "함께 나온",
    related_facts: |count| format!("기억 {count}개"),
};

pub(crate) const ENGLISH: Memory = Memory {
    title: "Memory",
    about: "What Dotori learned from your conversations.",
    search: "Search memory",
    empty: "Nothing is remembered yet.",
    empty_hint: "Talk to Dotori and it will gather here.",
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
    related: "What this fact points to",
    person: "Person",
    place: "Place",
    thing: "Thing",
    about_label: "Subject",
    mentioned_label: "Also named",
    related_facts: |count| {
        format!(
            "{} {}",
            count,
            if count == 1 { "memory" } else { "memories" }
        )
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
