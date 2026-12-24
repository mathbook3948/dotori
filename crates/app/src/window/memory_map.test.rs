use std::cell::RefCell;
use std::rc::Rc;

use dotori_memory::MemoryMap;
use gpui::AssetSource;
use gpui::Modifiers;
use gpui::ScrollDelta;
use gpui::TestAppContext;
use gpui::VisualTestContext;
use gpui::point;
use gpui::px;
use gpui::size;

use super::*;
use crate::window::map_layout::CLEAR_FROM;
use crate::window::memory::shared;
use crate::window::memory::tests::seeded;
use crate::words::words;

fn fact_node(view: &MapView, id: &str) -> usize {
    view.nodes_by_id[&fact_key(id)]
}

#[gpui::test]
fn the_graph_puts_a_fact_beside_what_it_is_about(cx: &mut TestAppContext) {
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
        assert_eq!(view.layout.len(), view.nodes.len());
        assert!(view.layout.at(fact).distance(view.layout.at(joined[0])) < 60.);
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

fn two_facts(name: &str) -> (crate::home::Home, String, String, std::path::PathBuf) {
    let (home, root) = crate::window::memory::tests::recorded(name);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let person = |name: &str| dotori_memory::EntityName {
        kind: String::from("person"),
        name: String::from(name),
    };
    let (older, newer) = runtime.block_on(async {
        let writer = Memory::new(dotori_memory::MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: false,
        });
        let fact = |text: &str, about, mentions| dotori_memory::NewFact {
            text: String::from(text),
            valid_from_ms: 1_000,
            source: dotori_memory::FactSource::Told,
            about,
            mentions,
            evidence: vec![String::from("r0001")],
            style: 0,
        };
        let older = writer
            .add_fact(fact("민수는 부산에 산다", vec![person("민수")], vec![]))
            .await
            .expect("added");
        // ast-grep-ignore: window-tests-move-the-clock
        std::thread::sleep(std::time::Duration::from_millis(3));
        let newer = writer
            .add_fact(fact(
                "지수는 민수의 동생이다",
                vec![person("지수")],
                vec![person("민수")],
            ))
            .await
            .expect("added");
        (older, newer)
    });
    drop(runtime);
    (home, older, newer, root)
}

#[gpui::test]
fn reading_the_newest_facts_again_keeps_what_the_owner_brought_in(cx: &mut TestAppContext) {
    let (home, older, newer, root) = two_facts("map-keep");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        let mut view = MapView::new(memory, cx);
        view.latest = 1;
        view.load(None, cx);
        view
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    let minsu = view.read_with(cx, |view, _| {
        assert!(view.nodes_by_id.contains_key(&fact_key(&newer)));
        assert!(!view.nodes_by_id.contains_key(&fact_key(&older)));
        view.nodes
            .iter()
            .position(|node| matches!(node, Node::Entity { name, .. } if name.as_ref() == "민수"))
            .expect("민수")
    });
    view.update(cx, |view, cx| view.expand(minsu, cx));
    cx.run_until_parked();
    let spots = view.read_with(cx, |view, _| {
        assert!(view.nodes_by_id.contains_key(&fact_key(&older)));
        (0..view.layout.len())
            .map(|n| view.layout.at(n))
            .collect::<Vec<_>>()
    });

    view.update(cx, |view, cx| view.load(None, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            view.nodes_by_id.contains_key(&fact_key(&older)),
            "a fact out of the newest is not gone"
        );
        assert_eq!(view.layout.len(), spots.len());
    });
    let _ = std::fs::remove_dir_all(&root);
}

fn opened_on_newest<'a>(
    cx: &'a mut TestAppContext,
    home: &crate::home::Home,
) -> (Entity<MapView>, &'a mut VisualTestContext, usize) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(home, cx);
        let mut view = MapView::new(memory, cx);
        view.latest = 1;
        view.load(None, cx);
        view
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    let minsu = view.read_with(cx, |view, _| {
        view.nodes
            .iter()
            .position(|node| matches!(node, Node::Entity { name, .. } if name.as_ref() == "민수"))
            .expect("민수")
    });
    (view, cx, minsu)
}

#[gpui::test]
fn a_refresh_while_a_subject_opens_keeps_what_it_brings_in(cx: &mut TestAppContext) {
    let (home, older, _, root) = two_facts("map-overlap");
    let (view, cx, minsu) = opened_on_newest(cx, &home);
    view.update(cx, |view, cx| {
        view.expand(minsu, cx);
        view.load(None, cx);
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| view.load(None, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.nodes_by_id.contains_key(&fact_key(&older)));
        assert_eq!(view.layout.len(), view.nodes.len());
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_subject_that_opens_after_a_new_search_is_let_go(cx: &mut TestAppContext) {
    let (home, older, _, root) = two_facts("map-reset");
    let (view, cx, minsu) = opened_on_newest(cx, &home);
    view.update(cx, |view, cx| {
        view.load(Some(String::from("없는 말")), cx);
        view.expand(minsu, cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.nodes_by_id.contains_key(&fact_key(&older)));
        assert_eq!(view.layout.len(), view.nodes.len());
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_fact_no_longer_in_memory_leaves_with_nothing_else_moved(cx: &mut TestAppContext) {
    let (home, _, newer, root) = two_facts("map-gone");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        let minsu = view
            .nodes
            .iter()
            .find_map(|node| match node {
                Node::Entity { id, name, .. } if name.as_ref() == "민수" => Some(id.clone()),
                _ => None,
            })
            .expect("민수");
        view.take(
            MemoryMap {
                facts: vec![dotori_memory::MapFact {
                    id: String::from("gone"),
                    text: String::from("지워진 기억"),
                }],
                entities: Vec::new(),
                links: vec![dotori_memory::MapLink {
                    fact: String::from("gone"),
                    entity: minsu,
                    naming: Naming::About,
                }],
                groups: Vec::new(),
            },
            cx,
        );
    });
    cx.run_until_parked();
    let (before, newer_at) = view.read_with(cx, |view, _| {
        assert!(view.nodes_by_id.contains_key(&fact_key("gone")));
        let n = fact_node(view, &newer);
        (view.layout.at(n), n)
    });
    view.update(cx, |view, cx| view.load(None, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.nodes_by_id.contains_key(&fact_key("gone")));
        let n = fact_node(view, &newer);
        assert!(n <= newer_at);
        assert!(
            view.layout.at(n).distance(before) < 40.,
            "the rest stays near where it was"
        );
        for edge in &view.edges {
            assert!(matches!(view.nodes[edge.fact], Node::Fact { .. }));
        }
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_chosen_fact_no_longer_in_memory_is_let_go_and_said_so(cx: &mut TestAppContext) {
    let (home, _, _, root) = two_facts("map-chosen-gone");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.take(
            MemoryMap {
                facts: vec![dotori_memory::MapFact {
                    id: String::from("gone"),
                    text: String::from("지워진 기억"),
                }],
                entities: Vec::new(),
                links: Vec::new(),
                groups: Vec::new(),
            },
            cx,
        );
        view.pick_fact("gone", cx);
    });
    cx.run_until_parked();
    let heard = Rc::new(RefCell::new(Vec::new()));
    let heard_at = Rc::clone(&heard);
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, chose: &ChoseFact, _| {
            heard_at.borrow_mut().push(chose.0.clone());
        })
        .detach();
    });

    view.update(cx, |view, cx| view.load(None, cx));
    cx.run_until_parked();

    view.read_with(cx, |view, _| assert_eq!(view.chosen_fact(), None));
    assert_eq!(*heard.borrow(), [None]);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_search_shows_what_it_found_with_the_facts_around_it(cx: &mut TestAppContext) {
    let (home, older, newer, root) = two_facts("map-search");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    view.update(cx, |view, cx| view.load(Some(String::from("부산")), cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let found = view.found.as_ref().expect("a search");
        assert!(found.contains(&older));
        assert!(!found.contains(&newer));
        assert!(
            view.nodes_by_id.contains_key(&fact_key(&newer)),
            "a fact naming what the found fact is about comes along"
        );
    });
    view.update(cx, |view, cx| view.load(None, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert!(view.found.is_none()));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_person_place_or_thing_carries_its_own_drawn_icon(cx: &mut TestAppContext) {
    let (home, _, root) = seeded("map-icons");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    let theme = cx.update(|window, _| Theme::of(window));

    let icons: Vec<&str> = view.read_with(cx, |view, _| {
        view.scene(&theme)
            .dots
            .iter()
            .filter_map(|dot| dot.icon.map(|(icon, _)| icon))
            .collect()
    });
    assert_eq!(icons, [PERSON_ICON], "only 민수, a person, carries an icon");
    let kinds = [
        Kind::Person.icon(false),
        Kind::Place.icon(false),
        Kind::Thing.icon(false),
        Kind::Thing.icon(true),
    ];
    assert_eq!(kinds.iter().collect::<HashSet<_>>().len(), 4);
    for icon in kinds {
        assert!(
            crate::window::icons::Assets.load(icon).unwrap().is_some(),
            "{icon} is drawn from the windows' own images"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_owner_stands_in_the_middle_even_with_no_fact_about_them(cx: &mut TestAppContext) {
    let (home, id, root) = seeded("map-owner");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    let theme = cx.update(|window, _| Theme::of(window));

    view.read_with(cx, |view, _| {
        let fact = fact_node(view, &id);
        assert!(
            view.edges
                .iter()
                .all(|edge| edge.fact != fact || edge.to != 0),
            "the only fact is about 민수, not the owner"
        );
        let scene = view.scene(&theme);
        let me = scene
            .labels
            .iter()
            .find(|label| label.text.as_ref() == words().memory.me)
            .expect("the owner is drawn");
        assert_eq!(me.at, view.place(view.layout.at(0)));
        assert_eq!(
            view.layout.at(0),
            Spot::default(),
            "the owner holds the middle"
        );
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_subject_icon_stands_out_from_its_circle_in_every_theme_and_look() {
    for (name, light, dark) in crate::window::themes::THEMES {
        for (look, theme) in [("light", light), ("dark", dark)] {
            for kind in [Kind::Person, Kind::Place, Kind::Thing] {
                let fill = kind.ink(&theme);
                let ratio = crate::window::figure::contrast(theme.on(fill), fill);
                assert!(ratio >= 3., "{name} {look} {kind:?}: {ratio}");
            }
        }
    }
}

#[gpui::test]
fn a_subject_zoomed_far_out_draws_no_icon(cx: &mut TestAppContext) {
    let (home, _, root) = seeded("map-icons-far");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    let theme = cx.update(|window, _| Theme::of(window));

    let drawn = view.update(cx, |view, _| {
        view.following = false;
        view.camera.scale = CLEAR_FROM;
        view.scene(&theme)
            .dots
            .iter()
            .filter(|dot| dot.icon.is_some())
            .count()
    });
    assert_eq!(drawn, 0);
    let _ = std::fs::remove_dir_all(&root);
}

fn turned(
    cx: &mut TestAppContext,
    name: &str,
    delta: ScrollDelta,
    modifiers: Modifiers,
) -> (f32, f32) {
    let (home, _, root) = seeded(name);
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let (before, middle) = view.read_with(cx, |view, _| (view.camera.scale, view.bounds.center()));
    cx.simulate_event(ScrollWheelEvent {
        position: middle,
        delta,
        modifiers,
        ..Default::default()
    });
    cx.run_until_parked();
    let after = view.read_with(cx, |view, _| view.camera.scale);
    let _ = std::fs::remove_dir_all(&root);
    (before, after)
}

#[gpui::test]
fn a_wheel_turned_away_with_ctrl_zooms_in_like_other_apps(cx: &mut TestAppContext) {
    let (before, after) = turned(
        cx,
        "map-wheel-in",
        ScrollDelta::Lines(point(0., 1.)),
        Modifiers::control(),
    );
    assert!(after > before, "{before} -> {after}");
}

#[gpui::test]
fn a_wheel_turned_toward_the_person_with_cmd_zooms_out(cx: &mut TestAppContext) {
    let (before, after) = turned(
        cx,
        "map-wheel-out",
        ScrollDelta::Pixels(point(px(0.), px(-40.))),
        Modifiers::secondary_key(),
    );
    assert!(after < before, "{before} -> {after}");
}

#[gpui::test]
fn resizing_the_window_a_little_keeps_the_map_where_it_is(cx: &mut TestAppContext) {
    let (home, id, root) = seeded("map-resize");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let (fact, before) = view.read_with(cx, |view, _| {
        let fact = fact_node(view, &id);
        (fact, view.layout.at(fact))
    });
    view.update(cx, |view, _| view.layout.shift(fact, 40., 0., &[]));
    cx.simulate_resize(size(px(900.), px(650.)));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.layout.at(fact), Spot::new(before.x + 40., before.y));
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_owners_pcs_gather_around_one_node_that_goes_with_the_last_pc(cx: &mut TestAppContext) {
    let (home, _, root) = seeded("map-pcs");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.run_until_parked();
    let pc = |id: &str, name: &str| dotori_memory::MapEntity {
        id: id.to_owned(),
        kind: String::from("thing"),
        name: name.to_owned(),
        pc: true,
        aliases: Vec::new(),
        groups: Vec::new(),
        part_of: Vec::new(),
    };
    let fact = |id: &str| dotori_memory::MapFact {
        id: id.to_owned(),
        text: String::from("PC에 Rust를 설치했다"),
    };
    let about = |fact: &str, entity: &str| dotori_memory::MapLink {
        fact: fact.to_owned(),
        entity: entity.to_owned(),
        naming: Naming::About,
    };
    view.update(cx, |view, cx| {
        view.take(
            MemoryMap {
                facts: vec![fact("on-desk"), fact("on-laptop")],
                entities: vec![pc("desk", "DESKTOP-7Q2"), pc("laptop", "MacBook")],
                links: vec![about("on-desk", "desk"), about("on-laptop", "laptop")],
                groups: Vec::new(),
            },
            cx,
        );
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let hubs: Vec<usize> = (0..view.nodes.len())
            .filter(|n| matches!(view.nodes[*n], Node::Pcs))
            .collect();
        assert_eq!(hubs.len(), 1);
        let entity = |id: &str| view.nodes_by_id[&entity_key(id)];
        let hub = hubs[0];
        let mut expected = vec![(0, hub)];
        for pc in [entity("desk"), entity("laptop")] {
            expected.push((hub.min(pc), hub.max(pc)));
        }
        assert_eq!(
            view.pc_ties(),
            expected,
            "the PCs meet at one node tied to the owner"
        );
    });

    view.update(cx, |view, cx| {
        view.drop_gone(&HashSet::from([String::from("on-desk")]), cx);
    });
    view.read_with(cx, |view, _| {
        assert_eq!(view.pc_ties().len(), 2, "one PC is still on the graph");
    });
    view.update(cx, |view, cx| {
        view.drop_gone(&HashSet::from([String::from("on-laptop")]), cx);
    });
    view.read_with(cx, |view, _| {
        assert!(!view.nodes.iter().any(|node| matches!(node, Node::Pcs)));
        assert!(view.pc_ties().is_empty());
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_group_gathers_its_members_and_goes_with_the_last_of_them(cx: &mut TestAppContext) {
    let (home, _, root) = seeded("map-groups");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.run_until_parked();
    let person = |id: &str, name: &str, groups: &[&str]| dotori_memory::MapEntity {
        id: id.to_owned(),
        kind: String::from("person"),
        name: name.to_owned(),
        pc: false,
        aliases: Vec::new(),
        groups: groups.iter().map(|group| (*group).to_owned()).collect(),
        part_of: Vec::new(),
    };
    let fact = |id: &str| dotori_memory::MapFact {
        id: id.to_owned(),
        text: String::from("부산에 산다"),
    };
    let about = |fact: &str, entity: &str| dotori_memory::MapLink {
        fact: fact.to_owned(),
        entity: entity.to_owned(),
        naming: Naming::About,
    };
    view.update(cx, |view, cx| {
        view.take(
            MemoryMap {
                facts: vec![fact("on-mom"), fact("on-dad"), fact("on-friend")],
                entities: vec![
                    person("mom", "엄마", &["가족"]),
                    person("dad", "아빠", &["가족", "낚시 모임"]),
                    person("friend", "민수", &[]),
                ],
                links: vec![
                    about("on-mom", "mom"),
                    about("on-dad", "dad"),
                    about("on-friend", "friend"),
                ],
                groups: Vec::new(),
            },
            cx,
        );
    });
    cx.run_until_parked();
    let group = |view: &MapView, name: &str| {
        view.nodes.iter().position(
            |node| matches!(node, Node::Group { name: shown, .. } if shown.as_ref() == name),
        )
    };
    view.read_with(cx, |view, _| {
        let entity = |id: &str| view.nodes_by_id[&entity_key(id)];
        let family = group(view, "가족").expect("the family");
        let fishing = group(view, "낚시 모임").expect("the club");
        let tie = |a: usize, b: usize| (a.min(b), a.max(b));
        let ties = view.group_ties();
        for expected in [
            (0, family),
            tie(family, entity("mom")),
            tie(family, entity("dad")),
            (0, fishing),
            tie(fishing, entity("dad")),
        ] {
            assert!(ties.contains(&expected), "{expected:?} in {ties:?}");
        }
        assert_eq!(ties.len(), 5, "no one else joins a group");
    });

    let told = Rc::new(RefCell::new(None));
    let told_at = Rc::clone(&told);
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, chose: &ChoseGroup, _| {
            *told_at.borrow_mut() = chose.0.clone();
        })
        .detach();
    });
    view.update(cx, |view, cx| view.choose_group("가족", cx));
    view.update(cx, |view, cx| {
        view.rename([person("dad", "아빠", &["낚시 모임"])].iter());
        view.take(MemoryMap::default(), cx);
    });
    let members = |told: &Option<GroupPicked>| {
        told.as_ref().map(|group| {
            group
                .members
                .iter()
                .map(|(id, _)| id.clone())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        members(&told.borrow()),
        Some(vec![String::from("mom")]),
        "the chosen group's panel hears who is left in it"
    );
    view.update(cx, |view, cx| {
        view.rename([person("dad", "아빠", &["가족", "낚시 모임"])].iter());
        view.take(MemoryMap::default(), cx);
        view.choose_fact(None, cx);
    });

    view.update(cx, |view, cx| {
        view.drop_gone(&HashSet::from([String::from("on-dad")]), cx);
    });
    view.read_with(cx, |view, _| {
        assert!(group(view, "가족").is_some(), "mom is still in it");
        assert!(group(view, "낚시 모임").is_none());
    });
    view.update(cx, |view, cx| {
        view.rename([person("mom", "엄마", &[])].iter());
        view.drop_gone(&HashSet::new(), cx);
        view.take(MemoryMap::default(), cx);
    });
    view.read_with(cx, |view, _| {
        assert!(group(view, "가족").is_none(), "the last member left");
        assert!(view.group_ties().is_empty());
    });
    let _ = std::fs::remove_dir_all(&root);
}

fn opened_map<'a>(
    name: &str,
    cx: &'a mut TestAppContext,
) -> (
    Entity<MapView>,
    &'a mut VisualTestContext,
    String,
    std::path::PathBuf,
) {
    let (home, id, root) = seeded(name);
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    (view, cx, id, root)
}

fn subject_node(view: &MapView, name: &str) -> usize {
    view.nodes
        .iter()
        .position(|node| matches!(node, Node::Entity { name: shown, .. } if shown.as_ref() == name))
        .expect(name)
}

#[gpui::test]
fn a_click_on_a_subject_chooses_it_with_the_facts_shown_beside_it(cx: &mut TestAppContext) {
    let (view, cx, id, root) = opened_map("map-subject", cx);
    let heard = Rc::new(RefCell::new(Vec::new()));
    let heard_at = Rc::clone(&heard);
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, chose: &ChoseEntity, _| {
            heard_at.borrow_mut().push(chose.0.clone());
        })
        .detach();
    });
    let circle = view.read_with(cx, |view, _| {
        view.place(view.layout.at(subject_node(view, "민수")))
    });
    cx.simulate_click(circle, Modifiers::none());
    cx.run_until_parked();
    let heard = heard.borrow();
    let named = heard
        .last()
        .cloned()
        .flatten()
        .expect("the subject is chosen");
    assert_eq!(named.name.as_ref(), "민수");
    assert!(named.aliases.is_empty());
    assert_eq!(
        named.facts,
        [(id.clone(), SharedString::from("민수는 부산에 살아요"))]
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_hand_that_shakes_a_little_while_clicking_still_clicks(cx: &mut TestAppContext) {
    let (view, cx, id, root) = opened_map("map-shake", cx);
    let (dot, at) = view.read_with(cx, |view, _| {
        let node = fact_node(view, &id);
        (view.place(view.layout.at(node)), view.layout.at(node))
    });
    let shaken = dot + point(px(2.), px(1.));
    cx.simulate_mouse_down(dot, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(shaken, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(shaken, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.chosen_fact(), Some(id.clone()));
        assert_eq!(view.layout.at(fact_node(view, &id)), at, "nothing moved");
    });

    let pulled = dot + point(px(40.), px(0.));
    cx.simulate_mouse_down(dot, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(pulled, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(pulled, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_ne!(
            view.layout.at(fact_node(view, &id)),
            at,
            "a real drag moves it"
        );
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_panel_opening_beside_a_chosen_subject_keeps_the_map_and_the_subject_in_view(
    cx: &mut TestAppContext,
) {
    let (view, cx, _, root) = opened_map("map-keep", cx);
    let (subject, before) = view.read_with(cx, |view, _| {
        let subject = subject_node(view, "민수");
        let spots: Vec<Spot> = (0..view.layout.len()).map(|n| view.layout.at(n)).collect();
        (subject, spots)
    });
    view.update(cx, |view, cx| {
        view.following = false;
        view.camera.middle = Spot::new(-400., -400.);
        view.choose(Some(subject), cx);
    });
    cx.simulate_resize(size(px(520.), px(640.)));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let after: Vec<Spot> = (0..view.layout.len()).map(|n| view.layout.at(n)).collect();
        assert_eq!(after, before, "nothing is laid out again");
        assert!(view.bounds.contains(&view.place(view.layout.at(subject))));
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_dragged_node_keeps_where_the_hand_holds_it(cx: &mut TestAppContext) {
    let (view, cx, _, root) = opened_map("map-hold", cx);
    let (node, held, before) = view.read_with(cx, |view, _| {
        let node = subject_node(view, "민수");
        let middle = view.place(view.layout.at(node));
        (node, middle + point(px(6.), px(0.)), view.layout.at(node))
    });
    let to = held + point(px(30.), px(20.));
    cx.simulate_mouse_down(held, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let unit = view.unit();
        let after = view.layout.at(node);
        assert!((after.x - before.x - 30. / unit).abs() < 0.01);
        assert!((after.y - before.y - 20. / unit).abs() < 0.01);
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_graph_fits_the_view_again_when_new_things_rearrange_it(cx: &mut TestAppContext) {
    let (view, cx, _, root) = opened_map("map-refit", cx);
    view.update(cx, |view, cx| {
        view.choose_named("민수", cx);
        view.following = false;
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            !view.following,
            "a click alone keeps the camera where it is"
        );
    });

    view.update(cx, |view, cx| {
        view.take(
            MemoryMap {
                facts: vec![dotori_memory::MapFact {
                    id: String::from("on-friend"),
                    text: String::from("서연은 판교에 다닌다"),
                }],
                entities: vec![dotori_memory::MapEntity {
                    id: String::from("friend"),
                    kind: String::from("person"),
                    name: String::from("서연"),
                    pc: false,
                    aliases: Vec::new(),
                    groups: Vec::new(),
                    part_of: Vec::new(),
                }],
                links: vec![dotori_memory::MapLink {
                    fact: String::from("on-friend"),
                    entity: String::from("friend"),
                    naming: Naming::About,
                }],
                groups: Vec::new(),
            },
            cx,
        );
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            view.following,
            "a graph laid out anew is fitted, not seen through the old camera"
        );
        for n in 0..view.nodes.len() {
            let at = view.place(view.layout.at(n));
            assert!(view.bounds.contains(&at), "node {n} at {at:?} is in view");
        }
    });

    let zoom = cx.debug_bounds("map-zoom-in").expect("the zoom button");
    cx.simulate_click(zoom.center(), Modifiers::none());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.chosen.is_some(), "zooming keeps what is chosen");
    });
    let steered = view.update(cx, |view, cx| {
        view.take(
            MemoryMap {
                facts: vec![dotori_memory::MapFact {
                    id: String::from("on-teacher"),
                    text: String::from("김 선생님은 수학을 가르친다"),
                }],
                entities: vec![dotori_memory::MapEntity {
                    id: String::from("teacher"),
                    kind: String::from("person"),
                    name: String::from("김 선생님"),
                    pc: false,
                    aliases: Vec::new(),
                    groups: Vec::new(),
                    part_of: Vec::new(),
                }],
                links: vec![dotori_memory::MapLink {
                    fact: String::from("on-teacher"),
                    entity: String::from("teacher"),
                    naming: Naming::About,
                }],
                groups: Vec::new(),
            },
            cx,
        );
        view.camera.scale
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.following, "a camera the owner moved stays theirs");
        assert!((view.camera.scale - steered).abs() < f32::EPSILON);
    });

    view.update(cx, |view, cx| {
        view.choose_fact(None, cx);
        view.take(
            MemoryMap {
                facts: vec![dotori_memory::MapFact {
                    id: String::from("on-cousin"),
                    text: String::from("사촌은 대전에 산다"),
                }],
                entities: vec![dotori_memory::MapEntity {
                    id: String::from("cousin"),
                    kind: String::from("person"),
                    name: String::from("사촌"),
                    pc: false,
                    aliases: Vec::new(),
                    groups: Vec::new(),
                    part_of: Vec::new(),
                }],
                links: vec![dotori_memory::MapLink {
                    fact: String::from("on-cousin"),
                    entity: String::from("cousin"),
                    naming: Naming::About,
                }],
                groups: Vec::new(),
            },
            cx,
        );
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            view.following,
            "with nothing chosen to keep in view, a moved camera is fitted again"
        );
    });
    let _ = std::fs::remove_dir_all(&root);
}

fn crowded(subjects: usize) -> MemoryMap {
    let mut map = MemoryMap {
        facts: Vec::new(),
        entities: Vec::new(),
        links: Vec::new(),
        groups: Vec::new(),
    };
    for n in 0..subjects {
        map.entities.push(dotori_memory::MapEntity {
            id: format!("subject-{n}"),
            kind: String::from("thing"),
            name: format!("Made-up subject {n}"),
            pc: false,
            aliases: Vec::new(),
            groups: Vec::new(),
            part_of: Vec::new(),
        });
        map.facts.push(dotori_memory::MapFact {
            id: format!("mine-{n}"),
            text: format!("I keep subject {n}"),
        });
        map.links.push(dotori_memory::MapLink {
            fact: format!("mine-{n}"),
            entity: format!("subject-{n}"),
            naming: Naming::Mentions,
        });
        map.facts.push(dotori_memory::MapFact {
            id: format!("on-{n}"),
            text: format!("Subject {n} is made up"),
        });
        map.links.push(dotori_memory::MapLink {
            fact: format!("on-{n}"),
            entity: format!("subject-{n}"),
            naming: Naming::About,
        });
    }
    map
}

fn crowded_map<'a>(
    name: &str,
    cx: &'a mut TestAppContext,
) -> (
    Entity<MapView>,
    &'a mut VisualTestContext,
    std::path::PathBuf,
) {
    let (view, cx, _, root) = opened_map(name, cx);
    view.update(cx, |view, cx| view.take(crowded(90), cx));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    (view, cx, root)
}

fn all_in_view(view: &MapView) -> bool {
    (0..view.nodes.len()).all(|n| view.bounds.contains(&view.place(view.layout.at(n))))
}

#[gpui::test]
fn a_graph_too_big_for_the_view_is_still_fitted_whole(cx: &mut TestAppContext) {
    let (view, cx, root) = crowded_map("map-crowded-fit", cx);
    view.read_with(cx, |view, _| {
        assert!(view.following);
        assert!(
            view.camera.scale < CLEAR_FROM,
            "the test needs a graph that does not fit at {CLEAR_FROM}: {}",
            view.camera.scale
        );
        assert!(all_in_view(view), "fitted at {}", view.camera.scale);
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_button_and_the_wheel_both_zoom_out_until_the_whole_graph_shows(cx: &mut TestAppContext) {
    let (view, cx, root) = crowded_map("map-crowded-out", cx);
    let whole = view.read_with(cx, |view, _| view.camera.scale);
    let zoom_in = cx.debug_bounds("map-zoom-in").expect("the zoom in button");
    let zoom_out = cx
        .debug_bounds("map-zoom-out")
        .expect("the zoom out button");
    let closer = |cx: &mut VisualTestContext| {
        for _ in 0..12 {
            cx.simulate_click(zoom_in.center(), Modifiers::none());
        }
        cx.run_until_parked();
    };

    closer(cx);
    for _ in 0..40 {
        cx.simulate_click(zoom_out.center(), Modifiers::none());
    }
    cx.run_until_parked();
    let by_button = view.read_with(cx, |view, _| {
        assert!(all_in_view(view), "seen at {}", view.camera.scale);
        view.camera.scale
    });
    assert!(
        (by_button - whole).abs() < 0.001,
        "the button stops at {by_button}, the whole graph shows at {whole}"
    );

    closer(cx);
    let middle = view.read_with(cx, |view, _| view.bounds.center());
    for _ in 0..40 {
        cx.simulate_event(ScrollWheelEvent {
            position: middle,
            delta: ScrollDelta::Pixels(point(px(0.), px(-120.))),
            modifiers: Modifiers::secondary_key(),
            ..Default::default()
        });
    }
    cx.run_until_parked();
    let by_wheel = view.read_with(cx, |view, _| {
        assert!(all_in_view(view), "seen at {}", view.camera.scale);
        view.camera.scale
    });
    assert!(
        (by_wheel - whole).abs() < 0.001,
        "the wheel stops at {by_wheel}, the whole graph shows at {whole}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn no_name_covers_another_however_far_out_the_graph_is_seen(cx: &mut TestAppContext) {
    let (view, cx, root) = crowded_map("map-crowded-names", cx);
    let whole = view.read_with(cx, |view, _| view.camera.scale);
    for scale in [whole, (whole + CLEAR_FROM) / 2., CLEAR_FROM, 1.] {
        let names: Vec<_> = view.update(cx, |view, _| {
            view.following = false;
            view.camera.scale = scale;
            view.names()
                .into_iter()
                .enumerate()
                .filter_map(|(n, name)| Some((n, name?)))
                .collect()
        });
        assert!(names.len() > 1, "some names are drawn at {scale}");
        for (n, (name, covers)) in names.iter().enumerate() {
            for (other, under) in &names[..n] {
                assert!(
                    !covers.intersects(under),
                    "at {scale}, the name of node {name} covers that of node {other}"
                );
            }
        }
    }
    let shown = |scale: f32, cx: &mut VisualTestContext| {
        view.update(cx, |view, _| {
            view.camera.scale = scale;
            view.names().into_iter().flatten().count()
        })
    };
    assert!(
        shown(whole, cx) < shown(CLEAR_FROM, cx),
        "fewer names fit on the whole graph than up close"
    );
    let subjects = view.read_with(cx, |view, _| {
        view.nodes
            .iter()
            .filter(|node| matches!(node, Node::Entity { .. }))
            .count()
    });
    assert_eq!(
        shown(CLEAR_FROM, cx),
        subjects,
        "every subject is named from {CLEAR_FROM}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_name_under_the_pointer_shows_even_where_names_are_left_out(cx: &mut TestAppContext) {
    let (view, cx, root) = crowded_map("map-crowded-hover", cx);
    let theme = cx.update(|window, _| Theme::of(window));
    let hidden = view.update(cx, |view, _| {
        let shown: HashSet<SharedString> = view
            .scene(&theme)
            .labels
            .iter()
            .map(|label| label.text.clone())
            .collect();
        view.nodes
            .iter()
            .position(|node| matches!(node, Node::Entity { name, .. } if !shown.contains(name)))
            .expect("a name is left out on the whole graph")
    });
    let (name, drawn) = view.update(cx, |view, _| {
        view.hovered = Some(hidden);
        let Node::Entity { name, .. } = &view.nodes[hidden] else {
            unreachable!()
        };
        let drawn = view
            .scene(&theme)
            .labels
            .iter()
            .any(|label| &label.text == name);
        (name.clone(), drawn)
    });
    assert!(drawn, "{name} shows under the pointer");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_part_is_tied_to_its_whole_which_stays_while_the_part_does(cx: &mut TestAppContext) {
    let (home, _, root) = seeded("map-parts");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let memory = shared(&home, cx);
        MapView::new(memory, cx)
    });
    cx.run_until_parked();
    let body = |id: &str, name: &str, part_of: &[&str]| dotori_memory::MapEntity {
        id: id.to_owned(),
        kind: String::from("organization"),
        name: name.to_owned(),
        pc: false,
        aliases: Vec::new(),
        groups: Vec::new(),
        part_of: part_of.iter().map(|whole| (*whole).to_owned()).collect(),
    };
    let map = |part_of: &[&str]| MemoryMap {
        facts: vec![dotori_memory::MapFact {
            id: String::from("on-team"),
            text: String::from("플랫폼 2팀 회의는 월요일이다"),
        }],
        entities: vec![
            body("team", "플랫폼 2팀", part_of),
            body("company", "해솔전자", &[]),
        ],
        links: vec![dotori_memory::MapLink {
            fact: String::from("on-team"),
            entity: String::from("team"),
            naming: Naming::About,
        }],
        groups: Vec::new(),
    };
    view.update(cx, |view, cx| view.take(map(&["company"]), cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let (team, company) = (
            view.nodes_by_id[&entity_key("team")],
            view.nodes_by_id[&entity_key("company")],
        );
        assert_eq!(view.part_ties(), [(team.min(company), team.max(company))]);
    });

    view.update(cx, |view, cx| {
        view.drop_gone(&HashSet::new(), cx);
        assert!(
            view.nodes_by_id.contains_key(&entity_key("company")),
            "a whole no fact shown names stays with its part"
        );
        view.keep_wholes(&map(&[]));
        view.drop_gone(&HashSet::new(), cx);
    });
    view.read_with(cx, |view, _| {
        assert!(view.part_ties().is_empty());
        assert!(view.nodes_by_id.contains_key(&entity_key("team")));
        assert!(
            !view.nodes_by_id.contains_key(&entity_key("company")),
            "untied, it goes"
        );
    });
    let _ = std::fs::remove_dir_all(&root);
}
