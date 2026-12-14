use gpui::px;

use super::*;

fn reading_at(feed: &Feed, item_ix: usize) {
    feed.list.scroll_to(ListOffset {
        item_ix,
        offset_in_item: px(5.),
    });
}

fn top(feed: &Feed) -> usize {
    feed.list.logical_scroll_top().item_ix
}

#[test]
fn the_items_are_the_spacers_the_lines_and_the_card_in_order() {
    let feed = Feed::new();
    feed.hold(2, true);

    let items: Vec<Item> = (0..feed.items()).map(|n| feed.item(n)).collect();

    assert_eq!(
        items,
        [
            Item::Top,
            Item::Line(0),
            Item::Line(1),
            Item::Card,
            Item::Bottom
        ]
    );
    assert_eq!(feed.list.item_count(), feed.items());
}

#[test]
fn a_card_coming_and_going_leaves_the_place_being_read() {
    let feed = Feed::new();
    feed.hold(10, false);
    reading_at(&feed, 4);

    feed.hold(10, true);
    assert_eq!(top(&feed), 4);
    feed.hold(12, true);
    assert_eq!(top(&feed), 4, "new lines go in before the card");
    assert_eq!(feed.item(12), Item::Line(11));
    assert_eq!(feed.item(13), Item::Card);
    feed.hold(12, false);

    assert_eq!(top(&feed), 4);
    assert_eq!(feed.list.item_count(), feed.items());
}

#[test]
fn forgetting_starts_the_column_over() {
    let feed = Feed::new();
    feed.hold(10, true);
    reading_at(&feed, 4);

    feed.forget();

    assert_eq!(feed.items(), 2);
    assert_eq!(feed.list.item_count(), 2);
    assert_eq!(top(&feed), 0);
}
