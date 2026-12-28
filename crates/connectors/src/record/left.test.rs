use dotori_core::conversation::Entry;
use dotori_core::id::ChannelId;
use dotori_core::message::Address;
use dotori_core::message::Attachment;
use dotori_core::message::Content;
use dotori_core::message::Place;
use dotori_core::runtime::Left;

use crate::record::left::from_value;
use crate::record::left::to_value;
use crate::record::samples;

#[test]
fn a_turn_left_comes_out_as_it_went_in_with_its_files_on_the_pc_that_left_it() {
    let mut entries = samples::every_entry();
    if let Entry::Heard { message, .. } = &mut entries[0] {
        message.content = Content::with_attachments(
            "이것 봐",
            vec![Attachment {
                path: String::from("/home/me/report.pdf"),
                size: 2048,
                modified_ms: 1_700_000_000_000,
                image: None,
                pc: None,
            }],
        )
        .expect("a file");
    }
    let left = Left {
        topic: Some(String::from("work")),
        threads: vec![Address {
            channel: ChannelId::parse("app").expect("valid"),
            place: Place::new("owner"),
        }],
        entries,
    };

    let mut came = from_value(to_value(&left, "집 PC")).expect("reads");

    let mut on = Vec::new();
    for (came, went) in came.entries.iter_mut().zip(&left.entries) {
        if let Entry::Heard { message, .. } = came {
            on.extend(
                message
                    .content
                    .attachments()
                    .iter()
                    .filter_map(|file| file.pc.clone()),
            );
            assert!(came.is_same(went));
            *came = went.clone();
        }
    }
    assert_eq!(on, ["집 PC"]);
    assert_eq!(came, left);
}
