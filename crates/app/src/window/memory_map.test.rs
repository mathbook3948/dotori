use std::cell::RefCell;
use std::rc::Rc;

use gpui::Modifiers;
use gpui::TestAppContext;

use super::*;
use crate::window::memory::shared;
use crate::window::memory::tests::seeded;

fn fact_node(view: &MapView, id: &str) -> usize {
    view.nodes_by_id[&fact_key(id)]
}

#[gpui::test]
fn the_graph_puts_a_fact_beside_what_it_is_about_and_comes_to_rest(cx: &mut TestAppContext) {
    let (home, id, root) = seeded("map");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert!(matches!(view.nodes[0], Node::Owner));
        let names: Vec<&str> = view
            .nodes
            .iter()
            .filter_map(|node| match node {
                Node::Entity { name, .. } => Some(name.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(names, ["민수"]);
        let fact = fact_node(view, &id);
        let joined: Vec<usize> = view
            .edges
            .iter()
            .filter(|edge| edge.fact == fact)
            .map(|edge| edge.to)
            .collect();
        assert_eq!(joined.len(), 1);
        assert_ne!(joined[0], 0, "a fact about someone is not the owner's");
        assert!(!view.settling);
        assert!(
            view.layout.is_still(),
            "a graph nobody touches does no work"
        );
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_click_on_a_fact_chooses_it_and_one_on_the_ground_chooses_none(cx: &mut TestAppContext) {
    let (home, id, root) = seeded("map-choose");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let heard = Rc::new(RefCell::new(Vec::new()));
    let heard_at = Rc::clone(&heard);
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, chose: &ChoseFact, _| {
            heard_at.borrow_mut().push(chose.0.clone());
        })
        .detach();
    });
    let (dot, ground) = view.read_with(cx, |view, _| {
        let dot = view.place(view.layout.at(fact_node(view, &id)));
        let corner = view.bounds.origin + point(px(4.), px(4.));
        (dot, corner)
    });
    cx.simulate_click(dot, Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.chosen_fact(), Some(id.clone()))
    });
    cx.simulate_click(ground, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*heard.borrow(), [Some(id.clone()), None]);
    let _ = std::fs::remove_dir_all(&root);
}
