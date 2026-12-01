use super::*;

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn fused_lists_put_items_high_in_both_first() {
    assert_eq!(
        fuse(&[list(&["1", "2", "3"]), list(&["3", "4", "1"])], 3),
        list(&["1", "3", "2"])
    );
    assert_eq!(fuse(&[list(&[]), list(&["7", "8"])], 1), list(&["7"]));
}
