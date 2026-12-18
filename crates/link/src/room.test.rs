use super::*;

#[test]
fn a_room_reads_back_as_it_was_written() {
    for room in [
        RoomName::Direct,
        RoomName::Shared {
            group: Some(String::from("Home")),
            name: String::from("#ideas"),
            thread: Some(Thread::Titled {
                title: String::from("Trip plans"),
            }),
        },
        RoomName::Shared {
            group: None,
            name: String::from("Family"),
            thread: Some(Thread::Untitled),
        },
    ] {
        let line = serde_json::to_string(&room).expect("written");
        assert_eq!(serde_json::from_str::<RoomName>(&line).expect("read"), room);
    }
}
