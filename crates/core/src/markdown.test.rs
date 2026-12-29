use std::time::Duration;
use std::time::Instant;

use super::*;

const BYTES: Measure = Measure {
    char: char::len_utf8,
    line: 0,
};

fn plain(text: &str) -> Run {
    Run {
        text: text.to_owned(),
        ..Run::default()
    }
}

fn bold(text: &str) -> Run {
    Run {
        text: text.to_owned(),
        bold: true,
        ..Run::default()
    }
}

fn italic(text: &str) -> Run {
    Run {
        text: text.to_owned(),
        italic: true,
        ..Run::default()
    }
}

fn bold_italic(text: &str) -> Run {
    Run {
        text: text.to_owned(),
        bold: true,
        italic: true,
        ..Run::default()
    }
}

fn strike(text: &str) -> Run {
    Run {
        text: text.to_owned(),
        strike: true,
        ..Run::default()
    }
}

fn code(text: &str) -> Run {
    Run {
        text: text.to_owned(),
        code: true,
        ..Run::default()
    }
}

fn link(text: &str, page: &str) -> Run {
    Run {
        text: text.to_owned(),
        link: Some(page.to_owned()),
        ..Run::default()
    }
}

#[test]
fn a_reply_with_a_list_is_split_into_its_lines_and_items() {
    let shown =
        blocks("오늘은 일정이 있어요.\n\n- 10:00 리뷰\n  * 회의실 A\n2. 치과\n\n\n끝이에요.\n\n");

    assert_eq!(
        shown,
        [
            Block::Line(vec![
                vec![plain("오늘은")],
                vec![plain("일정이")],
                vec![plain("있어요.")]
            ]),
            Block::Gap,
            Block::Item {
                depth: 0,
                mark: String::from("•"),
                words: vec![vec![plain("10:00")], vec![plain("리뷰")]],
            },
            Block::Item {
                depth: 1,
                mark: String::from("•"),
                words: vec![vec![plain("회의실")], vec![plain("A")]],
            },
            Block::Item {
                depth: 0,
                mark: String::from("2."),
                words: vec![vec![plain("치과")]],
            },
            Block::Gap,
            Block::Line(vec![vec![plain("끝이에요.")]]),
        ]
    );
}

#[test]
fn fenced_code_keeps_its_lines_and_an_open_fence_runs_to_the_end() {
    assert_eq!(
        blocks("이렇게요.\n```rust\nfn main() {\n    run();\n}\n```\n## 다음"),
        [
            Block::Line(vec![vec![plain("이렇게요.")]]),
            Block::Code(vec![
                String::from("fn main() {"),
                String::from("    run();"),
                String::from("}"),
            ]),
            Block::Heading(vec![vec![plain("다음")]]),
        ]
    );
    assert_eq!(
        blocks("```\n- 목록 아님"),
        [Block::Code(vec![String::from("- 목록 아님")])]
    );
}

#[test]
fn bold_and_code_marks_style_their_words_and_a_lone_mark_stays() {
    assert_eq!(
        words("**치과**에 `git status` 실행"),
        [
            vec![bold("치과"), plain("에")],
            vec![code("git status")],
            vec![plain("실행")],
        ]
    );
    assert_eq!(
        words("2 ** 3 = 8"),
        [
            vec![plain("2")],
            vec![plain("**")],
            vec![plain("3")],
            vec![plain("=")],
            vec![plain("8")],
        ]
    );
    assert_eq!(words("a  b"), [vec![plain("a")], vec![], vec![plain("b")]]);
}

#[test]
fn a_line_that_only_looks_like_a_list_or_heading_stays_a_line() {
    assert_eq!(
        blocks("#태그\n-1도\n2026. 11월"),
        [
            Block::Line(vec![vec![plain("#태그")]]),
            Block::Line(vec![vec![plain("-1도")]]),
            Block::Line(vec![vec![plain("2026.")], vec![plain("11월")]]),
        ]
    );
}

#[test]
fn bold_marks_inside_code_are_not_counted_and_a_one_line_fence_is_text() {
    assert_eq!(
        words("`a**b` 와 **굵게**"),
        [vec![code("a**b")], vec![plain("와")], vec![bold("굵게")]]
    );
    assert_eq!(
        blocks("```ls -la```\n다음 줄"),
        [
            Block::Line(vec![vec![code("ls -la")]]),
            Block::Line(vec![vec![plain("다음")], vec![plain("줄")]]),
        ]
    );
    assert_eq!(blocks("```"), [Block::Line(vec![vec![plain("```")]])]);
    assert_eq!(blocks("```\n\n"), [Block::Line(vec![vec![plain("```")]])]);
}

#[test]
fn only_ascii_spaces_indent_an_item_and_an_empty_heading_stays_a_line() {
    assert_eq!(
        blocks("\u{3000}- 항목\n#   "),
        [
            Block::Line(vec![vec![plain("\u{3000}-")], vec![plain("항목")]]),
            Block::Line(vec![vec![plain("#")]]),
        ]
    );
}

#[test]
fn a_table_reads_its_header_alignments_and_rows() {
    assert_eq!(
        blocks(
            "비교해 봤어요.\n\n| 카드 | 월 $100 | 비고 |\n|:---|---:|:-:|\n| **착붙** | 1만 원 | `한도` 있음 |\n| 기본 | 2,600원 |\n\n끝."
        ),
        [
            Block::Line(vec![vec![plain("비교해")], vec![plain("봤어요.")]]),
            Block::Gap,
            Block::Table {
                columns: vec![Align::Start, Align::End, Align::Center],
                head: vec![
                    vec![vec![plain("카드")]],
                    vec![vec![plain("월")], vec![plain("$100")]],
                    vec![vec![plain("비고")]],
                ],
                rows: vec![
                    vec![
                        vec![vec![bold("착붙")]],
                        vec![vec![plain("1만")], vec![plain("원")]],
                        vec![vec![code("한도")], vec![plain("있음")]],
                    ],
                    vec![vec![vec![plain("기본")]], vec![vec![plain("2,600원")]]],
                ],
            },
            Block::Gap,
            Block::Line(vec![vec![plain("끝.")]]),
        ]
    );
}

#[test]
fn a_table_ends_at_the_first_line_without_a_cell_and_drops_cells_past_its_header() {
    assert_eq!(
        blocks("a | b\n-|-\n1 | 2 | 3\n다음 줄"),
        [
            Block::Table {
                columns: vec![Align::Start, Align::Start],
                head: vec![vec![vec![plain("a")]], vec![vec![plain("b")]]],
                rows: vec![vec![vec![vec![plain("1")]], vec![vec![plain("2")]]]],
            },
            Block::Line(vec![vec![plain("다음")], vec![plain("줄")]]),
        ]
    );
}

#[test]
fn an_escaped_pipe_stays_in_its_cell() {
    assert_eq!(
        blocks("| 식 | 뜻 |\n|---|---|\n| a \\| b | 또는 |"),
        [Block::Table {
            columns: vec![Align::Start, Align::Start],
            head: vec![vec![vec![plain("식")]], vec![vec![plain("뜻")]]],
            rows: vec![vec![
                vec![vec![plain("a")], vec![plain("|")], vec![plain("b")]],
                vec![vec![plain("또는")]],
            ]],
        }]
    );
}

#[test]
fn pipes_without_a_matching_rule_under_them_stay_lines() {
    assert_eq!(
        blocks("| a | b |\n|---|\n| 1 | 2 |"),
        [
            Block::Line(vec![
                vec![plain("|")],
                vec![plain("a")],
                vec![plain("|")],
                vec![plain("b")],
                vec![plain("|")],
            ]),
            Block::Line(vec![vec![plain("|---|")]]),
            Block::Line(vec![
                vec![plain("|")],
                vec![plain("1")],
                vec![plain("|")],
                vec![plain("2")],
                vec![plain("|")],
            ]),
        ]
    );
    assert_eq!(
        blocks("a | b\n|:-:-|---|"),
        [
            Block::Line(vec![vec![plain("a")], vec![plain("|")], vec![plain("b")]]),
            Block::Line(vec![vec![plain("|:-:-|---|")]]),
        ]
    );
}

#[test]
fn a_table_inside_a_fence_stays_code() {
    assert_eq!(
        blocks("```\n| a |\n|---|\n```"),
        [Block::Code(vec![
            String::from("| a |"),
            String::from("|---|")
        ])]
    );
}

#[test]
fn each_block_knows_the_lines_it_came_from() {
    let lines: Vec<_> =
        spans("\n제목\n\n\n```\nlet a;\n```\n| a | b |\n|---|---|\n| 1 | 2 |\n끝\n\n")
            .into_iter()
            .map(|span| span.lines)
            .collect();

    assert_eq!(lines, [1..2, 2..4, 4..7, 7..10, 10..11]);
}

#[test]
fn an_open_fence_spans_its_code_and_not_the_blank_lines_after_it() {
    let shown = spans("```\nlet a;\n\n");

    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].lines, 0..2);
}

#[test]
fn a_message_that_fits_is_one_piece_as_written() {
    let text = "**옮긴 것**\n- 날씨 18건\n\n| a | b |\n|---|---|\n| 1 | 2 |";

    assert_eq!(pieces(text, 100, BYTES), [text]);
}

#[test]
fn pieces_part_between_blocks_and_drop_the_blank_lines_at_the_cut() {
    let text = "첫 줄이에요.\n\n둘째 줄이에요.";
    let most = "첫 줄이에요.".len() + 3;

    assert_eq!(
        pieces(text, most, BYTES),
        ["첫 줄이에요.", "둘째 줄이에요."]
    );
}

#[test]
fn fenced_code_cut_in_two_is_closed_and_opened_again() {
    let text = "```rust\nlet a = 1;\nlet b = 2;\nlet c = 3;\n```";

    let cut = pieces(text, 30, BYTES);

    assert_eq!(
        cut,
        [
            "```rust\nlet a = 1;\n```",
            "```rust\nlet b = 2;\n```",
            "```rust\nlet c = 3;\n```"
        ]
    );
    assert!(cut.iter().all(|piece| piece.len() <= 30));
}

#[test]
fn a_table_cut_in_two_repeats_its_header() {
    let text = "| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |";

    assert_eq!(
        pieces(text, 30, BYTES),
        [
            "| a | b |\n|---|---|\n| 1 | 2 |",
            "| a | b |\n|---|---|\n| 3 | 4 |"
        ]
    );
}

#[test]
fn a_line_longer_than_a_piece_is_cut_where_it_reaches_the_most() {
    let long = "나".repeat(25);

    let cut = pieces(&long, 10, Measure::CHARS);

    assert_eq!(cut, ["나".repeat(10), "나".repeat(10), "나".repeat(5)]);
}

#[test]
fn plain_words_drop_their_marks_and_keep_their_spaces() {
    assert_eq!(super::plain(&words("월 **$100**  `a b`")), "월 $100  a b");
}

mod properties {
    use proptest::collection::vec;
    use proptest::prelude::*;

    use super::*;

    const MARKUP_HEAVY: &str = "[ a-z가-힣`*_~#•\\-.)0-9\t\r\n|:\\\\]{0,120}";

    fn every_run(blocks: &[Block]) -> Vec<&Run> {
        blocks
            .iter()
            .flat_map(|block| match block {
                Block::Line(words) | Block::Heading(words) | Block::Item { words, .. } => {
                    words.iter().flatten().collect()
                }
                Block::Table { head, rows, .. } => std::iter::once(head)
                    .chain(rows)
                    .flatten()
                    .flatten()
                    .flatten()
                    .collect(),
                Block::Gap | Block::Code(_) => Vec::new(),
            })
            .collect()
    }

    proptest! {
        #[test]
        fn rendering_any_string_never_panics(text in any::<String>()) {
            let _ = blocks(&text);
        }

        #[test]
        fn rendering_marks_in_any_order_never_panics(text in MARKUP_HEAVY) {
            let _ = blocks(&text);
        }

        #[test]
        fn a_reply_never_starts_or_ends_with_a_gap_nor_repeats_one(text in MARKUP_HEAVY) {
            let shown = blocks(&text);
            prop_assert!(!matches!(shown.first(), Some(Block::Gap)));
            prop_assert!(!matches!(shown.last(), Some(Block::Gap)));
            prop_assert!(!shown
                .windows(2)
                .any(|pair| pair[0] == Block::Gap && pair[1] == Block::Gap));
        }

        #[test]
        fn an_item_never_hangs_deeper_than_the_limit(text in MARKUP_HEAVY) {
            for block in blocks(&text) {
                if let Block::Item { depth, .. } = block {
                    prop_assert!(depth <= MAX_DEPTH);
                }
            }
        }

        #[test]
        fn text_without_marks_is_one_plain_paragraph_with_the_same_text(
            text in "[a-z가-힣][a-z가-힣 ,.!?]{0,60}",
        ) {
            let shown = blocks(&text);
            prop_assert_eq!(shown.len(), 1);
            let Block::Line(words) = &shown[0] else {
                return Err(TestCaseError::fail(format!("not a line: {shown:?}")));
            };
            prop_assert_eq!(super::super::plain(words), text.trim_end());
            prop_assert!(every_run(&shown).iter().all(|run| !run.bold && !run.italic && !run.strike && !run.code));
        }

        #[test]
        fn a_mark_without_its_pair_stays_as_written(
            before in "[a-z가-힣 ]{0,20}",
            after in "[a-z가-힣 ]{0,20}",
            mark in prop_oneof![Just("`"), Just("*"), Just("**"), Just("_"), Just("__"), Just("~~")],
        ) {
            let line = format!("x{before}{mark}{after}y");
            let shown = words(&line);
            prop_assert_eq!(super::super::plain(&shown), line);
            prop_assert!(shown.iter().flatten().all(|run| !run.bold && !run.italic && !run.strike && !run.code));
        }

        #[test]
        fn a_particle_stays_in_the_word_of_the_code_it_follows(
            span in "[a-z][a-z ]{0,10}",
            particle in "[가-힣]{1,3}",
        ) {
            let shown = words(&format!("`{span}`{particle}"));
            prop_assert_eq!(shown, vec![vec![code(&span), plain(&particle)]]);
        }

        #[test]
        fn no_row_of_a_table_has_more_cells_than_its_header(text in MARKUP_HEAVY) {
            for block in blocks(&text) {
                if let Block::Table { columns, head, rows } = block {
                    prop_assert!(!columns.is_empty());
                    prop_assert_eq!(head.len(), columns.len());
                    prop_assert!(rows.iter().all(|row| row.len() <= columns.len()));
                }
            }
        }

        #[test]
        fn a_table_keeps_the_text_of_every_cell(
            rows in vec(vec("[a-z가-힣]{1,6}( [a-z가-힣]{1,6}){0,2}", 3), 2..6),
        ) {
            let line = |cells: &Vec<String>| format!("| {} |", cells.join(" | "));
            let mut text = vec![line(&rows[0]), String::from("|---|:-:|--:|")];
            text.extend(rows[1..].iter().map(line));
            let shown = blocks(&text.join("\n"));
            let [Block::Table { head, rows: body, .. }] = shown.as_slice() else {
                return Err(TestCaseError::fail(format!("not one table: {shown:?}")));
            };
            let read: Vec<Vec<String>> = std::iter::once(head)
                .chain(body)
                .map(|row| row.iter().map(|cell| super::super::plain(cell)).collect())
                .collect();
            prop_assert_eq!(read, rows);
        }

        #[test]
        fn fenced_code_keeps_every_line_as_written(
            lines in vec("[a-z0-9 #*\\-]{0,12}", 1..6),
        ) {
            let text = format!("```\n{}\n```", lines.join("\n"));
            prop_assert_eq!(blocks(&text), vec![Block::Code(lines)]);
        }

        #[test]
        fn every_piece_fits_and_none_is_blank(
            lines in vec(MARKUP_HEAVY, 0..12),
            most in 1usize..80,
        ) {
            let text = lines.join("\n");
            let count = |text: &str| text.chars().count();
            for piece in pieces(&text, most, Measure::CHARS) {
                prop_assert!(count(&piece) <= most, "{piece:?} is over {most}");
                prop_assert!(!piece.trim().is_empty());
            }
        }

        #[test]
        fn every_piece_fits_when_lines_cost_too(
            lines in vec(MARKUP_HEAVY, 0..12),
            most in 8usize..80,
        ) {
            let text = lines.join("\n");
            let measure = Measure { char: char::len_utf16, line: 3 };
            for piece in pieces(&text, most, measure) {
                let size = piece.split('\n').map(|line| measure.of(line) + 1).sum::<usize>() - 1;
                prop_assert!(size <= most, "{piece:?} is {size}, over {most}");
            }
        }

        #[test]
        fn a_message_that_fits_is_sent_as_written_without_its_blank_ends(
            lines in vec(MARKUP_HEAVY, 0..6),
        ) {
            let text = lines.join("\n");
            let shown = pieces(&text, usize::MAX, BYTES);
            let kept: Vec<&str> = text.split('\n').map(|line| line.trim_end_matches('\r')).collect();
            let first = kept.iter().position(|line| !line.trim().is_empty());
            let last = kept.iter().rposition(|line| !line.trim().is_empty());
            match (first, last) {
                (Some(first), Some(last)) => prop_assert_eq!(shown, vec![kept[first..=last].join("\n")]),
                _ => prop_assert!(shown.is_empty()),
            }
        }
    }
}

#[test]
fn a_frame_that_leaves_no_room_for_a_line_is_dropped() {
    let measure = Measure {
        char: char::len_utf8,
        line: 3,
    };
    let text = "```abcdefgh\nxy\n```";

    let cut = pieces(text, 24, measure);

    assert_eq!(cut, ["```abcdefgh\nxy", "```"]);
}

#[test]
fn italic_marks_style_their_words_and_keep_particles_and_punctuation_attached() {
    assert_eq!(
        words("*퍼블로그*: *12/28(월) 16:00 마감*이고"),
        [
            vec![italic("퍼블로그"), plain(":")],
            vec![italic("12/28(월)")],
            vec![italic("16:00")],
            vec![italic("마감"), plain("이고")],
        ]
    );
    assert_eq!(
        words("*그 밖에*"),
        [vec![italic("그")], vec![italic("밖에")]]
    );
    assert_eq!(
        words("2 * 3 * 4"),
        [
            vec![plain("2")],
            vec![plain("*")],
            vec![plain("3")],
            vec![plain("*")],
            vec![plain("4")],
        ]
    );
}

#[test]
fn nested_bold_italic_underscore_and_strikethrough_combine_cleanly() {
    assert_eq!(words("***중요***"), [vec![bold_italic("중요")]]);
    assert_eq!(
        words("**굵고 *기울인* 말**"),
        [
            vec![bold("굵고")],
            vec![bold_italic("기울인")],
            vec![bold("말")],
        ]
    );
    assert_eq!(
        words("_기울임_ __굵게__ snake_case_name"),
        [
            vec![italic("기울임")],
            vec![bold("굵게")],
            vec![plain("snake_case_name")],
        ]
    );
    assert_eq!(
        words("~~취소~~됨 10~20분 30~40분"),
        [
            vec![strike("취소"), plain("됨")],
            vec![plain("10~20분")],
            vec![plain("30~40분")],
        ]
    );
    assert_eq!(
        words("~~**굵은 취소**~~"),
        [
            vec![Run {
                text: String::from("굵은"),
                bold: true,
                italic: false,
                strike: true,
                code: false,
                link: None,
            }],
            vec![Run {
                text: String::from("취소"),
                bold: true,
                italic: false,
                strike: true,
                code: false,
                link: None,
            }],
        ]
    );
    assert_eq!(
        words("`a*b*c` 와 *기울임*"),
        [
            vec![code("a*b*c")],
            vec![plain("와")],
            vec![italic("기울임")],
        ]
    );
    assert_eq!(
        blocks("#### 세부 항목\n###### 가장 작은 제목"),
        [
            Block::Heading(vec![vec![plain("세부")], vec![plain("항목")]]),
            Block::Heading(vec![
                vec![plain("가장")],
                vec![plain("작은")],
                vec![plain("제목")],
            ]),
        ]
    );
}

#[test]
fn a_named_link_leads_to_its_address_from_each_of_its_words() {
    let page = "https://example.com/menu_(new)?a=1&b=2";
    assert_eq!(
        words(&format!("[메뉴 **안내** `v2`]({page})에서 봐요")),
        [
            vec![link("메뉴", page)],
            vec![Run {
                bold: true,
                ..link("안내", page)
            }],
            vec![
                Run {
                    code: true,
                    ..link("v2", page)
                },
                plain("에서")
            ],
            vec![plain("봐요")],
        ]
    );
    assert_eq!(
        words("**[예약](https://example.com \"안내\")**, <https://example.com/a>"),
        [
            vec![
                Run {
                    bold: true,
                    ..link("예약", "https://example.com")
                },
                plain(",")
            ],
            vec![link("https://example.com/a", "https://example.com/a")],
        ]
    );
}

#[test]
fn an_address_in_a_sentence_ends_where_the_sentence_goes_on() {
    for (written, address) in [
        ("https://example.com/a에서", "https://example.com/a"),
        ("(https://example.com/a).", "https://example.com/a"),
        ("https://example.com/a_(b),", "https://example.com/a_(b)"),
        ("**https://example.com/a_b_c**", "https://example.com/a_b_c"),
        ("~~https://example.com/~me~~", "https://example.com/~me"),
        ("주소는https://example.com:8443", "https://example.com:8443"),
        ("http://localhost:3000에서", "http://localhost:3000"),
        ("http://localhost에서", "http://localhost"),
        ("http://wiki/onboarding,", "http://wiki/onboarding"),
        ("http://192.168.0.10:8080/a.", "http://192.168.0.10:8080/a"),
        (
            "https://example.com/wiki/도토리?",
            "https://example.com/wiki/도토리",
        ),
        ("https://example.com/a。", "https://example.com/a"),
    ] {
        let read = words(written);
        let links: Vec<&Run> = read
            .iter()
            .flatten()
            .filter(|run| run.link.is_some())
            .collect();
        assert_eq!(links.len(), 1, "{written}");
        assert_eq!(links[0].text, address, "{written}");
        assert_eq!(links[0].link.as_deref(), Some(address), "{written}");
    }
}

#[test]
fn what_is_not_a_safe_web_page_stays_as_written() {
    for written in [
        "[메뉴](ftp://example.com)",
        "[메뉴](http://bank.example@example.com)",
        "http://",
        "[메뉴](javascript:alert(1))",
        "[메뉴](file:///etc/passwd)",
        "[메뉴](https://bank.example@example.com)",
        "https://bank.example@example.com/",
        "[메뉴](https://)",
        "[](https:///a)",
        "https://",
        "xhttps://example.com",
        "[메뉴] (메모)",
        "[메뉴](",
        "[1] 각주",
        "`https://example.com`",
    ] {
        let read = words(written);
        assert!(
            read.iter().flatten().all(|run| run.link.is_none()),
            "{written}: {read:?}"
        );
        let text: Vec<String> = read
            .iter()
            .map(|word| word.iter().map(|run| run.text.as_str()).collect())
            .collect();
        assert_eq!(text.join(" "), written.replace('`', ""), "{written}");
    }
}

#[test]
fn a_link_that_names_another_address_shows_where_it_leads() {
    assert_eq!(
        words("[https://bank.example](https://example.com)"),
        [vec![
            plain("["),
            link("https://bank.example", "https://bank.example"),
            plain("]("),
            link("https://example.com", "https://example.com"),
            plain(")"),
        ]]
    );
    assert!(super::plain(&words("[https://example.com](http://example.com)")).starts_with('['));
    assert_eq!(
        words("[https://example.com](https://example.com)"),
        [vec![link("https://example.com", "https://example.com")]]
    );
}

#[test]
fn a_link_that_names_another_host_shows_where_it_leads() {
    for written in [
        "[bank.example](https://evil.test)",
        "[www.bank.example](https://evil.test/bank.example)",
        "[**bank**.example 로그인](https://evil.test)",
        "[`bank.example/login`](https://evil.test)",
        "[bank.example에서 보기](https://evil.test)",
        "[bаnk.example](https://evil.test)",
        "[bank．example](https://evil.test)",
        "[은행.한국](https://evil.test)",
        "[192.168.0.1](https://evil.test)",
    ] {
        let read = words(written);
        let address = written
            .split_once("](")
            .map(|(_, rest)| rest.trim_end_matches(')'));
        for run in read.iter().flatten().filter(|run| run.link.is_some()) {
            assert_eq!(Some(run.text.as_str()), address, "{written}");
        }
        assert!(super::plain(&read).starts_with('['), "{written}");
    }
    for written in [
        "[example.com](https://www.example.com/a)",
        "[www.Example.com에서 보기](https://example.com)",
        "[v2.4.1](https://example.com)",
        "[Next.js](https://example.com)",
        "[좋아요. 여기](https://example.com)",
    ] {
        assert!(
            words(written)
                .iter()
                .flatten()
                .all(|run| run.link.is_some()),
            "{written}"
        );
    }
}

#[test]
fn a_host_with_letters_that_pass_for_latin_ones_is_no_link() {
    for written in ["https://exаmple.com", "[a](https://exаmple.com)"] {
        assert!(
            words(written)
                .iter()
                .flatten()
                .all(|run| run.link.is_none()),
            "{written}"
        );
    }
    let page = "https://도토리.한국/메뉴";
    assert_eq!(words(page), [vec![link(page, page)]]);
}

#[test]
fn a_long_line_of_broken_links_is_read_in_time_that_grows_with_its_length() {
    const SHORT: usize = 2_000;
    const LONGER: usize = 8;
    let time = |line: &str| {
        let started = Instant::now();
        words(line);
        started.elapsed()
    };
    let nested =
        |times: usize| format!("{}://{}", "[".repeat(times), "](https://a.b)".repeat(times));
    let repeated = [
        ("https://a.b/", ")"),
        ("", "["),
        ("[a](b)", "["),
        ("", "[a]("),
        ("", "<https://a.b"),
        ("", "https://a:x/"),
        ("", "http://a가"),
        ("", "[https://a.b"),
    ]
    .map(|(head, again)| {
        [SHORT, SHORT * LONGER].map(|times| format!("{head}{}", again.repeat(times)))
    });
    for [short, long] in repeated
        .into_iter()
        .chain([[nested(SHORT), nested(SHORT * LONGER)]])
    {
        let (mut quickest_short, mut quickest_long) = (Duration::MAX, Duration::MAX);
        for _ in 0..3 {
            quickest_short = quickest_short.min(time(&short));
            quickest_long = quickest_long.min(time(&long));
        }
        let grew = quickest_long.as_secs_f64() / quickest_short.as_secs_f64();
        assert!(
            grew < 3.0 * LONGER as f64,
            "a line {LONGER} times as long took {grew:.1} times as long: {}",
            &short.chars().take(30).collect::<String>()
        );
    }
}

#[test]
fn a_typed_message_keeps_its_marks_and_links_only_its_addresses() {
    let page = "https://example.com";
    assert_eq!(
        typed("**봐**  [a](https://example.com)\n\nb"),
        [
            vec![
                vec![plain("**봐**")],
                vec![],
                vec![plain("[a]("), link(page, page), plain(")")]
            ],
            vec![vec![]],
            vec![vec![plain("b")]],
        ]
    );
}

#[test]
fn plain_words_spell_out_where_a_named_link_leads() {
    assert_eq!(
        super::plain(&words(
            "[지도 **보기**](https://example.com/1), https://example.com/2 끝"
        )),
        "지도 보기 (https://example.com/1), https://example.com/2 끝"
    );
}
