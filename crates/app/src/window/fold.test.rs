use gpui::Context;
use gpui::Render;
use gpui::TestAppContext;

use super::*;
use crate::window::motion::EXPAND;

struct Holder(Folding<u32>);

impl Render for Holder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0.settle(window, cx);
        div()
    }
}

fn settle(folding: &mut Folding<u32>, cx: &mut TestAppContext) {
    let held = std::mem::take(folding);
    let (view, cx) = cx.add_window_view(|_, _| Holder(held));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    *folding = view.update(cx, |view, _| std::mem::take(&mut view.0));
}

#[gpui::test]
fn opening_another_part_folds_the_first_shut_and_drops_it_once_shut(cx: &mut TestAppContext) {
    let mut folding = Folding::default();
    cx.update(|cx| folding.open_only("a", 1, cx));
    cx.executor().advance_clock(EXPAND.duration);
    cx.update(|cx| {
        assert_eq!(folding.find("a", cx).map(|a| a.shown()), Some(1.));
        folding.open_only("b", 2, cx);
        assert_eq!(folding.get(), Some(&2));
        let a = folding.find("a", cx).expect("the first part folds shut");
        assert!(!a.opens());
        assert_eq!(a.shown(), 1., "it starts from where it was");
        assert_eq!(folding.find("b", cx).map(|b| b.shown()), Some(0.));
    });

    cx.executor().advance_clock(EXPAND.duration / 2);
    settle(&mut folding, cx);
    cx.update(|cx| {
        let a = folding.find("a", cx).expect("still folding");
        assert!(a.shown() > 0. && a.shown() < 1., "{}", a.shown());
    });
    cx.executor().advance_clock(EXPAND.duration / 2);
    settle(&mut folding, cx);
    cx.update(|cx| {
        assert!(folding.find("a", cx).is_none(), "dropped once shut");
        assert_eq!(folding.find("b", cx).map(|b| b.shown()), Some(1.));
    });
}

#[gpui::test]
fn a_part_opened_again_while_it_folds_shut_turns_back_from_where_it_is(cx: &mut TestAppContext) {
    let mut folding = Folding::default();
    cx.update(|cx| folding.open_only("a", 1, cx));
    cx.executor().advance_clock(EXPAND.duration);
    cx.update(|cx| folding.close("a", cx));
    cx.executor().advance_clock(EXPAND.duration / 2);
    cx.update(|cx| {
        assert_eq!(
            folding.get(),
            None,
            "a part folding shut is not the open one"
        );
        let halfway = folding.find("a", cx).map(|a| a.shown()).expect("folding");
        folding.open_only("a", 7, cx);
        let a = folding.find("a", cx).expect("open again");
        assert!(a.opens());
        assert_eq!(a.shown(), halfway);
        assert_eq!(*a.item, 7, "it holds what it was opened with now");
    });
}

#[gpui::test]
fn a_held_part_waits_to_fold_out_and_keeps_what_it_held_when_taken_back(cx: &mut TestAppContext) {
    let mut folding = Folding::default();
    cx.update(|cx| {
        folding.open_only_held("a", || 1, cx);
        assert_eq!(folding.get(), Some(&1));
        assert_eq!(folding.find("a", cx).map(|a| a.shown()), Some(0.));
    });
    cx.executor().advance_clock(EXPAND.duration);
    cx.update(|cx| {
        assert_eq!(folding.find("a", cx).map(|a| a.shown()), Some(0.));
        folding.unfold("a", cx);
    });
    cx.executor().advance_clock(EXPAND.duration);
    cx.update(|cx| {
        assert_eq!(folding.find("a", cx).map(|a| a.shown()), Some(1.));
        folding.close("a", cx);
        folding.open_only_held("a", || 9, cx);
        assert_eq!(folding.get(), Some(&1));

        folding.open_only_held("b", || 2, cx);
        folding.close("b", cx);
        assert!(
            folding.find("b", cx).is_none(),
            "a part that never folded out has nothing to fold back in"
        );
    });
}

#[gpui::test]
fn parts_opened_beside_each_other_stay_open_together(cx: &mut TestAppContext) {
    let mut folding = Folding::default();
    cx.update(|cx| {
        folding.open("a", 1, cx);
        folding.open("b", 2, cx);
        assert!(folding.opens("a") && folding.opens("b"));
        folding.close("a", cx);
        assert!(!folding.opens("a") && folding.opens("b"));
        folding.close_all(cx);
        assert!(!folding.opens("b"));
    });
}

#[gpui::test]
fn a_part_follows_its_row_to_a_new_key(cx: &mut TestAppContext) {
    let mut folding = Folding::default();
    cx.update(|cx| {
        folding.open_only("row-2", 1, cx);
        folding.rekey("row-2", "row-1");
        assert!(folding.find("row-2", cx).is_none());
        assert!(folding.opens("row-1"));
    });
}
