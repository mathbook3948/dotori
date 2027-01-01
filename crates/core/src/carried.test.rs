use super::*;
use crate::conversation::MessageRef;
use crate::conversation::ThreadRef;
use crate::id::ChannelId;
use crate::id::ExternalMessageId;
use crate::id::ExternalUserId;
use crate::message::Address;
use crate::message::Attachment;
use crate::message::Content;
use crate::message::ImageFormat;
use crate::message::Message;
use crate::message::Place;
use crate::message::Quote;
use crate::message::Role;
use crate::message::Sender;
use crate::message::Speaker;
use crate::tool::ToolCallId;
use crate::tool::ToolOutput;

fn heard(text: &str) -> Entry {
    Entry::Heard {
        thread: ThreadRef::new(0),
        message: Message {
            id: ExternalMessageId::new(text),
            address: Address {
                channel: ChannelId::parse("app").expect("valid"),
                place: Place::new("main"),
            },
            sender: Sender {
                id: ExternalUserId::new("me"),
                name: String::from("Me"),
                role: Role::Owner,
            },
            content: Content::parse(text).expect("non-empty"),
            audience: None,
            at: None,
            host: None,
            pc: None,
        },
    }
}

fn said(answered: usize) -> Entry {
    Entry::Acted {
        actions: vec![Action::Say {
            thread: ThreadRef::new(0),
            content: Content::parse(String::from("ok")).expect("words"),
            privately: false,
        }],
        answered,
        trace: None,
        more: false,
    }
}

fn kept(id: &str) -> MessageRef {
    MessageRef {
        channel: ChannelId::parse("app").expect("valid"),
        id: ExternalMessageId::new(id),
    }
}

fn summary(id: &str, text: &str) -> Entry {
    Entry::Summarized {
        kept: kept(id),
        text: text.to_owned(),
    }
}

fn talk(conversation: &mut Vec<Entry>, count: u32) {
    let words = "가".repeat(6_000);
    for n in 0..count {
        conversation.push(heard(&format!("{n} {words}")));
        conversation.push(said(conversation.len()));
    }
}

fn long(count: u32) -> Vec<Entry> {
    let mut conversation = Vec::new();
    talk(&mut conversation, count);
    conversation
}

fn id_of(entry: &Entry) -> &str {
    match entry {
        Entry::Heard { message, .. } => message.id.as_str(),
        _ => panic!("expected a heard message"),
    }
}

#[test]
fn a_short_conversation_is_carried_whole() {
    let conversation = long(10);
    let carried = carried(&conversation, Room::DEFAULT);

    assert_eq!(
        carried,
        Carried {
            summary: None,
            start: 0,
            left_out: false
        }
    );
}

#[test]
fn a_long_conversation_leaves_out_its_start_at_a_heard_message_within_the_limit() {
    let conversation = long(60);

    let carried = carried(&conversation, Room::DEFAULT);

    assert!(carried.left_out);
    assert!(matches!(conversation[carried.start], Entry::Heard { .. }));
    let kept: usize = conversation[carried.start..].iter().map(weight).sum();
    assert!(kept <= Room::DEFAULT.kept());
}

#[test]
fn the_start_moves_in_steps_so_most_requests_share_their_beginning() {
    let mut conversation = long(60);
    let first = carried(&conversation, Room::DEFAULT).start;

    conversation.push(heard("짧은 말"));
    conversation.push(said(conversation.len()));
    assert_eq!(carried(&conversation, Room::DEFAULT).start, first);

    talk(&mut conversation, 12);
    assert!(carried(&conversation, Room::DEFAULT).start > first);
}

#[test]
fn the_newest_message_is_carried_however_long_it_is() {
    let mut conversation = long(3);
    conversation.push(heard(
        &"나".repeat(Room::DEFAULT.kept() + Room::DEFAULT.step()),
    ));

    assert_eq!(
        carried(&conversation, Room::DEFAULT).start,
        conversation.len() - 1
    );
}

#[test]
fn without_a_message_after_the_cut_the_last_message_starts_it() {
    let mut conversation = long(40);
    let last = conversation.len();
    conversation.push(heard("마지막 말"));
    conversation.push(Entry::ToolReturned {
        call: ToolCallId::new("t1"),
        result: Ok(ToolOutput::from(
            "다".repeat(Room::DEFAULT.kept() + Room::DEFAULT.step()),
        )),
    });

    assert_eq!(carried(&conversation, Room::DEFAULT).start, last);
}

#[test]
fn a_summary_starts_what_is_carried_at_the_message_it_names() {
    let mut conversation = long(10);
    let anchor = id_of(&conversation[8]).to_owned();
    conversation.push(summary(&anchor, "earlier things"));

    let carried = carried(&conversation, Room::DEFAULT);

    assert_eq!(carried.summary, Some("earlier things"));
    assert_eq!(carried.start, 8);
    assert!(!carried.left_out);
}

#[test]
fn a_summary_whose_message_is_missing_leaves_the_whole_conversation_to_cut() {
    let mut conversation = long(60);
    conversation.push(summary("erased", "earlier things"));

    let carried = carried(&conversation, Room::DEFAULT);

    assert_eq!(carried.summary, Some("earlier things"));
    assert!(carried.start > 0);
    assert!(carried.left_out);
    assert_eq!(carried.start, super::start(&conversation, Room::DEFAULT));
}

#[test]
fn a_long_stretch_after_the_summarys_message_is_cut_from_that_message() {
    let mut conversation = long(2);
    let anchor = id_of(&conversation[0]).to_owned();
    conversation.push(summary(&anchor, "earlier things"));
    talk(&mut conversation, 60);

    let carried = carried(&conversation, Room::DEFAULT);

    assert_eq!(carried.summary, Some("earlier things"));
    assert!(carried.start > 0);
    assert!(carried.left_out);
    let kept: usize = conversation[carried.start..].iter().map(weight).sum();
    assert!(kept <= Room::DEFAULT.kept());
}

#[test]
fn only_the_latest_summary_counts() {
    let mut conversation = long(10);
    let first = id_of(&conversation[2]).to_owned();
    let second = id_of(&conversation[6]).to_owned();
    conversation.push(summary(&first, "old"));
    conversation.push(summary(&second, "new"));

    let carried = carried(&conversation, Room::DEFAULT);

    assert_eq!(carried.summary, Some("new"));
    assert_eq!(carried.start, 6);
}

#[test]
fn a_message_heard_again_after_the_summary_does_not_move_its_start() {
    let mut conversation = long(4);
    let anchor = id_of(&conversation[2]).to_owned();
    conversation.push(summary(&anchor, "earlier things"));
    conversation.push(conversation[2].clone());

    assert_eq!(carried(&conversation, Room::DEFAULT).start, 2);
}

#[test]
fn a_summary_weighs_nothing() {
    assert_eq!(weight(&summary("m", &"가".repeat(1_000))), 0);
}

#[test]
fn a_message_weighs_what_it_quotes_too() {
    let plain = heard("later");
    let mut quoting = plain.clone();
    if let Entry::Heard { message, .. } = &mut quoting {
        let quote = Quote::new(Speaker::Assistant, &"가".repeat(1_000), None);
        message.content = message.content.clone().quoting(Some(quote));
    }
    assert_eq!(weight(&quoting), weight(&plain) + 1_500);
}

fn kept_id(plan: &Plan) -> &str {
    plan.kept.id.as_str()
}

#[test]
fn a_conversation_under_the_threshold_needs_no_summary() {
    assert_eq!(plan(&long(18), Room::DEFAULT, Reason::Full), None);
}

#[test]
fn the_summary_names_the_first_message_that_leaves_at_most_the_tail_after_it() {
    let conversation = long(22);

    let plan = plan(&conversation, Room::DEFAULT, Reason::Full).expect("a summary is due");

    assert_eq!(plan.covered.start, 0);
    assert!(matches!(
        conversation[plan.covered.end],
        Entry::Heard { .. }
    ));
    assert_eq!(kept_id(&plan), id_of(&conversation[plan.covered.end]));
    let after: usize = conversation[plan.covered.end..].iter().map(weight).sum();
    assert!(after <= Room::DEFAULT.tail());
    let one_earlier: usize = conversation[plan.covered.end - 2..]
        .iter()
        .map(weight)
        .sum();
    assert!(one_earlier > Room::DEFAULT.tail());
    assert_eq!(plan.weight, conversation.iter().map(weight).sum::<usize>());
    assert_eq!(plan.previous, None);
}

#[test]
fn what_one_summary_covers_is_capped_and_the_older_part_is_skipped() {
    let conversation = long(80);

    let plan = plan(&conversation, Room::DEFAULT, Reason::Full).expect("a summary is due");

    assert!(plan.covered.start > 0);
    let covered: usize = conversation[plan.covered.clone()].iter().map(weight).sum();
    assert!(covered <= Room::DEFAULT.most());
    let one_more = covered + weight(&conversation[plan.covered.start - 1]);
    assert!(one_more > Room::DEFAULT.most());
}

#[test]
fn the_latest_summary_is_merged_and_only_what_follows_its_message_counts() {
    let mut conversation = long(2);
    let anchor = id_of(&conversation[0]).to_owned();
    conversation.push(summary(&anchor, "earlier things"));
    talk(&mut conversation, 20);

    let plan = plan(&conversation, Room::DEFAULT, Reason::Full).expect("a summary is due");

    assert_eq!(plan.previous.as_deref(), Some("earlier things"));
    assert_eq!(plan.covered.start, 0);
    let after_anchor: usize = conversation[0..].iter().map(weight).sum();
    assert_eq!(plan.weight, after_anchor);
}

#[test]
fn the_weight_before_the_summarys_message_is_not_counted() {
    let mut conversation = long(40);
    let anchor = id_of(&conversation[60]).to_owned();
    conversation.push(summary(&anchor, "earlier things"));

    assert_eq!(plan(&conversation, Room::DEFAULT, Reason::Full), None);
}

#[test]
fn a_summary_whose_message_is_gone_starts_the_count_at_the_summary() {
    let mut conversation = long(40);
    conversation.push(summary("erased", "earlier things"));
    let at = conversation.len() - 1;
    talk(&mut conversation, 10);
    assert_eq!(plan(&conversation, Room::DEFAULT, Reason::Full), None);
    talk(&mut conversation, 12);

    let plan = plan(&conversation, Room::DEFAULT, Reason::Full).expect("a summary is due");

    assert_eq!(plan.covered.start, at);
    assert_eq!(plan.previous.as_deref(), Some("earlier things"));
}

#[test]
fn without_a_message_leaving_little_after_it_the_last_message_is_named() {
    let mut conversation = long(30);
    let last = conversation.len();
    conversation.push(heard("마지막 말"));
    conversation.push(Entry::ToolReturned {
        call: ToolCallId::new("t1"),
        result: Ok(ToolOutput::from(
            "다".repeat(Room::DEFAULT.tail() + Room::DEFAULT.step()),
        )),
    });

    let plan = plan(&conversation, Room::DEFAULT, Reason::Full).expect("a summary is due");

    assert_eq!(plan.covered.end, last);
    assert_eq!(kept_id(&plan), "마지막 말");
}

#[test]
fn without_a_message_after_the_start_there_is_nothing_to_name() {
    let conversation = vec![
        heard("하나"),
        Entry::ToolReturned {
            call: ToolCallId::new("t1"),
            result: Ok(ToolOutput::from("다".repeat(Room::DEFAULT.summarize_at()))),
        },
    ];

    assert_eq!(plan(&conversation, Room::DEFAULT, Reason::Full), None);
}

#[test]
fn the_default_room_comes_from_the_default_window() {
    let room = Room::DEFAULT;

    assert_eq!(
        (
            room.kept(),
            room.step(),
            room.summarize_at(),
            room.tail(),
            room.most()
        ),
        (210_000, 70_000, 175_000, 70_000, 210_000)
    );
}

#[test]
fn a_window_leaves_room_after_the_reply_and_the_reserve() {
    let room = Room::for_window(400_000, 16_000);

    assert_eq!(
        (
            room.kept(),
            room.step(),
            room.summarize_at(),
            room.tail(),
            room.most()
        ),
        (354_000, 118_000, 295_000, 118_000, 354_000)
    );
}

#[test]
fn a_small_window_gives_the_reply_and_the_reserve_a_quarter_each() {
    assert_eq!(Room::for_window(40_000, 16_000).kept(), 20_000);
    assert_eq!(Room::for_window(32_768, 16_000).kept(), 16_384);
    assert_eq!(Room::for_window(8_192, 16_000).kept(), 4_096);
    assert_eq!(Room::for_window(0, 0).kept(), 0);
}

#[test]
fn a_room_never_carries_more_than_its_window() {
    for window in [
        0,
        1_000,
        8_192,
        32_768,
        65_536,
        131_072,
        DEFAULT_CONTEXT_WINDOW,
    ] {
        assert!(Room::for_window(window, DEFAULT_REPLY_TOKENS).kept() <= window as usize);
    }
}

#[test]
fn a_smaller_room_cuts_earlier() {
    let conversation = long(20);
    let small = Room::for_window(130_000, 16_000);

    assert_eq!(carried(&conversation, Room::DEFAULT).start, 0);
    let carried = carried(&conversation, small);

    assert!(carried.left_out);
    let kept: usize = conversation[carried.start..].iter().map(weight).sum();
    assert!(kept <= small.kept());
}

#[test]
fn a_smaller_room_plans_a_summary_earlier() {
    let conversation = long(18);
    let small = Room::for_window(130_000, 16_000);

    assert_eq!(plan(&conversation, Room::DEFAULT, Reason::Full), None);
    let plan = plan(&conversation, small, Reason::Full).expect("a summary is due");

    let after: usize = conversation[plan.covered.end..].iter().map(weight).sum();
    assert!(after <= small.tail());
}

#[test]
fn a_quiet_conversation_too_short_to_pay_for_a_summary_gets_none() {
    assert_eq!(plan(&long(3), Room::DEFAULT, Reason::Quiet), None);
}

#[test]
fn a_quiet_summary_must_save_twice_what_it_costs_as_the_owner_may_not_come_back() {
    assert_eq!(plan(&long(8), Room::DEFAULT, Reason::Quiet), None);
    assert!(plan(&long(11), Room::DEFAULT, Reason::Quiet).is_some());
}

#[test]
fn a_quiet_conversation_worth_summarizing_keeps_only_a_short_tail() {
    let conversation = long(12);

    let plan = plan(&conversation, Room::DEFAULT, Reason::Quiet).expect("a summary is worth it");

    assert_eq!(plan.covered, 0..conversation.len() - 2);
    assert_eq!(kept_id(&plan), id_of(&conversation[conversation.len() - 2]));
    assert!(plan.weight < Room::DEFAULT.summarize_at());
}

#[test]
fn a_quiet_summary_counts_only_what_follows_the_latest_summarys_message() {
    let mut conversation = long(12);
    let anchor = id_of(&conversation[12]).to_owned();
    conversation.push(summary(&anchor, "earlier things"));

    assert_eq!(plan(&conversation, Room::DEFAULT, Reason::Quiet), None);
}

#[test]
fn a_window_too_small_to_step_through_still_carries_the_latest_message() {
    for window in [0, 1, 2, 4, 8] {
        let conversation = long(4);

        let carried = carried(&conversation, Room::for_window(window, 1));

        assert!(carried.start < conversation.len(), "{window}");
    }
}

#[test]
fn text_is_counted_in_tokens_and_never_under_what_a_model_takes() {
    let english = "Remind me to call the dentist tomorrow at nine, and move the lunch to Friday.";
    let korean = "내일 아홉 시에 치과에 전화하라고 알려 주고, 점심 약속은 금요일로 옮겨 줘.";
    let most_of = |taken: usize| taken..=taken * 2;

    assert!(
        most_of(19).contains(&tokens(english)),
        "{}",
        tokens(english)
    );
    assert!(most_of(46).contains(&tokens(korean)), "{}", tokens(korean));
    assert_eq!(tokens(""), 0);
    assert_eq!(tokens("가나"), 3);
}

#[test]
fn an_english_conversation_carries_more_letters_than_a_korean_one() {
    let filled = |words: &str| {
        let mut conversation = Vec::new();
        while plan(&conversation, Room::DEFAULT, Reason::Full).is_none() {
            conversation.push(heard(&format!("{} {words}", conversation.len())));
        }
        conversation.len() * words.chars().count()
    };

    let english = filled(&"please move the lunch to friday ".repeat(200));
    let korean = filled(&"점심 약속을 금요일로 옮겨 줘 ".repeat(200));

    assert!(english > korean * 2, "{english} against {korean}");
}

fn picture(n: usize) -> Entry {
    Entry::ToolReturned {
        call: ToolCallId::new(format!("t{n}")),
        result: Ok(ToolOutput {
            text: String::from("a window"),
            attachments: vec![Attachment {
                path: format!("/shot-{n}.png"),
                size: 3,
                modified_ms: 1,
                image: Some(ImageFormat::Png),
                pc: None,
            }],
            waits_for_owner: false,
            next: None,
            running: None,
        }),
    }
}

#[test]
fn only_the_pictures_a_request_shows_weigh() {
    let some: Vec<Entry> = (0..MOST_PICTURES).map(picture).collect();
    let many: Vec<Entry> = (0..MOST_PICTURES * 2).map(picture).collect();
    let beside_words = |conversation: &[Entry]| {
        weights(conversation).iter().sum::<usize>() - conversation.iter().map(weight).sum::<usize>()
    };

    assert_eq!(beside_words(&some), MOST_PICTURES * PICTURE_TOKENS);
    assert_eq!(beside_words(&many), MOST_PICTURES * PICTURE_TOKENS);
    assert_eq!(weights(&many)[0], weight(&many[0]), "the oldest are named");
}
