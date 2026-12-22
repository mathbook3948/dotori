use jiff::civil::Date;

/// Strings of the usage section: how many tokens the models used.
#[derive(Debug)]
pub(crate) struct Usage {
    pub(crate) title: &'static str,
    /// The spans the owner picks between.
    pub(crate) today: &'static str,
    pub(crate) week: &'static str,
    pub(crate) month: &'static str,
    pub(crate) all: &'static str,
    pub(crate) models_title: &'static str,
    pub(crate) works_title: &'static str,
    pub(crate) empty: &'static str,
    pub(crate) failed: &'static str,
    /// The names of the tables' columns.
    pub(crate) model_column: &'static str,
    pub(crate) work_column: &'static str,
    pub(crate) input_column: &'static str,
    pub(crate) cache_read_column: &'static str,
    pub(crate) cache_write_column: &'static str,
    pub(crate) output_column: &'static str,
    /// The kinds of work a model call is for.
    pub(crate) reply: &'static str,
    pub(crate) summary: &'static str,
    pub(crate) task: &'static str,
    /// Under the chart: an hour of the day, a day, and a month.
    pub(crate) hour: fn(i8) -> String,
    pub(crate) day: fn(Date) -> String,
    pub(crate) month_of: fn(Date) -> String,
    /// A count of tokens, written with the language's digit groups.
    pub(crate) tokens: fn(u64) -> String,
    /// A count of tokens in round words, short enough for one line on a phone.
    pub(crate) total: fn(u64) -> String,
}

/// `count` with a comma between each group of three digits.
pub(crate) fn grouped(count: u64) -> String {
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

fn korean_total(count: u64) -> String {
    const MAN: u64 = 10_000;
    const EOK: u64 = 100_000_000;
    let round = match count {
        0..MAN => grouped(count),
        MAN..EOK => format!("{}만", grouped(count / MAN)),
        _ if count % EOK / MAN == 0 => format!("{}억", grouped(count / EOK)),
        _ => format!(
            "{}억 {}만",
            grouped(count / EOK),
            grouped(count % EOK / MAN)
        ),
    };
    format!("{round} 토큰")
}

fn english_total(count: u64) -> String {
    let round = [(1_000_000_000, "B"), (1_000_000, "M"), (1_000, "K")]
        .into_iter()
        .find(|(unit, _)| count >= *unit)
        .map_or_else(
            || grouped(count),
            |(unit, mark)| {
                let tenths = count * 10 / unit;
                if tenths.is_multiple_of(10) {
                    format!("{}{mark}", grouped(tenths / 10))
                } else {
                    format!("{}.{}{mark}", grouped(tenths / 10), tenths % 10)
                }
            },
        );
    format!("{round} tokens")
}

pub(crate) const KOREAN: Usage = Usage {
    title: "사용량",
    today: "오늘",
    week: "7일",
    month: "30일",
    all: "전체",
    models_title: "모델별",
    works_title: "용도별",
    empty: "아직 쓴 토큰이 없어요",
    failed: "사용량을 읽지 못했어요",
    model_column: "모델",
    work_column: "용도",
    input_column: "입력",
    cache_read_column: "캐시 읽기",
    cache_write_column: "캐시 쓰기",
    output_column: "출력",
    reply: "대화",
    summary: "대화 요약",
    task: "백그라운드 작업",
    hour: |hour| format!("{hour}시"),
    day: |day| format!("{}월 {}일", day.month(), day.day()),
    month_of: |day| format!("{}년 {}월", day.year(), day.month()),
    tokens: grouped,
    total: korean_total,
};

pub(crate) const ENGLISH: Usage = Usage {
    title: "Usage",
    today: "Today",
    week: "7 days",
    month: "30 days",
    all: "All",
    models_title: "By model",
    works_title: "By use",
    empty: "No tokens used yet.",
    failed: "The usage could not be read.",
    model_column: "Model",
    work_column: "Use",
    input_column: "Input",
    cache_read_column: "Cache read",
    cache_write_column: "Cache write",
    output_column: "Output",
    reply: "Conversation",
    summary: "Summaries",
    task: "Background work",
    hour: |hour| format!("{hour}:00"),
    day: |day| day.strftime("%b %-d").to_string(),
    month_of: |day| day.strftime("%b %Y").to_string(),
    tokens: grouped,
    total: english_total,
};
