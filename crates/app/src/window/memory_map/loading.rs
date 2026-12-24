//! Reading the graph from the memory: the facts and what they are about, the groups and PCs,
//! more facts on a double click, and where each node sits.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;

use dotori_memory::MapEntity;
use dotori_memory::MemoryMap;
use dotori_memory::Naming;
use gpui::Context;
use gpui::FontWeight;
use gpui::Hsla;
use gpui::Pixels;
use gpui::SharedString;
use gpui::TextRun;
use gpui::Window;
use gpui::prelude::*;
use gpui::px;

use crate::window::map_layout::Layout;
use crate::window::map_layout::NAME;
use crate::window::map_layout::Piece;
use crate::window::parts::typeface;

use super::ChoseEntity;
use super::ChoseFact;
use super::ChoseGroup;
use super::Edge;
use super::FIT_MARGIN;
use super::Kind;
use super::MapView;
use super::Node;
use super::aliases_of;
use super::entity_key;
use super::fact_key;
use super::group_key;
use super::groups_of;

const AROUND: u64 = 30;
const AROUND_FOUND: u64 = 5;
const MOST: usize = 300;
const RESHAPE_FROM: f32 = 0.2;

pub(super) fn only(map: MemoryMap, ids: &HashSet<String>) -> MemoryMap {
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

impl MapView {
    pub(super) fn reset(&mut self) {
        self.nodes = vec![Node::Owner];
        self.edges.clear();
        self.nodes_by_id.clear();
        self.layout = Layout::default();
        self.ties.clear();
        self.wholes.clear();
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
                        view.keep_wholes(&held);
                        view.keep_wholes(&map);
                        let retied = view.retied(&held);
                        gone.extend(retied.iter().cloned());
                        view.drop_gone(&gone, cx);
                        view.take(only(held, &retied), cx);
                        view.take(map, cx);
                    }
                    Err(error) => eprintln!("dotori: memory map: {error}"),
                }
            });
        })
        .detach();
    }

    pub(super) fn rename<'a>(&mut self, entities: impl Iterator<Item = &'a MapEntity>) {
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

    /// Keeps what each entity and group of `map` is a part of now.
    pub(super) fn keep_wholes(&mut self, map: &MemoryMap) {
        let entities = map
            .entities
            .iter()
            .map(|entity| (entity_key(&entity.id), &entity.part_of));
        let groups = map
            .groups
            .iter()
            .map(|group| (group_key(&group.name), &group.part_of));
        for (key, wholes) in entities.chain(groups) {
            let held = self.wholes.get(&key).map_or(&[][..], Vec::as_slice);
            if held == wholes.as_slice() {
                continue;
            }
            if wholes.is_empty() {
                self.wholes.remove(&key);
            } else {
                self.wholes.insert(key, wholes.clone());
            }
            self.stale = true;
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

    pub(super) fn expand(&mut self, node: usize, cx: &mut Context<Self>) {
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

    pub(super) fn drop_gone(&mut self, gone: &HashSet<String>, cx: &mut Context<Self>) {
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
        loop {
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
                if let Node::Group { name, .. } = node {
                    kept[n] = grouped.contains(name);
                }
            }
            let wholes: Vec<usize> = self
                .nodes
                .iter()
                .enumerate()
                .filter(|(n, _)| kept[*n])
                .filter_map(|(_, node)| match node {
                    Node::Entity { id, .. } => self.wholes.get(&entity_key(id)),
                    Node::Group { name, .. } => self.wholes.get(&group_key(name)),
                    _ => None,
                })
                .flatten()
                .filter_map(|whole| self.nodes_by_id.get(&entity_key(whole)).copied())
                .filter(|whole| !kept[*whole])
                .collect();
            if wholes.is_empty() {
                break;
            }
            for whole in wholes {
                kept[whole] = true;
            }
        }
        let any_pc = self
            .nodes
            .iter()
            .enumerate()
            .any(|(n, node)| kept[n] && matches!(node, Node::Entity { pc: true, .. }));
        for (n, node) in self.nodes.iter().enumerate() {
            if matches!(node, Node::Pcs) {
                kept[n] = any_pc;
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
        self.wholes
            .retain(|key, _| self.nodes_by_id.contains_key(key));
        let chose = self.chosen.is_some();
        self.chosen = self.chosen.and_then(|n| numbers[n]);
        if chose && self.chosen.is_none() {
            cx.emit(ChoseFact(None));
            cx.emit(ChoseEntity(None));
            cx.emit(ChoseGroup(None));
        }
        self.hovered = None;
        self.drag = None;
        self.stale = true;
    }

    pub(super) fn take(&mut self, map: MemoryMap, cx: &mut Context<Self>) {
        let mut added = false;
        self.keep_wholes(&map);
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

    pub(super) fn homes(&self) -> Vec<Option<usize>> {
        let mut homes = vec![None; self.nodes.len()];
        for edge in &self.edges {
            if edge.naming == Naming::About && homes[edge.fact].is_none() {
                homes[edge.fact] = Some(edge.to);
            }
        }
        homes
    }

    /// Lays the graph out again when what it shows changed, or when the view took another shape
    /// while nothing is chosen. Says whether it did.
    pub(super) fn arrange(&mut self, window: &mut Window) -> bool {
        let size = self.bounds.size;
        let room = |length: Pixels| (f32::from(length) - 2. * FIT_MARGIN).max(1.);
        let view = (room(size.width), room(size.height));
        let same_shape = self.arranged_for.is_some_and(|(wide, tall)| {
            let (before, now) = (wide / tall, view.0 / view.1);
            (now / before - 1.).abs() < RESHAPE_FROM
        });
        if !self.stale && (same_shape || self.chosen.is_some()) {
            return false;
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
        ties.extend(self.part_ties());
        ties.sort_unstable();
        ties.dedup();
        self.layout = Layout::arrange(&pieces, &ties, view.0, view.1);
        self.ties = ties;
        self.stale = false;
        self.arranged_for = Some(view);
        true
    }

    pub(super) fn pc_ties(&self) -> Vec<(usize, usize)> {
        let Some(pcs) = self.nodes.iter().position(|node| matches!(node, Node::Pcs)) else {
            return Vec::new();
        };
        let pcs_tied = self.nodes.iter().enumerate().filter_map(|(n, node)| {
            matches!(node, Node::Entity { pc: true, .. }).then_some((pcs.min(n), pcs.max(n)))
        });
        std::iter::once((0, pcs)).chain(pcs_tied).collect()
    }

    /// Each entity or group shown with each entity shown that it is a part of.
    pub(super) fn part_ties(&self) -> Vec<(usize, usize)> {
        self.wholes
            .iter()
            .filter_map(|(key, wholes)| Some((*self.nodes_by_id.get(key)?, wholes)))
            .flat_map(|(part, wholes)| {
                wholes
                    .iter()
                    .filter_map(|whole| self.nodes_by_id.get(&entity_key(whole)).copied())
                    .map(move |whole| (part.min(whole), part.max(whole)))
            })
            .collect()
    }

    pub(super) fn group_ties(&self) -> Vec<(usize, usize)> {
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
}
