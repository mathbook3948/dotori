use super::*;

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn a_dragged_topic_takes_the_place_it_is_over() {
    let mut drag = TopicDrag::new(String::from("a"), px(0.), ids(&["a", "b", "c", "d"]));

    assert!(!drag.over(0.2));
    assert!(drag.over(0.6));
    assert_eq!(drag.order, ids(&["b", "c", "a", "d"]));
    assert!(drag.over(7.));
    assert_eq!(drag.order, ids(&["b", "c", "d", "a"]));
    assert!(drag.over(-3.));
    assert_eq!(drag.order, ids(&["a", "b", "c", "d"]));
}

#[test]
fn a_topic_made_during_the_drag_shows_above_the_ones_being_ordered() {
    let topics: Vec<TopicInfo> = ["new", "a", "b"]
        .into_iter()
        .map(|id| TopicInfo {
            id: id.to_owned(),
            name: id.to_owned(),
            preview: None,
            last_at: None,
            unread: false,
            instructions: String::new(),
        })
        .collect();

    let shown: Vec<&str> = in_order(&topics, &ids(&["b", "gone", "a"]))
        .into_iter()
        .map(|topic| topic.id.as_str())
        .collect();

    assert_eq!(shown, ["new", "b", "a"]);
}
