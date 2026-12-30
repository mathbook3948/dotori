//! Giving a routine without a description one, beside the work on memory.

use dotori_core::clock::now_ms;
use dotori_core::llm::TaskRequest;
use dotori_core::lock::locked;

use crate::language;
use crate::routines::describing;

use super::Extraction;
use super::Missed;

impl Extraction {
    /// Writes the description of the next routine that has none and was not tried yet. Says
    /// whether there was one. A routine the model could not describe is left without one
    /// until the next start; a provider that cannot take the request fails nothing.
    pub(crate) async fn describe_routine(&self) -> Result<bool, String> {
        let routines = std::sync::Arc::clone(&self.routines);
        let listing = tokio::task::spawn_blocking(move || routines.list())
            .await
            .map_err(|error| error.to_string())??;
        let Some(routine) = listing.routines.into_iter().find(|routine| {
            routine.meta.description.is_empty()
                && !locked(&self.undescribed).contains(&routine.stem)
        }) else {
            return Ok(false);
        };
        let asked = self
            .model
            .task(TaskRequest {
                instructions: describing::instructions(language::current()),
                input: describing::input(&routine),
                tool: describing::spec(),
            })
            .await
            .map_err(Missed::from)
            .and_then(|answer| Ok(describing::read(&answer)?));
        let description = match asked {
            Ok(description) => description,
            Err(Missed::Provider(error)) => return Err(error),
            Err(Missed::Asked(error)) => {
                eprintln!("dotori: a routine stays without a description: {error}");
                locked(&self.undescribed).insert(routine.stem);
                return Ok(true);
            }
        };
        let routines = std::sync::Arc::clone(&self.routines);
        let stem = routine.stem.clone();
        let seen = routine.meta.clone();
        let described = tokio::task::spawn_blocking(move || {
            routines.describe(&stem, &seen, &description, now_ms())
        })
        .await
        .map_err(|error| error.to_string())?;
        if let Err(error) = described {
            eprintln!("dotori: a routine stays without a description: {error}");
            locked(&self.undescribed).insert(routine.stem);
        }
        Ok(true)
    }
}
