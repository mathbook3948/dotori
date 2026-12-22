//! What the settings pages show that this PC has to ask elsewhere: the models a provider serves,
//! the state and the models of each runner, and how far a sign-in got. A page reads what is known
//! at once; [`Lookups`] asks for the rest off the line.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;
use std::time::Duration;
use std::time::Instant;

use crate::home::Home;
use crate::provider_status;
use crate::provider_status::Login;
use crate::provider_status::LoginTrouble;
use crate::provider_status::Model;
use crate::provider_status::Seen;
use crate::provider_status::Status;
use crate::releases;
use crate::releases::Newest;
use crate::settings::ProviderSettings;
use crate::settings::runners::Runs;
use crate::settings::runners::new_account_id;
use crate::settings::served;
use crate::settings::served::Asked;
use crate::settings::served::Listed;
use crate::settings::served::Served;
use crate::words::words;

/// How long an answer that was of use stands before it is asked for again.
const FRESH: Duration = Duration::from_secs(10 * 60);
/// How long an answer that was of no use, such as a server that is off, stands.
const FAILED: Duration = Duration::from_secs(10);
/// How long a sign-in may take, and how often it is looked at.
const SIGNING: Duration = Duration::from_secs(15 * 60);
const LOOK: Duration = Duration::from_millis(500);

/// How dotori asks elsewhere. Tests ask no one.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ways {
    pub(super) list: fn(Asked) -> Listed,
    pub(super) status: fn(&Runs, &[String]) -> Status,
    pub(super) models: fn(&Runs, &[String]) -> Vec<Model>,
    pub(super) sign_in: fn(&Runs, &[String]) -> Result<Login, LoginTrouble>,
}

/// The ways of the real dotori, and none in tests, which set their own.
pub(super) const WAYS: Ways = if cfg!(test) { NONE } else { REAL };

const REAL: Ways = Ways {
    list: served::list,
    status: |runs, hidden| {
        provider_status::read(
            runs.kind,
            runs.program.as_deref(),
            runs.account.as_deref(),
            hidden,
        )
    },
    models: |runs, hidden| {
        provider_status::models(
            runs.kind,
            runs.program.as_deref(),
            runs.account.as_deref(),
            hidden,
        )
    },
    sign_in: |runs, hidden| {
        provider_status::start(
            runs.kind,
            runs.program.as_deref(),
            runs.account.as_deref(),
            hidden,
        )
    },
};

const NONE: Ways = Ways {
    list: |_| Ok(Vec::new()),
    status: |_, _| Status::Failed,
    models: |_, _| Vec::new(),
    sign_in: |_, _| Err(LoginTrouble::Failed),
};

/// Answers kept with when they came and whether they were of use.
#[derive(Debug)]
struct Answers<K, V>(Mutex<HashMap<K, Answer<V>>>);

#[derive(Debug)]
struct Answer<V> {
    value: V,
    at: Instant,
    useful: bool,
}

impl<K, V> Default for Answers<K, V> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<V> Answer<V> {
    fn new(value: V, useful: bool) -> Self {
        Self {
            value,
            at: Instant::now(),
            useful,
        }
    }

    fn stale(&self) -> bool {
        self.at.elapsed() >= if self.useful { FRESH } else { FAILED }
    }
}

impl<K: Eq + Hash, V: Clone> Answers<K, V> {
    fn known(&self, key: &K) -> Option<V> {
        held(&self.0).get(key).map(|answer| answer.value.clone())
    }

    fn stale(&self, key: &K) -> bool {
        held(&self.0).get(key).is_none_or(Answer::stale)
    }

    fn keep(&self, key: K, value: V, useful: bool) {
        held(&self.0).insert(key, Answer::new(value, useful));
    }

    /// Drops every answer to a question `asked` does not hold any more.
    fn retain(&self, asked: impl Fn(&K) -> bool) {
        held(&self.0).retain(|key, _| asked(key));
    }
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A sign-in a phone started for a runner.
struct Signing {
    runner: String,
    runs: Runs,
    /// The account it signs in, `None` for the agent's own.
    account: Option<String>,
    login: Login,
    since: Instant,
}

/// Where a sign-in is.
pub(super) enum Step {
    /// None is running.
    Idle,
    Waiting,
    /// The runner `runner` is signed in with `account`, `None` for the agent's own.
    Signed {
        runner: String,
        account: Option<String>,
    },
    Failed,
}

/// The question a provider was asked last, and its answer.
type LastServed = Option<(Asked, Answer<Listed>)>;

pub(super) struct Lookups {
    home: Home,
    pub(super) ways: Ways,
    pub(super) newest: Newest,
    served: Mutex<LastServed>,
    statuses: Answers<Runs, Status>,
    models: Answers<Runs, Vec<Model>>,
    signing: Mutex<Option<Signing>>,
    /// Held while a provider or the runners are asked, so a page opened twice asks once.
    asking: Mutex<()>,
}

impl std::fmt::Debug for Lookups {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Lookups")
    }
}

impl Lookups {
    pub(super) fn new(home: &Home) -> Self {
        Self {
            home: home.clone(),
            ways: WAYS,
            newest: Newest::new(releases::ASK),
            served: Mutex::default(),
            statuses: Answers::default(),
            models: Answers::default(),
            signing: Mutex::default(),
            asking: Mutex::default(),
        }
    }

    /// The models the provider in `asked` serves, as far as they are known.
    pub(super) fn served(&self, asked: Result<Asked, Served>) -> Served {
        match asked {
            Err(not_yet) => not_yet,
            Ok(asked) => held(&self.served)
                .as_ref()
                .filter(|(before, _)| *before == asked)
                .map_or(Served::Asking, |(_, answer)| {
                    Served::from(answer.value.clone())
                }),
        }
    }

    /// Asks for the models again when what is known is old, and says whether it asked.
    pub(super) fn list(&self, asked: Asked) -> bool {
        let _asking = held(&self.asking);
        let known = held(&self.served)
            .as_ref()
            .is_some_and(|(before, answer)| *before == asked && !answer.stale());
        if known {
            return false;
        }
        let value = (self.ways.list)(asked.clone());
        let useful = value.is_ok();
        *held(&self.served) = Some((asked, Answer::new(value, useful)));
        true
    }

    pub(super) fn status(&self, runner: &ProviderSettings) -> Option<Status> {
        self.statuses.known(&Runs::of(&self.home, runner))
    }

    pub(super) fn models(&self, runner: &ProviderSettings) -> Vec<Model> {
        self.models
            .known(&Runs::of(&self.home, runner))
            .unwrap_or_default()
    }

    /// Looks at every runner whose state is old, then at the models of those that work, and says
    /// whether it looked at any. The variables in `hidden` never reach an agent.
    pub(super) fn look(&self, runners: &[ProviderSettings], hidden: &[String]) -> bool {
        let _asking = held(&self.asking);
        let mut all: Vec<Runs> = Vec::new();
        for runner in runners {
            let runs = Runs::of(&self.home, runner);
            if !all.contains(&runs) {
                all.push(runs);
            }
        }
        self.statuses.retain(|runs| all.contains(runs));
        self.models.retain(|runs| all.contains(runs));
        let unseen: Vec<&Runs> = all
            .iter()
            .filter(|runs| self.statuses.stale(runs))
            .collect();
        if !unseen.is_empty() {
            for (runs, status) in at_once(&unseen, |runs| (self.ways.status)(runs, hidden)) {
                let useful = works(&status);
                self.statuses.keep(runs, status, useful);
            }
            return true;
        }
        let unlisted: Vec<&Runs> = all
            .iter()
            .filter(|runs| self.statuses.known(runs).as_ref().is_some_and(works))
            .filter(|runs| self.models.stale(runs))
            .collect();
        for (runs, models) in at_once(&unlisted, |runs| (self.ways.models)(runs, hidden)) {
            let useful = !models.is_empty();
            self.models.keep(runs, models, useful);
        }
        !unlisted.is_empty()
    }

    /// Starts signing `runner` in, to a new account when `fresh` and to the one it uses otherwise.
    /// A sign-in still running is given up.
    pub(super) fn sign_in(
        &self,
        runner: &ProviderSettings,
        fresh: bool,
        hidden: &[String],
    ) -> Result<(), &'static str> {
        self.give_up();
        let account = if fresh {
            Some(new_account_id(runner.kind))
        } else {
            runner.account.clone()
        };
        let runs = Runs {
            account: account.as_deref().map(|id| self.home.account(id)),
            ..Runs::of(&self.home, runner)
        };
        match (self.ways.sign_in)(&runs, hidden) {
            Ok(login) => {
                *held(&self.signing) = Some(Signing {
                    runner: runner.id.clone(),
                    runs,
                    account,
                    login,
                    since: Instant::now(),
                });
                Ok(())
            }
            Err(trouble) => {
                self.abandon(account.as_deref());
                let words = &words().settings;
                Err(match trouble {
                    LoginTrouble::Missing => words.account_login_missing,
                    LoginTrouble::Failed => words.account_login_unstarted,
                })
            }
        }
    }

    /// What the agent of `runner` said about the sign-in running for it, if one is.
    pub(super) fn signing(&self, runner: &str) -> Option<Seen> {
        held(&self.signing)
            .as_ref()
            .filter(|signing| signing.runner == runner)
            .map(|signing| signing.login.seen())
    }

    /// Gives the sign-in running for `runner` the code its owner read from the browser.
    pub(super) fn enter(&self, runner: &str, code: &str) -> Result<(), &'static str> {
        held(&self.signing)
            .as_mut()
            .filter(|signing| signing.runner == runner)
            .map_or(Err(LoginTrouble::Failed), |signing| {
                signing.login.enter(code)
            })
            .map_err(|_| words().settings.account_code_failed)
    }

    /// Stops the sign-in still running, if one is.
    pub(super) fn give_up(&self) {
        let left = held(&self.signing).take();
        if let Some(Signing { account, login, .. }) = left {
            drop(login);
            self.abandon(account.as_deref());
        }
    }

    fn abandon(&self, account: Option<&str>) {
        if let Some(id) = account {
            provider_status::abandon(&self.home, id);
        }
    }

    /// Looks at the sign-in still running, after a short wait while it goes on.
    pub(super) fn step(&self, hidden: &[String]) -> Step {
        let ended = {
            let mut signing = held(&self.signing);
            let Some(running) = signing.as_mut() else {
                return Step::Idle;
            };
            if running.login.finished().is_none() && running.since.elapsed() < SIGNING {
                None
            } else {
                signing.take()
            }
        };
        let Some(Signing {
            runner,
            runs,
            account,
            login,
            ..
        }) = ended
        else {
            std::thread::sleep(LOOK);
            return Step::Waiting;
        };
        drop(login);
        let status = (self.ways.status)(&runs, hidden);
        if !matches!(status, Status::Ready { .. }) {
            self.abandon(account.as_deref());
            return Step::Failed;
        }
        if let Some(id) = &account {
            provider_status::remember(&self.home, runs.kind, id, &status);
        }
        self.statuses.keep(runs, status, true);
        Step::Signed { runner, account }
    }
}

fn works(status: &Status) -> bool {
    matches!(status, Status::Ready { .. } | Status::Present { .. })
}

/// Asks `ask` about every one of `all` at the same time.
fn at_once<T: Send>(all: &[&Runs], ask: impl Fn(&Runs) -> T + Sync) -> Vec<(Runs, T)> {
    let ask = &ask;
    std::thread::scope(|scope| {
        let asked: Vec<_> = all
            .iter()
            .map(|runs| ((*runs).clone(), scope.spawn(move || ask(runs))))
            .collect();
        asked
            .into_iter()
            .filter_map(|(runs, answer)| Some((runs, answer.join().ok()?)))
            .collect()
    })
}
