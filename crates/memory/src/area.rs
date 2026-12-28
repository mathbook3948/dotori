//! The part of the owner's life a fact belongs to, such as work or money, so the facts can be
//! read a part at a time. A fact waits without one until the background sorts it, and one whose
//! part is unclear is kept under [`Area::Other`], so it is not asked about again.

use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::Value;

use super::Memory;
use super::facts::FoundFact;
use super::graph;
use super::graph::fail;

/// A part of the owner's life.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Area {
    /// The owner's job, workplace and customers.
    Work,
    /// What the owner makes on their own.
    Projects,
    /// Family, friends and pets.
    People,
    /// Home, health, taste and trips.
    Life,
    Money,
    /// PCs, phones, services and accounts.
    Devices,
    /// None of the others.
    Other,
}

impl Area {
    /// Every part, in the order they are listed.
    pub const ALL: [Self; 7] = [
        Self::Work,
        Self::Projects,
        Self::People,
        Self::Life,
        Self::Money,
        Self::Devices,
        Self::Other,
    ];

    /// Its name in the graph and to the model.
    pub fn name(self) -> &'static str {
        match self {
            Self::Work => "work",
            Self::Projects => "projects",
            Self::People => "people",
            Self::Life => "life",
            Self::Money => "money",
            Self::Devices => "devices",
            Self::Other => "other",
        }
    }

    /// The part named `name`, if there is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|area| area.name() == name)
    }
}

impl Memory {
    /// Up to `count` facts that hold and are in no part yet, newest first.
    pub async fn facts_to_sort(self: &Arc<Self>, count: u64) -> Result<Vec<FoundFact>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let found = graph.execute(
                concat!(
                    "MATCH (f:Fact) WHERE ",
                    graph::live!(),
                    " AND f.area IS NULL RETURN f.id ORDER BY f.created_ms DESC, f.id DESC LIMIT $count"
                ),
                &Parameters::from([("count", graph::count_value(count)), graph::now()]),
            )?;
            graph.found_facts(&graph::ids(&found)?)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Puts each fact in `sorted` in its part, in one write.
    pub async fn sort_facts(self: &Arc<Self>, sorted: Vec<(String, Area)>) -> Result<(), String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let (graph, _) = memory.writer(&mut state)?;
            let mut tx = graph.begin_write()?;
            for area in Area::ALL {
                let ids: Vec<String> = sorted
                    .iter()
                    .filter(|(_, sorted)| *sorted == area)
                    .map(|(id, _)| id.clone())
                    .collect();
                if ids.is_empty() {
                    continue;
                }
                tx.execute(
                    "UNWIND $ids AS id MATCH (f:Fact {id: id}) SET f.area = $area",
                    &Parameters::from([
                        ("ids", graph::strings(&ids)),
                        ("area", Value::from(area.name())),
                    ]),
                )
                .map_err(fail)?;
            }
            tx.commit().map_err(fail)
        })
        .await
        .map_err(|error| error.to_string())?
    }
}

#[cfg(test)]
#[path = "area.test.rs"]
mod tests;
