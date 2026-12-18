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
use dotori_memory::MemoryMap;
use dotori_memory::Naming;
use gpui::App;
use gpui::BorderStyle;
use gpui::Bounds;
use gpui::Context;
use gpui::Corners;
use gpui::Entity;
use gpui::EventEmitter;
use gpui::FontWeight;
use gpui::Hsla;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::MouseMoveEvent;
use gpui::MouseUpEvent;
use gpui::PathBuilder;
use gpui::Pixels;
use gpui::Point;
use gpui::Rgba;
use gpui::ScrollWheelEvent;
use gpui::SharedString;
use gpui::TextRun;
use gpui::TransformationMatrix;
use gpui::Window;
use gpui::canvas;
use gpui::div;
use gpui::point;
use gpui::prelude::*;
use gpui::px;
use gpui::quad;
use gpui::size;

use crate::window::focus::TabStopExt;
use crate::window::map_layout::FAR_NAME;
use crate::window::map_layout::Layout;
use crate::window::map_layout::NAME;
use crate::window::map_layout::NAME_GAP;
use crate::window::map_layout::Piece;
use crate::window::map_layout::Side;
use crate::window::map_layout::Spot;
use crate::window::map_layout::name_zoom;
use crate::window::parts::BOX_ICON;
use crate::window::parts::FIT_ICON;
use crate::window::parts::MINUS_ICON;
use crate::window::parts::PERSON_ICON;
use crate::window::parts::PIN_ICON;
use crate::window::parts::PLUS_ICON;
use crate::window::parts::SCREEN_ICON;
use crate::window::parts::icon_button;
use crate::window::parts::typeface;
use crate::window::theme::Theme;
use crate::words::words;

const LATEST: u64 = 60;
const AROUND: u64 = 30;
const AROUND_FOUND: u64 = 5;
const MOST: usize = 300;
const LEAST_SCALE: f32 = 0.3;
const MOST_SCALE: f32 = 3.;
const ZOOM_STEP: f32 = 1.25;
const FIT_MARGIN: f32 = 56.;
const FACT_LABEL_CHARS: usize = 16;
const READ_FACTS_FROM: f32 = 1.6;
const DIMMED: f32 = 0.3;
const FAR_FADE: f32 = 0.45;
const RESHAPE_FROM: f32 = 0.2;
const CLICK_SLACK: f32 = 4.;
const DRAG_FROM: f32 = 4.;
const ICON_SHARE: f32 = 1.1;
const SMALLEST_ICON_RADIUS: f32 = 9.;

fn wheel_zoom(rise: f32) -> f32 {
    (rise / 240.).exp()
}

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
    Place,
    Thing,
}

impl Kind {
    fn named(kind: &str) -> Self {
        match kind {
            "person" => Self::Person,
            "place" => Self::Place,
            _ => Self::Thing,
        }
    }

    fn ink(self, theme: &Theme) -> Rgba {
        match self {
            Self::Person => theme.primary,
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
        };
        view.reset();
        view.load(None, cx);
        view
    }

    fn reset(&mut self) {
        self.nodes = vec![Node::Owner];
        self.edges.clear();
        self.nodes_by_id.clear();
        self.layout = Layout::default();
        self.ties.clear();
        self.chosen = None;
        self.hovered = None;
        self.drag = None;
        self.following = true;
        self.stale = true;
    }

    /// Shows the newest facts, or the facts found for `query`. A new query starts the graph
    /// over; the same one again only brings in what is new.
    pub(crate) fn load(&mut self, query: Option<String>, cx: &mut Context<Self>) {
        let fresh = query != self.query;
        self.query = query.clone();
        self.load_seq += 1;
        let seq = self.load_seq;
        let memory = Arc::clone(&self.memory);
        let latest = self.latest;
        let shown: Vec<String> = self
            .nodes
            .iter()
            .filter_map(|node| match node {
                Node::Fact { id, .. } if !fresh => Some(id.clone()),
                _ => None,
            })
            .collect();
        cx.spawn(async move |view, cx| {
            let loaded = cx
                .background_spawn(async move {
                    let held = if shown.is_empty() {
                        MemoryMap::default()
                    } else {
                        memory.map_of(&shown)?
                    };
                    let still: HashSet<String> =
                        held.facts.iter().map(|fact| fact.id.clone()).collect();
                    let gone: HashSet<String> =
                        shown.into_iter().filter(|id| !still.contains(id)).collect();
                    let (found, map) = match &query {
                        Some(query) => {
                            let ids: Vec<String> = memory
                                .search_facts_by_words(query, latest)?
                                .facts
                                .into_iter()
                                .map(|fact| fact.id)
                                .collect();
                            let mut map = memory.map_of(&ids)?;
                            let named: Vec<String> = map
                                .entities
                                .iter()
                                .map(|entity| entity.id.clone())
                                .collect();
                            for entity in named {
                                let around = memory.map_around(&entity, AROUND_FOUND)?;
                                map.facts.extend(around.facts);
                                map.entities.extend(around.entities);
                                map.links.extend(around.links);
                            }
                            (Some(ids.into_iter().collect::<HashSet<_>>()), map)
                        }
                        None => (None, memory.latest_map(latest)?),
                    };
                    Ok::<_, String>((gone, held, found, map))
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.load_seq != seq {
                    return;
                }
                match loaded {
                    Ok((mut gone, held, found, map)) => {
                        view.found = found;
                        if fresh {
                            view.reset();
                            view.take(map, cx);
                            return;
                        }
                        view.rename(held.entities.iter().chain(&map.entities));
                        let retied = view.retied(&held);
                        gone.extend(retied.iter().cloned());
                        view.drop_gone(&gone);
                        view.take(only(held, &retied), cx);
                        view.take(map, cx);
                    }
                    Err(error) => eprintln!("dotori: memory map: {error}"),
                }
            });
        })
        .detach();
    }

    fn rename<'a>(&mut self, entities: impl Iterator<Item = &'a MapEntity>) {
        for entity in entities {
            let Some(&n) = self.nodes_by_id.get(&entity_key(&entity.id)) else {
                continue;
            };
            if let Node::Entity {
                name,
                aliases,
                groups,
                ..
            } = &mut self.nodes[n]
            {
                *name = SharedString::from(entity.name.clone());
                *aliases = aliases_of(entity);
                let now = groups_of(entity);
                if *groups != now {
                    *groups = now;
                    self.stale = true;
                }
            }
        }
    }

    fn retied(&self, held: &MemoryMap) -> HashSet<String> {
        let tied = |fact: usize| -> HashSet<(String, Naming)> {
            self.edges
                .iter()
                .filter(|edge| edge.fact == fact)
                .filter_map(|edge| match &self.nodes[edge.to] {
                    Node::Entity { id, .. } => Some((id.clone(), edge.naming)),
                    _ => None,
                })
                .collect()
        };
        held.facts
            .iter()
            .filter(|fact| {
                let Some(&n) = self.nodes_by_id.get(&fact_key(&fact.id)) else {
                    return false;
                };
                let named: HashSet<(String, Naming)> = held
                    .links
                    .iter()
                    .filter(|link| link.fact == fact.id)
                    .map(|link| (link.entity.clone(), link.naming))
                    .collect();
                named != tied(n)
            })
            .map(|fact| fact.id.clone())
            .collect()
    }

    fn expand(&mut self, node: usize, cx: &mut Context<Self>) {
        let Node::Entity { id, .. } = &self.nodes[node] else {
            return;
        };
        let id = id.clone();
        let memory = Arc::clone(&self.memory);
        cx.spawn(async move |view, cx| {
            let wanted = id.clone();
            let loaded = cx
                .background_spawn(async move { memory.map_around(&wanted, AROUND) })
                .await;
            let _ = view.update(cx, |view, cx| match loaded {
                Ok(map) => {
                    if view.nodes_by_id.contains_key(&entity_key(&id)) {
                        view.take(map, cx);
                    }
                }
                Err(error) => eprintln!("dotori: memory map: {error}"),
            });
        })
        .detach();
    }

    fn drop_gone(&mut self, gone: &HashSet<String>) {
        let mut kept: Vec<bool> = self
            .nodes
            .iter()
            .map(|node| match node {
                Node::Fact { id, .. } => !gone.contains(id),
                _ => true,
            })
            .collect();
        let named: HashSet<usize> = self
            .edges
            .iter()
            .filter(|edge| kept[edge.fact])
            .map(|edge| edge.to)
            .collect();
        for (n, node) in self.nodes.iter().enumerate() {
            if matches!(node, Node::Entity { .. }) && !named.contains(&n) {
                kept[n] = false;
            }
        }
        let any_pc = self
            .nodes
            .iter()
            .enumerate()
            .any(|(n, node)| kept[n] && matches!(node, Node::Entity { pc: true, .. }));
        let grouped: HashSet<SharedString> = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(n, _)| kept[*n])
            .flat_map(|(_, node)| match node {
                Node::Entity { groups, .. } => groups.clone(),
                _ => Vec::new(),
            })
            .collect();
        for (n, node) in self.nodes.iter().enumerate() {
            match node {
                Node::Pcs => kept[n] = any_pc,
                Node::Group { name, .. } => kept[n] = grouped.contains(name),
                _ => {}
            }
        }
        if kept.iter().all(|kept| *kept) {
            return;
        }
        let mut numbers = Vec::with_capacity(kept.len());
        let mut next = 0;
        for &kept in &kept {
            numbers.push(kept.then(|| {
                next += 1;
                next - 1
            }));
        }
        let mut n = 0;
        self.nodes.retain(|_| {
            n += 1;
            kept[n - 1]
        });
        self.edges = self
            .edges
            .iter()
            .filter_map(|edge| {
                Some(Edge {
                    fact: numbers[edge.fact]?,
                    to: numbers[edge.to]?,
                    naming: edge.naming,
                })
            })
            .collect();
        self.nodes_by_id = self
            .nodes_by_id
            .iter()
            .filter_map(|(key, n)| Some((key.clone(), numbers[*n]?)))
            .collect();
        self.chosen = self.chosen.and_then(|n| numbers[n]);
        self.hovered = None;
        self.drag = None;
        self.stale = true;
    }

    fn take(&mut self, map: MemoryMap, cx: &mut Context<Self>) {
        let mut added = false;
        for group in &map.groups {
            let name = SharedString::from(group.name.clone());
            let names: Vec<(String, SharedString)> = group
                .names
                .iter()
                .map(|(id, name)| (id.clone(), SharedString::from(name.clone())))
                .collect();
            for node in &mut self.nodes {
                if let Node::Group {
                    name: shown,
                    names: held,
                } = node
                    && *shown == name
                {
                    held.clone_from(&names);
                }
            }
            self.group_names.insert(name, names);
        }
        for entity in &map.entities {
            let key = entity_key(&entity.id);
            if self.nodes_by_id.contains_key(&key) || self.nodes.len() >= MOST {
                continue;
            }
            self.nodes_by_id.insert(key, self.nodes.len());
            self.nodes.push(Node::Entity {
                id: entity.id.clone(),
                kind: Kind::named(&entity.kind),
                name: SharedString::from(entity.name.clone()),
                pc: entity.pc,
                aliases: aliases_of(entity),
                groups: groups_of(entity),
            });
            if entity.pc && !self.nodes.iter().any(|node| matches!(node, Node::Pcs)) {
                self.nodes.push(Node::Pcs);
            }
            added = true;
        }
        for fact in &map.facts {
            let key = fact_key(&fact.id);
            if self.nodes_by_id.contains_key(&key) || self.nodes.len() >= MOST {
                continue;
            }
            let links: Vec<_> = map
                .links
                .iter()
                .filter(|link| link.fact == fact.id)
                .filter_map(|link| {
                    let to = *self.nodes_by_id.get(&entity_key(&link.entity))?;
                    Some((to, link.naming))
                })
                .collect();
            let body = self.nodes.len();
            self.nodes_by_id.insert(key, body);
            self.nodes.push(Node::Fact {
                id: fact.id.clone(),
                text: SharedString::from(fact.text.replace('\n', " ")),
            });
            let about_someone = links.iter().any(|(_, naming)| *naming == Naming::About);
            if !about_someone {
                self.edges.push(Edge {
                    fact: body,
                    to: 0,
                    naming: Naming::About,
                });
            }
            for (to, naming) in links {
                self.edges.push(Edge {
                    fact: body,
                    to,
                    naming,
                });
            }
            added = true;
        }
        added |= self.gather_groups();
        if self.chosen.is_none()
            && let Some(wanted) = &self.wanted
        {
            self.chosen = self.nodes_by_id.get(&fact_key(wanted)).copied();
        }
        if added {
            self.stale = true;
        }
        self.retell_chosen(cx);
        cx.notify();
    }

    fn gather_groups(&mut self) -> bool {
        let mut named: Vec<SharedString> = Vec::new();
        for node in &self.nodes {
            if let Node::Entity { groups, .. } = node {
                for group in groups {
                    if !named.contains(group) {
                        named.push(group.clone());
                    }
                }
            }
        }
        let mut added = false;
        for name in named {
            let key = group_key(&name);
            if self.nodes_by_id.contains_key(&key) || self.nodes.len() >= MOST {
                continue;
            }
            self.nodes_by_id.insert(key, self.nodes.len());
            let names = self.group_names.get(&name).cloned().unwrap_or_default();
            self.nodes.push(Node::Group { name, names });
            added = true;
        }
        added
    }

    fn homes(&self) -> Vec<Option<usize>> {
        let mut homes = vec![None; self.nodes.len()];
        for edge in &self.edges {
            if edge.naming == Naming::About && homes[edge.fact].is_none() {
                homes[edge.fact] = Some(edge.to);
            }
        }
        homes
    }

    fn arrange(&mut self, window: &mut Window) {
        let size = self.bounds.size;
        let room = |length: Pixels| (f32::from(length) - 2. * FIT_MARGIN).max(1.);
        let view = (room(size.width), room(size.height));
        let same_shape = self.arranged_for.is_some_and(|(wide, tall)| {
            let (before, now) = (wide / tall, view.0 / view.1);
            (now / before - 1.).abs() < RESHAPE_FROM
        });
        if !self.stale && (same_shape || self.chosen.is_some()) {
            return;
        }
        let homes = self.homes();
        let mut font = typeface();
        font.weight = FontWeight::SEMIBOLD;
        let pieces: Vec<Piece> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(n, node)| match node {
                Node::Owner => Piece::Owner,
                Node::Pcs => Piece::Subject { name: 0. },
                Node::Group { name, .. } | Node::Entity { name, .. } => Piece::Subject {
                    name: f32::from(name_width(window, name, font.clone())),
                },
                Node::Fact { .. } => Piece::Fact {
                    home: homes[n].unwrap_or(0),
                },
            })
            .collect();
        let mut ties = Vec::new();
        let mut members: HashMap<usize, Vec<(usize, Naming)>> = HashMap::new();
        for edge in &self.edges {
            members
                .entry(edge.fact)
                .or_default()
                .push((edge.to, edge.naming));
        }
        for named in members.values() {
            for &(a, naming) in named {
                if naming != Naming::About {
                    continue;
                }
                for &(b, _) in named {
                    if a != b {
                        ties.push((a.min(b), a.max(b)));
                    }
                }
            }
        }
        ties.extend(self.pc_ties());
        ties.extend(self.group_ties());
        ties.sort_unstable();
        ties.dedup();
        self.layout = Layout::arrange(&pieces, &ties, view.0, view.1);
        self.ties = ties;
        self.stale = false;
        self.arranged_for = Some(view);
    }

    fn pc_ties(&self) -> Vec<(usize, usize)> {
        let Some(pcs) = self.nodes.iter().position(|node| matches!(node, Node::Pcs)) else {
            return Vec::new();
        };
        let pcs_tied = self.nodes.iter().enumerate().filter_map(|(n, node)| {
            matches!(node, Node::Entity { pc: true, .. }).then_some((pcs.min(n), pcs.max(n)))
        });
        std::iter::once((0, pcs)).chain(pcs_tied).collect()
    }

    fn group_ties(&self) -> Vec<(usize, usize)> {
        let mut ties = Vec::new();
        for (g, node) in self.nodes.iter().enumerate() {
            let Node::Group { name, .. } = node else {
                continue;
            };
            ties.push((0, g));
            for (n, member) in self.nodes.iter().enumerate() {
                if matches!(member, Node::Entity { groups, .. } if groups.contains(name)) {
                    ties.push((g.min(n), g.max(n)));
                }
            }
        }
        ties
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

    fn keep_chosen_in_view(&mut self) {
        let Some(chosen) = self.chosen else {
            return;
        };
        if self.layout.len() != self.nodes.len() {
            return;
        }
        let spot = self.layout.at(chosen);
        let at = self.place(spot);
        let inner = Bounds::new(
            self.bounds.origin + point(px(FIT_MARGIN), px(FIT_MARGIN)),
            size(
                (self.bounds.size.width - px(2. * FIT_MARGIN)).max(px(1.)),
                (self.bounds.size.height - px(2. * FIT_MARGIN)).max(px(1.)),
            ),
        );
        if !inner.contains(&at) {
            self.camera.middle = spot;
        }
    }

    fn fit(&mut self) {
        if self.layout.len() != self.nodes.len() {
            return;
        }
        let Some((low, high)) = self.layout.extent() else {
            return;
        };
        let room = |length: Pixels| (f32::from(length) - 2. * f32::from(px(FIT_MARGIN))).max(1.);
        let wide = (high.x - low.x).max(1.);
        let tall = (high.y - low.y).max(1.);
        let scale = (room(self.bounds.size.width) / wide).min(room(self.bounds.size.height) / tall)
            / f32::from(px(1.));
        self.camera = Camera {
            middle: Spot::new((low.x + high.x) / 2., (low.y + high.y) / 2.),
            scale: scale.clamp(LEAST_SCALE, 1.),
        };
    }

    fn zoom_by(&mut self, factor: f32, around: Point<Pixels>) {
        self.following = false;
        let before = self.spot(around);
        self.camera.scale = (self.camera.scale * factor).clamp(LEAST_SCALE, MOST_SCALE);
        let after = self.spot(around);
        self.camera.middle.x += before.x - after.x;
        self.camera.middle.y += before.y - after.y;
    }

    fn unit(&self) -> f32 {
        f32::from(px(1.)) * self.camera.scale
    }

    fn spot(&self, at: Point<Pixels>) -> Spot {
        let middle = self.bounds.center();
        let unit = self.unit();
        Spot::new(
            self.camera.middle.x + f32::from(at.x - middle.x) / unit,
            self.camera.middle.y + f32::from(at.y - middle.y) / unit,
        )
    }

    fn place(&self, spot: Spot) -> Point<Pixels> {
        let middle = self.bounds.center();
        let unit = self.unit();
        point(
            middle.x + px((spot.x - self.camera.middle.x) * unit),
            middle.y + px((spot.y - self.camera.middle.y) * unit),
        )
    }

    fn node_at(&self, at: Point<Pixels>) -> Option<usize> {
        if self.layout.len() != self.nodes.len() {
            return None;
        }
        self.layout.body_at(
            self.spot(at),
            CLICK_SLACK / self.camera.scale,
            self.camera.scale,
        )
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

    fn down(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.following = false;
        let node = self.node_at(event.position);
        if event.click_count == 2
            && let Some(node) = node
        {
            self.expand(node, cx);
            self.drag = None;
            return;
        }
        self.drag = Some(match node {
            Some(node) => Drag::Node {
                node,
                from: event.position,
                last: event.position,
                moved: false,
            },
            None => Drag::Ground {
                from: event.position,
                last: event.position,
                moved: false,
            },
        });
    }

    fn moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let pressed = event.pressed_button == Some(MouseButton::Left);
        let away = |from: Point<Pixels>| {
            let gone = event.position - from;
            f32::from(gone.x).hypot(f32::from(gone.y)) > DRAG_FROM
        };
        match self.drag {
            Some(Drag::Node {
                moved: false, from, ..
            }) if pressed && !away(from) => {}
            Some(Drag::Ground {
                moved: false, from, ..
            }) if pressed && !away(from) => {}
            Some(Drag::Node {
                node, from, last, ..
            }) if pressed => {
                self.drag = Some(Drag::Node {
                    node,
                    from,
                    last: event.position,
                    moved: true,
                });
                if node != 0 && self.layout.len() == self.nodes.len() {
                    let (spot, at) = (self.spot(event.position), self.spot(last));
                    let homes = self.homes();
                    let along: Vec<usize> = (0..self.nodes.len())
                        .filter(|n| homes[*n] == Some(node))
                        .collect();
                    self.layout
                        .shift(node, spot.x - at.x, spot.y - at.y, &along);
                }
                cx.notify();
            }
            Some(Drag::Ground { from, last, .. }) if pressed => {
                let delta = event.position - last;
                self.drag = Some(Drag::Ground {
                    from,
                    last: event.position,
                    moved: true,
                });
                let unit = self.unit();
                self.camera.middle.x -= f32::from(delta.x) / unit;
                self.camera.middle.y -= f32::from(delta.y) / unit;
                cx.notify();
            }
            _ => {
                let hovered = self.node_at(event.position);
                if hovered != self.hovered {
                    self.hovered = hovered;
                    window.refresh();
                }
            }
        }
    }

    fn up(&mut self, cx: &mut Context<Self>) {
        match self.drag.take() {
            Some(Drag::Node {
                node, moved: false, ..
            }) => self.choose(Some(node), cx),
            Some(Drag::Ground { moved: false, .. }) => self.choose(None, cx),
            _ => {}
        }
    }

    fn wheel(&mut self, event: &ScrollWheelEvent, cx: &mut Context<Self>) {
        self.following = false;
        let delta = event.delta.pixel_delta(px(20.));
        if event.modifiers.secondary() || event.modifiers.control {
            self.zoom_by(wheel_zoom(f32::from(delta.y)), event.position);
        } else {
            let unit = self.unit();
            self.camera.middle.x -= f32::from(delta.x) / unit;
            self.camera.middle.y -= f32::from(delta.y) / unit;
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn zoom_buttons(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let said = &words().memory;
        div()
            .absolute()
            .right(px(16.))
            .bottom(px(16.))
            .flex()
            .flex_col()
            .gap_0p5()
            .p_1()
            .rounded_lg()
            .bg(theme.surface)
            .shadow_sm()
            .child(
                icon_button("map-zoom-in", PLUS_ICON, said.zoom_in, theme)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| {
                        let middle = view.bounds.center();
                        view.zoom_by(ZOOM_STEP, middle);
                        cx.notify();
                    })),
            )
            .child(
                icon_button("map-zoom-out", MINUS_ICON, said.zoom_out, theme)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| {
                        let middle = view.bounds.center();
                        view.zoom_by(1. / ZOOM_STEP, middle);
                        cx.notify();
                    })),
            )
            .child(
                icon_button("map-fit", FIT_ICON, said.fit, theme)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.following = true;
                        cx.notify();
                    })),
            )
    }

    fn scene(&self, theme: &Theme) -> Scene {
        let near = self.near_chosen();
        let lit = |node: usize| near.as_ref().is_none_or(|near| near[node]);
        let fade = |color: Rgba, node: usize| -> Hsla {
            let color: Hsla = color.into();
            let color = if near.is_none() && self.layout.is_far(node) {
                color.opacity(FAR_FADE)
            } else {
                color
            };
            if lit(node) {
                color
            } else {
                color.opacity(DIMMED)
            }
        };
        let read_all = self.camera.scale >= READ_FACTS_FROM;
        let named_near = self.chosen_fact().is_some();
        let unit = self.unit();
        let mut scene = Scene::default();
        let pointed = |n: usize| self.hovered == Some(n);
        for &(a, b) in &self.ties {
            if !self.layout.shows_line(a, b) && !pointed(a) && !pointed(b) {
                continue;
            }
            let color: Hsla = theme.line.into();
            let color = if near.is_some() {
                color.opacity(DIMMED)
            } else if self.layout.is_far(a) || self.layout.is_far(b) {
                color.opacity(FAR_FADE)
            } else {
                color
            };
            scene.lines.push(Line {
                from: self.place(self.layout.at(a)),
                to: self.place(self.layout.at(b)),
                color,
                dashed: false,
                bold: false,
            });
        }
        let homes = self.homes();
        for edge in &self.edges {
            let on_chosen = Some(edge.fact) == self.chosen;
            let home = homes[edge.fact] == Some(edge.to);
            if !home && !on_chosen && !pointed(edge.fact) && !pointed(edge.to) {
                continue;
            }
            let ink = if on_chosen { theme.primary } else { theme.line };
            let color = if lit(edge.fact) && lit(edge.to) {
                ink.into()
            } else {
                Hsla::from(ink).opacity(DIMMED)
            };
            scene.lines.push(Line {
                from: self.place(self.layout.at(edge.fact)),
                to: self.place(self.layout.at(edge.to)),
                color,
                dashed: edge.naming == Naming::Mentions,
                bold: on_chosen,
            });
        }
        for (n, node) in self.nodes.iter().enumerate() {
            let at = self.place(self.layout.at(n));
            let radius = self.layout.drawn_radius(n, self.camera.scale) * unit;
            match node {
                Node::Owner | Node::Pcs => {
                    scene.dots.push(Dot {
                        at,
                        radius,
                        fill: fade(theme.surface, n),
                        ring: Some(fade(theme.muted, n)),
                        icon: None,
                    });
                    let said = &words().memory;
                    scene.labels.push(Label {
                        text: SharedString::new_static(if matches!(node, Node::Owner) {
                            said.me
                        } else {
                            said.pcs
                        }),
                        at,
                        place: Placing::Inside,
                        color: fade(theme.text, n),
                        size: NAME * name_zoom(self.camera.scale),
                        bold: true,
                    });
                }
                Node::Group { name, .. } | Node::Entity { name, .. } => {
                    scene.dots.push(match node {
                        Node::Entity { kind, pc, .. } => Dot {
                            at,
                            radius,
                            fill: fade(kind.ink(theme), n),
                            ring: None,
                            icon: (radius >= SMALLEST_ICON_RADIUS)
                                .then(|| (kind.icon(*pc), fade(theme.on(kind.ink(theme)), n))),
                        },
                        _ => Dot {
                            at,
                            radius,
                            fill: fade(theme.surface, n),
                            ring: Some(fade(theme.muted, n)),
                            icon: None,
                        },
                    });
                    let far = self.layout.is_far(n);
                    let gap = px(radius + NAME_GAP * unit);
                    let (at, place) = match self.layout.side(n) {
                        Side::Right => (point(at.x + gap, at.y), Placing::Right),
                        Side::Left => (point(at.x - gap, at.y), Placing::Left),
                        Side::Above => (point(at.x, at.y - gap), Placing::Above),
                        Side::Below => (point(at.x, at.y + gap), Placing::Below),
                    };
                    scene.labels.push(Label {
                        text: name.clone(),
                        at,
                        place,
                        color: fade(theme.text, n),
                        size: NAME * name_zoom(self.camera.scale) * if far { FAR_NAME } else { 1. },
                        bold: !far,
                    });
                }
                Node::Fact { id, text } => {
                    let chosen = Some(n) == self.chosen;
                    let found = self.found.as_ref().is_some_and(|found| found.contains(id));
                    let ink = if chosen || found {
                        theme.primary
                    } else {
                        theme.muted
                    };
                    scene.dots.push(Dot {
                        at,
                        radius: if chosen { radius * 1.5 } else { radius },
                        fill: fade(ink, n),
                        ring: None,
                        icon: None,
                    });
                    let shows = !chosen
                        && (read_all
                            || (found && near.is_none())
                            || Some(n) == self.hovered
                            || (named_near && near.as_ref().is_some_and(|near| near[n])));
                    if shows {
                        scene.labels.push(Label {
                            text: clipped(text),
                            at: point(at.x + px(radius) + px(6.), at.y),
                            place: Placing::Right,
                            color: fade(if found { theme.text } else { theme.muted }, n),
                            size: 12. * self.camera.scale.clamp(0.9, 1.3),
                            bold: false,
                        });
                    }
                }
            }
        }
        scene
    }
}

fn name_width(window: &Window, name: &SharedString, font: gpui::Font) -> Pixels {
    window
        .text_system()
        .shape_line(
            name.clone(),
            px(NAME),
            &[TextRun {
                len: name.len(),
                font,
                color: Hsla::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            }],
            None,
        )
        .width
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

fn only(map: MemoryMap, ids: &HashSet<String>) -> MemoryMap {
    let links: Vec<_> = map
        .links
        .into_iter()
        .filter(|link| ids.contains(&link.fact))
        .collect();
    MemoryMap {
        facts: map
            .facts
            .into_iter()
            .filter(|fact| ids.contains(&fact.id))
            .collect(),
        entities: map
            .entities
            .into_iter()
            .filter(|entity| links.iter().any(|link| link.entity == entity.id))
            .collect(),
        links,
        groups: map.groups,
    }
}

fn entity_key(id: &str) -> String {
    format!("e:{id}")
}

fn clipped(text: &SharedString) -> SharedString {
    if text.chars().count() <= FACT_LABEL_CHARS {
        return text.clone();
    }
    let mut cut: String = text.chars().take(FACT_LABEL_CHARS - 1).collect();
    cut.push('…');
    SharedString::from(cut)
}

#[derive(Default)]
struct Scene {
    lines: Vec<Line>,
    dots: Vec<Dot>,
    labels: Vec<Label>,
}

struct Line {
    from: Point<Pixels>,
    to: Point<Pixels>,
    color: Hsla,
    dashed: bool,
    bold: bool,
}

struct Dot {
    at: Point<Pixels>,
    radius: f32,
    fill: Hsla,
    ring: Option<Hsla>,
    icon: Option<(&'static str, Hsla)>,
}

#[derive(Clone, Copy)]
enum Placing {
    Inside,
    Above,
    Below,
    Left,
    Right,
}

struct Label {
    text: SharedString,
    at: Point<Pixels>,
    place: Placing,
    color: Hsla,
    size: f32,
    bold: bool,
}

fn paint(scene: Scene, window: &mut Window, cx: &mut App) {
    let mut strokes: Vec<((bool, bool, Hsla), PathBuilder)> = Vec::new();
    for line in &scene.lines {
        let style = (line.dashed, line.bold, line.color);
        let at = match strokes.iter().position(|(known, _)| *known == style) {
            Some(at) => at,
            None => {
                let width = if line.bold { px(2.) } else { px(1.25) };
                let mut builder = PathBuilder::stroke(width);
                if line.dashed {
                    builder = builder.dash_array(&[px(4.), px(4.)]);
                }
                strokes.push((style, builder));
                strokes.len() - 1
            }
        };
        let builder = &mut strokes[at].1;
        builder.move_to(line.from);
        builder.line_to(line.to);
    }
    for ((_, _, color), builder) in strokes {
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    }
    for dot in &scene.dots {
        let radius = px(dot.radius);
        let bounds = Bounds::new(
            point(dot.at.x - radius, dot.at.y - radius),
            size(radius * 2., radius * 2.),
        );
        window.paint_quad(quad(
            bounds,
            Corners::all(radius),
            dot.fill,
            if dot.ring.is_some() { px(1.5) } else { px(0.) },
            dot.ring.unwrap_or_default(),
            BorderStyle::Solid,
        ));
        if let Some((icon, color)) = dot.icon {
            let half = radius * ICON_SHARE / 2.;
            let bounds = Bounds::new(
                point(dot.at.x - half, dot.at.y - half),
                size(half * 2., half * 2.),
            );
            let _ = window.paint_svg(
                bounds,
                SharedString::new_static(icon),
                TransformationMatrix::unit(),
                color,
                cx,
            );
        }
    }
    for label in &scene.labels {
        let mut font = typeface();
        if label.bold {
            font.weight = FontWeight::SEMIBOLD;
        }
        let size = px(label.size);
        let line = window.text_system().shape_line(
            label.text.clone(),
            size,
            &[TextRun {
                len: label.text.len(),
                font,
                color: label.color,
                background_color: None,
                underline: None,
                strikethrough: None,
            }],
            None,
        );
        let height = size * 1.3;
        let origin = match label.place {
            Placing::Inside => point(label.at.x - line.width / 2., label.at.y - height / 2.),
            Placing::Below => point(label.at.x - line.width / 2., label.at.y),
            Placing::Right => point(label.at.x, label.at.y - height / 2.),
            Placing::Left => point(label.at.x - line.width, label.at.y - height / 2.),
            Placing::Above => point(label.at.x - line.width / 2., label.at.y - height),
        };
        let _ = line.paint(origin, height, window, cx);
    }
}

impl Render for MapView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let sized = self.bounds.size.width > Pixels::ZERO;
        if sized {
            self.arrange(window);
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
