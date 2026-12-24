//! The memory as a graph: the owner in the middle, the people, places and things dotori knows
//! around, and the facts between them as small dots. The owner drags a node to move it, drags
//! the background or turns the wheel to look around, and zooms with the wheel and Ctrl or Cmd.
//! The owner's PCs gather around one more node of their own, tied to the owner.
//! A double click on a person, place or thing brings in more of its facts. Choosing a fact tells
//! the memory page, which shows it beside the graph.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;

use dotori_memory::MapEntity;
use dotori_memory::Memory;
use dotori_memory::Naming;
use gpui::App;
use gpui::Bounds;
use gpui::Context;
use gpui::Entity;
use gpui::EventEmitter;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::MouseMoveEvent;
use gpui::MouseUpEvent;
use gpui::Pixels;
use gpui::Point;
use gpui::Rgba;
use gpui::ScrollWheelEvent;
use gpui::SharedString;
use gpui::Window;
use gpui::canvas;
use gpui::div;
use gpui::prelude::*;

use crate::window::icons::BOX_ICON;
use crate::window::icons::BUILDING_ICON;
use crate::window::icons::PERSON_ICON;
use crate::window::icons::PIN_ICON;
use crate::window::icons::SCREEN_ICON;
use crate::window::map_layout::Layout;
use crate::window::map_layout::Spot;
use crate::window::theme::Theme;
use scene::paint;

mod loading;
mod pointer;
mod scene;

const LATEST: u64 = 60;
const FIT_MARGIN: f32 = 56.;

/// Tells the memory page which fact the owner chose on the graph, or that they chose none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChoseFact(pub(crate) Option<String>);

/// A person, place or thing as the owner chose it on the graph: its other names and the facts
/// shown with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) id: String,
    pub(crate) name: SharedString,
    pub(crate) aliases: Vec<(String, SharedString)>,
    pub(crate) groups: Vec<SharedString>,
    pub(crate) facts: Vec<(String, SharedString)>,
}

/// Tells the memory page which person, place or thing the owner chose on the graph, or that
/// they chose none.
pub(crate) struct ChoseEntity(pub(crate) Option<Named>);

/// A group as the owner chose it on the graph: its other names and its members shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GroupPicked {
    pub(crate) name: SharedString,
    pub(crate) names: Vec<(String, SharedString)>,
    pub(crate) members: Vec<(String, SharedString)>,
}

/// Tells the memory page which group the owner chose on the graph, or that they chose none.
pub(crate) struct ChoseGroup(pub(crate) Option<GroupPicked>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Person,
    Organization,
    Place,
    Thing,
}

impl Kind {
    fn named(kind: &str) -> Self {
        match kind {
            "person" => Self::Person,
            "organization" => Self::Organization,
            "place" => Self::Place,
            _ => Self::Thing,
        }
    }

    fn ink(self, theme: &Theme) -> Rgba {
        match self {
            Self::Person => theme.primary,
            Self::Organization => theme.warn,
            Self::Place => theme.ok,
            Self::Thing => theme.muted,
        }
    }

    fn icon(self, pc: bool) -> &'static str {
        if pc {
            return SCREEN_ICON;
        }
        match self {
            Self::Person => PERSON_ICON,
            Self::Organization => BUILDING_ICON,
            Self::Place => PIN_ICON,
            Self::Thing => BOX_ICON,
        }
    }
}

#[derive(Clone, Debug)]
enum Node {
    Owner,
    Pcs,
    Group {
        name: SharedString,
        names: Vec<(String, SharedString)>,
    },
    Entity {
        id: String,
        kind: Kind,
        name: SharedString,
        pc: bool,
        aliases: Vec<(String, SharedString)>,
        groups: Vec<SharedString>,
    },
    Fact {
        id: String,
        text: SharedString,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Edge {
    fact: usize,
    to: usize,
    naming: Naming,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    Node {
        node: usize,
        from: Point<Pixels>,
        last: Point<Pixels>,
        moved: bool,
    },
    Ground {
        from: Point<Pixels>,
        last: Point<Pixels>,
        moved: bool,
    },
}

#[derive(Clone, Copy, Debug)]
struct Camera {
    middle: Spot,
    scale: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            middle: Spot::default(),
            scale: 1.,
        }
    }
}

/// The graph of the memory page.
pub(crate) struct MapView {
    memory: Arc<Memory>,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    nodes_by_id: HashMap<String, usize>,
    layout: Layout,
    camera: Camera,
    following: bool,
    steered: bool,
    chosen: Option<usize>,
    wanted: Option<String>,
    hovered: Option<usize>,
    drag: Option<Drag>,
    bounds: Bounds<Pixels>,
    query: Option<String>,
    load_seq: usize,
    ties: Vec<(usize, usize)>,
    stale: bool,
    arranged_for: Option<(f32, f32)>,
    latest: u64,
    found: Option<HashSet<String>>,
    group_names: HashMap<SharedString, Vec<(String, SharedString)>>,
    wholes: HashMap<String, Vec<String>>,
}

impl EventEmitter<ChoseFact> for MapView {}
impl EventEmitter<ChoseEntity> for MapView {}
impl EventEmitter<ChoseGroup> for MapView {}

impl MapView {
    pub(crate) fn new(memory: Arc<Memory>, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            memory,
            nodes: Vec::new(),
            edges: Vec::new(),
            nodes_by_id: HashMap::new(),
            layout: Layout::default(),
            camera: Camera::default(),
            following: true,
            steered: false,
            chosen: None,
            wanted: None,
            hovered: None,
            drag: None,
            bounds: Bounds::default(),
            query: None,
            load_seq: 0,
            ties: Vec::new(),
            stale: true,
            arranged_for: None,
            latest: LATEST,
            found: None,
            group_names: HashMap::new(),
            wholes: HashMap::new(),
        };
        view.reset();
        view.load(None, cx);
        view
    }

    /// The fact the owner chose, if one is.
    pub(crate) fn chosen_fact(&self) -> Option<String> {
        match self.nodes.get(self.chosen?)? {
            Node::Fact { id, .. } => Some(id.clone()),
            _ => None,
        }
    }

    /// Chooses the fact `id`, now or once it is on the graph, or none.
    pub(crate) fn choose_fact(&mut self, id: Option<&str>, cx: &mut Context<Self>) {
        self.wanted = id.map(str::to_owned);
        self.chosen = id.and_then(|id| self.nodes_by_id.get(&fact_key(id)).copied());
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn choose_group(&mut self, name: &str, cx: &mut Context<Self>) {
        let node = self.nodes_by_id.get(&group_key(name)).copied();
        self.choose(node, cx);
    }

    /// Chooses the person, place or thing `id` on the graph as if the owner had clicked it.
    pub(crate) fn choose_entity(&mut self, id: &str, cx: &mut Context<Self>) {
        let node = self.nodes_by_id.get(&entity_key(id)).copied();
        self.choose(node, cx);
    }

    #[cfg(test)]
    pub(crate) fn choose_named(&mut self, name: &str, cx: &mut Context<Self>) {
        let node = self.nodes.iter().position(
            |node| matches!(node, Node::Entity { name: shown, .. } if shown.as_ref() == name),
        );
        self.choose(node, cx);
    }

    fn chosen_entity(&self) -> Option<Named> {
        let chosen = self.chosen?;
        let Node::Entity {
            id,
            name,
            aliases,
            groups,
            ..
        } = self.nodes.get(chosen)?
        else {
            return None;
        };
        let mut shown: Vec<usize> = self
            .edges
            .iter()
            .filter(|edge| edge.to == chosen)
            .map(|edge| edge.fact)
            .collect();
        shown.sort_unstable();
        shown.dedup();
        let facts = shown
            .into_iter()
            .filter_map(|n| match &self.nodes[n] {
                Node::Fact { id, text } => Some((id.clone(), text.clone())),
                _ => None,
            })
            .collect();
        Some(Named {
            id: id.clone(),
            name: name.clone(),
            aliases: aliases.clone(),
            groups: groups.clone(),
            facts,
        })
    }

    fn chosen_group(&self) -> Option<GroupPicked> {
        let chosen = self.chosen?;
        let Node::Group { name, names } = self.nodes.get(chosen)? else {
            return None;
        };
        let members = self
            .nodes
            .iter()
            .filter_map(|node| match node {
                Node::Entity {
                    id,
                    name: member,
                    groups,
                    ..
                } if groups.contains(name) => Some((id.clone(), member.clone())),
                _ => None,
            })
            .collect();
        Some(GroupPicked {
            name: name.clone(),
            names: names.clone(),
            members,
        })
    }

    fn retell_chosen(&self, cx: &mut Context<Self>) {
        match self.chosen.and_then(|chosen| self.nodes.get(chosen)) {
            Some(Node::Entity { .. }) => cx.emit(ChoseEntity(self.chosen_entity())),
            Some(Node::Group { .. }) => cx.emit(ChoseGroup(self.chosen_group())),
            _ => {}
        }
    }

    /// Chooses the fact `id` on the graph as if the owner had clicked it.
    pub(crate) fn pick_fact(&mut self, id: &str, cx: &mut Context<Self>) {
        let node = self.nodes_by_id.get(&fact_key(id)).copied();
        self.choose(node, cx);
    }

    fn choose(&mut self, node: Option<usize>, cx: &mut Context<Self>) {
        let node = node.filter(|node| {
            matches!(
                self.nodes[*node],
                Node::Fact { .. } | Node::Entity { .. } | Node::Group { .. }
            )
        });
        if node == self.chosen {
            return;
        }
        self.chosen = node;
        self.wanted = self.chosen_fact();
        cx.emit(ChoseFact(self.chosen_fact()));
        cx.emit(ChoseEntity(self.chosen_entity()));
        cx.emit(ChoseGroup(self.chosen_group()));
        cx.notify();
    }

    fn near_chosen(&self) -> Option<Vec<bool>> {
        let chosen = self.chosen?;
        let mut near = vec![false; self.nodes.len()];
        near[chosen] = true;
        for edge in &self.edges {
            if edge.fact == chosen {
                near[edge.to] = true;
            }
            if edge.to == chosen {
                near[edge.fact] = true;
            }
        }
        Some(near)
    }
}

fn fact_key(id: &str) -> String {
    format!("f:{id}")
}

fn group_key(name: &str) -> String {
    format!("g:{name}")
}

fn groups_of(entity: &MapEntity) -> Vec<SharedString> {
    entity
        .groups
        .iter()
        .map(|name| SharedString::from(name.clone()))
        .collect()
}

fn aliases_of(entity: &MapEntity) -> Vec<(String, SharedString)> {
    entity
        .aliases
        .iter()
        .map(|(id, name)| (id.clone(), SharedString::from(name.clone())))
        .collect()
}

fn entity_key(id: &str) -> String {
    format!("e:{id}")
}

impl Render for MapView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let sized = self.bounds.size.width > Pixels::ZERO;
        if sized {
            if self.arrange(window) && (!self.steered || self.chosen.is_none()) {
                self.following = true;
            }
            if self.following {
                self.fit();
            } else {
                self.keep_chosen_in_view();
            }
        }
        let scene = (sized && self.layout.len() == self.nodes.len()).then(|| self.scene(&theme));
        let this = cx.entity();
        div()
            .debug_selector(|| "memory-map".to_owned())
            .relative()
            .size_full()
            .rounded_lg()
            .bg(theme.canvas)
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, _, cx| view.down(event, cx)),
            )
            .on_mouse_move(
                cx.listener(|view, event: &MouseMoveEvent, window, cx| {
                    view.moved(event, window, cx)
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _: &MouseUpEvent, _, cx| view.up(cx)),
            )
            .on_scroll_wheel(
                cx.listener(|view, event: &ScrollWheelEvent, _, cx| view.wheel(event, cx)),
            )
            .child(
                canvas(
                    move |bounds, _, cx| {
                        noted(&this, bounds, cx);
                    },
                    move |_, (), window, cx| {
                        if let Some(scene) = scene {
                            paint(scene, window, cx);
                        }
                    },
                )
                .size_full(),
            )
            .child(self.zoom_buttons(&theme, cx))
    }
}

fn noted(view: &Entity<MapView>, bounds: Bounds<Pixels>, cx: &mut App) {
    view.update(cx, |view, cx| {
        if view.bounds != bounds {
            let first = view.bounds.size.width == Pixels::ZERO;
            view.bounds = bounds;
            if first {
                view.following = true;
            }
            cx.notify();
        }
    });
}

#[cfg(test)]
#[path = "memory_map.test.rs"]
mod tests;
