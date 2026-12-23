//! What the settings pages show that this PC has to ask elsewhere: the models a provider serves
//! and the newest release. A page reads what is known at once; [`Lookups`] asks for the rest off
//! the line.

use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;
use std::time::Duration;
use std::time::Instant;

use crate::releases;
use crate::releases::Newest;
use crate::settings::served;
use crate::settings::served::Asked;
use crate::settings::served::Listed;
use crate::settings::served::Served;

const FRESH: Duration = Duration::from_secs(10 * 60);
const FAILED: Duration = Duration::from_secs(10);

/// How dotori asks a provider for its models.
pub(super) type List = fn(Asked) -> Listed;

const LIST: List = if cfg!(test) {
    |_| Ok(Vec::new())
} else {
    served::list
};

struct Answer {
    asked: Asked,
    listed: Listed,
    at: Instant,
}

impl Answer {
    fn stale(&self) -> bool {
        self.at.elapsed() >= if self.listed.is_ok() { FRESH } else { FAILED }
    }
}

pub(super) struct Lookups {
    pub(super) list: List,
    pub(super) newest: Newest,
    last: Mutex<Option<Answer>>,
    asking: Mutex<()>,
}

impl Lookups {
    pub(super) fn new() -> Self {
        Self {
            list: LIST,
            newest: Newest::new(releases::ASK),
            last: Mutex::default(),
            asking: Mutex::default(),
        }
    }

    /// The models the provider in `asked` serves, as far as they are known.
    pub(super) fn served(&self, asked: Result<Asked, Served>) -> Served {
        match asked {
            Err(not_yet) => not_yet,
            Ok(asked) => held(&self.last)
                .as_ref()
                .filter(|answer| answer.asked == asked)
                .map_or(Served::Asking, |answer| Served::from(answer.listed.clone())),
        }
    }

    /// Asks for the models again when what is known is old, and says whether it asked.
    pub(super) fn ask(&self, asked: Asked) -> bool {
        let _asking = held(&self.asking);
        let known = held(&self.last)
            .as_ref()
            .is_some_and(|answer| answer.asked == asked && !answer.stale());
        if known {
            return false;
        }
        let listed = (self.list)(asked.clone());
        *held(&self.last) = Some(Answer {
            asked,
            listed,
            at: Instant::now(),
        });
        true
    }
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}
