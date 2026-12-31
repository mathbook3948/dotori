//! The sub-sessions part: the coding agents that run them on this PC, the one the owner is adding
//! or changing, and signing it in. Asking an agent for its sign-in or its models takes seconds, so
//! each is asked off the line and the page follows as the answers come.

use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::time::Duration;
use std::time::Instant;

use dotori_core::clock::now_ms;
use dotori_core::lock::locked;
use dotori_link::window::RanNote;
use dotori_link::window::Runner;
use dotori_link::window::RunnerAccount;
use dotori_link::window::RunnerForm;
use dotori_link::window::RunnerKindOption;
use dotori_link::window::RunnerLogin;
use dotori_link::window::SettingsOption;
use dotori_link::window::SettingsRow;
use dotori_link::window::SettingsValue;

use crate::asked::short_url;
use crate::home::Home;
use crate::provider_status;
use crate::provider_status::Account;
use crate::provider_status::Login;
use crate::provider_status::LoginTrouble;
use crate::provider_status::Model;
use crate::provider_status::Seen;
use crate::provider_status::Status;
use crate::settings::ProviderSettings;
use crate::settings::RunnerKind;
use crate::settings::Settings;
use crate::settings::new_provider_id;
use crate::words::facts;
use crate::words::words;

use super::rows::option;
use super::rows::row;

const PART: &str = "sub_sessions";
const RUNNERS: &str = "runners";
const NEW: &str = "new:";
const ON: &str = "on";
const FRESH: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(500);
const LOGIN_LIMIT: Duration = Duration::from_secs(15 * 60);
const LABEL_LONGEST: usize = 100;
const MODEL_LONGEST: usize = 200;

type ReadStatus = fn(RunnerKind, Option<&Path>, Option<&Path>, &[String]) -> Status;
type ReadModels = fn(RunnerKind, Option<&Path>, Option<&Path>, &[String]) -> Vec<Model>;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct SignIn {
    kind: RunnerKind,
    program: Option<PathBuf>,
    account: Option<String>,
}

impl SignIn {
    fn of(provider: &ProviderSettings) -> Self {
        Self {
            kind: provider.kind,
            program: provider.command.clone(),
            account: provider.account.clone(),
        }
    }
}

struct Known {
    status: Status,
    models: Option<Vec<Model>>,
    at: Instant,
}

struct Form {
    id: String,
    kind: RunnerKind,
    program: Option<PathBuf>,
    label: String,
    model: String,
    account: Option<String>,
    skips: bool,
    accounts: Vec<Account>,
    signing: Option<Signing>,
    note: Option<&'static str>,
}

impl Form {
    fn sign_in(&self, account: Option<String>) -> SignIn {
        SignIn {
            kind: self.kind,
            program: self.program.clone(),
            account,
        }
    }

    fn sign_ins(&self) -> Vec<SignIn> {
        if !self.kind.has_accounts() {
            return vec![self.sign_in(self.account.clone())];
        }
        std::iter::once(None)
            .chain(self.accounts.iter().map(|account| Some(account.id.clone())))
            .map(|account| self.sign_in(account))
            .collect()
    }
}

struct Signing {
    login: Login,
    seen: Seen,
    previous: Option<String>,
    fresh: Option<String>,
    turn: u64,
}

#[derive(Default)]
struct State {
    known: HashMap<SignIn, Known>,
    asking: HashSet<SignIn>,
    form: Option<Form>,
    turns: u64,
}

struct Shared {
    home: Home,
    state: Mutex<State>,
    changed: Condvar,
    status: ReadStatus,
    models: ReadModels,
}

pub(super) struct Runners {
    shared: Arc<Shared>,
}

impl Runners {
    pub(super) fn new(home: &Home) -> Self {
        if cfg!(test) {
            return Self::reading(home, |_, _, _, _| Status::Missing, |_, _, _, _| Vec::new());
        }
        Self::reading(home, provider_status::read, provider_status::models)
    }

    fn reading(home: &Home, status: ReadStatus, models: ReadModels) -> Self {
        Self {
            shared: Arc::new(Shared {
                home: home.clone(),
                state: Mutex::default(),
                changed: Condvar::new(),
                status,
                models,
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        locked(&self.shared.state)
    }

    /// Asks every agent the part shows and nobody asked lately, then waits a little for an
    /// answer. Says whether more may come.
    pub(super) fn settle(&self, settings: &Settings) -> bool {
        let mut state = self.state();
        let wanted: HashSet<SignIn> = providers(settings)
            .iter()
            .map(SignIn::of)
            .chain(state.form.iter().flat_map(Form::sign_ins))
            .filter(|sign_in| {
                state
                    .known
                    .get(sign_in)
                    .is_none_or(|known| known.at.elapsed() >= FRESH)
            })
            .collect();
        for sign_in in wanted {
            if state.asking.insert(sign_in.clone()) {
                Shared::ask(&self.shared, sign_in, settings.secret_names());
            }
        }
        let signing = |state: &State| {
            state
                .form
                .as_ref()
                .is_some_and(|form| form.signing.is_some())
        };
        if state.asking.is_empty() && !signing(&state) {
            return false;
        }
        let (state, _) = self
            .shared
            .changed
            .wait_timeout(state, LOOK_AGAIN)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        !state.asking.is_empty() || signing(&state)
    }

    pub(super) fn row(&self, settings: &Settings) -> SettingsRow {
        let state = self.state();
        let items = providers(settings)
            .iter()
            .map(|provider| {
                let known = state.known.get(&SignIn::of(provider));
                Runner {
                    id: provider.id.clone(),
                    kind: provider.kind.code().to_owned(),
                    label: provider.label.clone(),
                    model: model_shown(provider.model.as_deref(), known),
                    account: match known.map(|known| &known.status) {
                        Some(Status::Ready { account, plan, .. }) => {
                            account.clone().or(plan.clone()).unwrap_or_default()
                        }
                        _ => String::new(),
                    },
                    state: known.and_then(|known| noted(&known.status, None, false)),
                }
            })
            .collect();
        let kinds = RunnerKind::ALL
            .into_iter()
            .map(|kind| RunnerKindOption {
                id: kind.code().to_owned(),
                name: kind.name().to_owned(),
                about: kind.about().to_owned(),
            })
            .collect();
        let form = state
            .form
            .as_ref()
            .map(|form| Box::new(shown(form, &state.known)));
        row(RUNNERS, "", SettingsValue::Runners { items, kinds, form })
    }

    pub(super) fn set(&self, path: &Path, row: &str, value: &str) -> Result<(), String> {
        let refused = || words().settings.not_on_phone.to_owned();
        match row {
            "open" => return self.open(path, value),
            "remove" => return self.remove(path, value),
            "save" => return self.save(path),
            "forget" => return self.forget(path, value),
            "login" => {
                let hidden = Settings::load(path)?.secret_names();
                self.sign_in(value, &hidden);
                return Ok(());
            }
            _ => {}
        }
        let mut state = self.state();
        let Some(form) = &mut state.form else {
            return Ok(());
        };
        let mut dropped = None;
        match row {
            "close" => {
                dropped = form.signing.take();
                give_up(&self.shared.home, form, dropped.as_ref());
                state.form = None;
            }
            "name" => {
                form.label = value.chars().take(LABEL_LONGEST).collect();
                form.note = None;
            }
            "model" => form.model = value.trim().chars().take(MODEL_LONGEST).collect(),
            "skip" => form.skips = value == ON,
            "account" => {
                let account = known_account(form, value).ok_or_else(refused)?;
                if form.account != account {
                    dropped = form.signing.take();
                    give_up(&self.shared.home, form, dropped.as_ref());
                    form.account = account;
                    form.note = None;
                }
            }
            "cancel" => {
                dropped = form.signing.take();
                give_up(&self.shared.home, form, dropped.as_ref());
            }
            "code" => {
                let code = value.trim();
                if let Some(signing) = &mut form.signing
                    && !code.is_empty()
                {
                    form.note = signing
                        .login
                        .enter(code)
                        .is_err()
                        .then_some(words().settings.account_code_failed);
                }
            }
            _ => return Err(refused()),
        }
        drop(state);
        drop(dropped);
        self.shared.changed.notify_all();
        Ok(())
    }

    fn open(&self, path: &Path, value: &str) -> Result<(), String> {
        let refused = || words().settings.not_on_phone.to_owned();
        let settings = Settings::load(path)?;
        let providers = providers(&settings);
        let mut form = if let Some(code) = value.strip_prefix(NEW) {
            let kind = RunnerKind::ALL
                .into_iter()
                .find(|kind| kind.code() == code)
                .ok_or_else(refused)?;
            Form {
                id: String::new(),
                kind,
                program: None,
                label: free_label(providers, &kind.default_label()),
                model: String::new(),
                account: None,
                skips: false,
                accounts: Vec::new(),
                signing: None,
                note: None,
            }
        } else {
            let provider = providers
                .iter()
                .find(|provider| provider.id == value)
                .ok_or_else(refused)?;
            Form {
                id: provider.id.clone(),
                kind: provider.kind,
                program: provider.command.clone(),
                label: provider.label.clone(),
                model: provider.model.clone().unwrap_or_default(),
                account: provider.account.clone(),
                skips: provider.skip_permissions,
                accounts: Vec::new(),
                signing: None,
                note: None,
            }
        };
        form.accounts = provider_status::accounts(&self.shared.home, form.kind);
        if let Some(id) = &form.account
            && !form.accounts.iter().any(|account| &account.id == id)
        {
            form.accounts.insert(0, unnamed(id, form.kind));
        }
        let mut left = self.state().form.replace(form);
        if let Some(left) = &mut left {
            let signing = left.signing.take();
            give_up(&self.shared.home, left, signing.as_ref());
        }
        Ok(())
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        let mut state = self.state();
        let Some(form) = &mut state.form else {
            return Ok(());
        };
        if form.signing.is_some() {
            return Ok(());
        }
        let label = form.label.trim().to_owned();
        let kept = Settings::change_part(path, PART, |settings| {
            let providers = &mut settings.sub_sessions.get_or_insert_default().providers;
            let taken = providers.iter().any(|provider| {
                provider.id != form.id && provider.label.to_lowercase() == label.to_lowercase()
            });
            if label.is_empty() || taken {
                return false;
            }
            let provider = ProviderSettings {
                id: if form.id.is_empty() {
                    new_provider_id()
                } else {
                    form.id.clone()
                },
                label,
                kind: form.kind,
                command: form.program.clone(),
                model: (!form.model.is_empty()).then(|| form.model.clone()),
                account: form.account.clone(),
                skip_permissions: form.kind.asks_permissions() && form.skips,
            };
            match providers.iter_mut().find(|kept| kept.id == provider.id) {
                Some(kept) => *kept = provider,
                None => providers.push(provider),
            }
            true
        })?;
        if kept {
            state.form = None;
        } else {
            form.note = Some(words().settings.provider_label_problem);
        }
        Ok(())
    }

    fn remove(&self, path: &Path, id: &str) -> Result<(), String> {
        let mut state = self.state();
        let mut left = state.form.take_if(|form| form.id == id && !id.is_empty());
        drop(state);
        if let Some(left) = &mut left {
            let signing = left.signing.take();
            give_up(&self.shared.home, left, signing.as_ref());
        }
        Settings::change_part(path, PART, |settings| {
            if let Some(sessions) = &mut settings.sub_sessions {
                sessions.providers.retain(|provider| provider.id != id);
            }
        })
    }

    fn forget(&self, path: &Path, id: &str) -> Result<(), String> {
        let mut state = self.state();
        let Some(form) = &mut state.form else {
            return Ok(());
        };
        if !form.accounts.iter().any(|account| account.id == id) {
            return Err(words().settings.not_on_phone.to_owned());
        }
        let selected = form.account.as_deref() == Some(id);
        let signing = if selected { form.signing.take() } else { None };
        if selected {
            form.account = None;
        }
        form.accounts.retain(|account| account.id != id);
        state
            .known
            .retain(|sign_in, _| sign_in.account.as_deref() != Some(id));
        drop(state);
        drop(signing);
        provider_status::forget(&self.shared.home, id);
        Settings::change_part(path, PART, |settings| {
            for provider in settings
                .sub_sessions
                .iter_mut()
                .flat_map(|sessions| &mut sessions.providers)
            {
                if provider.account.as_deref() == Some(id) {
                    provider.account = None;
                }
            }
        })
    }

    fn sign_in(&self, value: &str, hidden: &[String]) {
        let mut state = self.state();
        state.turns += 1;
        let turn = state.turns;
        let Some(form) = &mut state.form else {
            return;
        };
        if !form.kind.has_accounts() {
            return;
        }
        let earlier = form.signing.take();
        give_up(&self.shared.home, form, earlier.as_ref());
        let fresh = (value == "new").then(|| format!("{}-{}", form.kind.code(), now_ms()));
        let account = match &fresh {
            Some(id) => Some(id.clone()),
            None => match known_account(form, value) {
                Some(account) => account,
                None => return,
            },
        };
        let folder = account.as_deref().map(|id| self.shared.home.account(id));
        let started = provider_status::start(
            form.kind,
            form.program.as_deref(),
            folder.as_deref(),
            hidden,
        );
        match started {
            Ok(login) => {
                form.note = None;
                form.signing = Some(Signing {
                    login,
                    seen: Seen::default(),
                    previous: std::mem::replace(&mut form.account, account),
                    fresh: fresh.clone(),
                    turn,
                });
                if let Some(id) = &fresh {
                    form.accounts.insert(0, unnamed(id, form.kind));
                }
                Shared::follow_login(&self.shared, turn, hidden.to_vec());
            }
            Err(trouble) => {
                if let Some(id) = &fresh {
                    provider_status::abandon(&self.shared.home, id);
                }
                form.note = Some(match trouble {
                    LoginTrouble::Missing => words().settings.account_login_missing,
                    LoginTrouble::Failed => words().settings.account_login_unstarted,
                });
            }
        }
        drop(state);
        drop(earlier);
    }
}

impl Shared {
    fn look(&self, sign_in: &SignIn, hidden: &[String]) -> Status {
        let folder = sign_in.account.as_deref().map(|id| self.home.account(id));
        (self.status)(
            sign_in.kind,
            sign_in.program.as_deref(),
            folder.as_deref(),
            hidden,
        )
    }

    fn ask(shared: &Arc<Self>, sign_in: SignIn, hidden: Vec<String>) {
        let shared = Arc::clone(shared);
        std::thread::spawn(move || {
            let status = shared.look(&sign_in, &hidden);
            let runs = matches!(status, Status::Ready { .. } | Status::Present { .. });
            {
                let mut state = locked(&shared.state);
                let models = match state.known.remove(&sign_in) {
                    Some(known) if runs => known.models,
                    _ => (!runs).then(Vec::new),
                };
                let at = Instant::now();
                let known = Known { status, models, at };
                state.known.insert(sign_in.clone(), known);
            }
            shared.changed.notify_all();
            if runs {
                let folder = sign_in.account.as_deref().map(|id| shared.home.account(id));
                let models = (shared.models)(
                    sign_in.kind,
                    sign_in.program.as_deref(),
                    folder.as_deref(),
                    &hidden,
                );
                if let Some(known) = locked(&shared.state).known.get_mut(&sign_in) {
                    known.models = Some(models);
                }
            }
            locked(&shared.state).asking.remove(&sign_in);
            shared.changed.notify_all();
        });
    }

    fn follow_login(shared: &Arc<Self>, turn: u64, hidden: Vec<String>) {
        let shared = Arc::clone(shared);
        std::thread::spawn(move || {
            let until = Instant::now() + LOGIN_LIMIT;
            let sign_in = loop {
                {
                    let mut state = locked(&shared.state);
                    let Some(form) = signing(&mut state, turn) else {
                        return;
                    };
                    let sign_in = form.sign_in(form.account.clone());
                    if let Some(signing) = &mut form.signing {
                        signing.seen = signing.login.seen();
                        if signing.login.finished().is_some() || Instant::now() >= until {
                            break sign_in;
                        }
                    }
                }
                shared.changed.notify_all();
                std::thread::sleep(LOOK_AGAIN);
            };
            let status = shared.look(&sign_in, &hidden);
            let mut state = locked(&shared.state);
            let Some(form) = signing(&mut state, turn) else {
                return;
            };
            let ended = form.signing.take();
            if matches!(status, Status::Ready { .. }) {
                if let Some(id) = &sign_in.account {
                    provider_status::remember(&shared.home, sign_in.kind, id, &status);
                }
                form.accounts = provider_status::accounts(&shared.home, form.kind);
                form.note = None;
            } else {
                give_up(&shared.home, form, ended.as_ref());
                form.note = Some(words().settings.account_login_failed);
            }
            state.known.remove(&sign_in);
            drop(state);
            drop(ended);
            shared.changed.notify_all();
        });
    }
}

fn signing(state: &mut State, turn: u64) -> Option<&mut Form> {
    state.form.as_mut().filter(|form| {
        form.signing
            .as_ref()
            .is_some_and(|signing| signing.turn == turn)
    })
}

fn give_up(home: &Home, form: &mut Form, signing: Option<&Signing>) {
    let Some(signing) = signing else {
        return;
    };
    form.account.clone_from(&signing.previous);
    if let Some(id) = &signing.fresh
        && provider_status::abandon(home, id)
    {
        form.accounts.retain(|account| &account.id != id);
    }
}

fn known_account(form: &Form, id: &str) -> Option<Option<String>> {
    if id.is_empty() {
        return Some(None);
    }
    form.accounts
        .iter()
        .find(|account| account.id == id)
        .map(|account| Some(account.id.clone()))
}

fn unnamed(id: &str, kind: RunnerKind) -> Account {
    Account {
        id: id.to_owned(),
        kind,
        email: None,
        plan: None,
    }
}

fn providers(settings: &Settings) -> &[ProviderSettings] {
    settings
        .sub_sessions
        .as_ref()
        .map_or(&[], |sessions| &sessions.providers)
}

fn free_label(providers: &[ProviderSettings], base: &str) -> String {
    let taken = |label: &str| {
        providers
            .iter()
            .any(|provider| provider.label.eq_ignore_ascii_case(label))
    };
    std::iter::once(base.to_owned())
        .chain((2..).map(|n| format!("{base} {n}")))
        .find(|label| !taken(label))
        .unwrap_or_default()
}

fn model_shown(model: Option<&str>, known: Option<&Known>) -> Option<String> {
    let Some(model) = model else {
        return Some(words().settings.provider_default_model.to_owned());
    };
    let models = known?.models.as_ref()?;
    let named = models.iter().find(|offered| offered.value == model);
    Some(named.map_or_else(|| model.to_owned(), |offered| offered.label.clone()))
}

fn noted(status: &Status, plan: Option<&str>, active: bool) -> Option<RanNote> {
    let (said, version, tone) = status.said()?;
    let said = if active && matches!(status, Status::Ready { .. }) {
        words().settings.account_active
    } else {
        &said
    };
    Some(RanNote {
        text: facts(said, &[plan.unwrap_or_default(), version]),
        tone,
    })
}

fn shown(form: &Form, known: &HashMap<SignIn, Known>) -> RunnerForm {
    let said = &words().settings;
    let now = known.get(&form.sign_in(form.account.clone()));
    let offered = now
        .and_then(|known| known.models.as_deref())
        .unwrap_or_default();
    let mut models = vec![option("", said.provider_default_model)];
    if !form.model.is_empty() && !offered.iter().any(|model| model.value == form.model) {
        models.push(option(&form.model, &form.model));
    }
    models.extend(
        offered
            .iter()
            .map(|model| -> SettingsOption { option(&model.value, &model.label) }),
    );
    RunnerForm {
        id: form.id.clone(),
        kind: form.kind.code().to_owned(),
        label: form.label.clone(),
        model: form.model.clone(),
        models,
        accounts: form.kind.has_accounts().then(|| {
            std::iter::once(None)
                .chain(form.accounts.iter().map(Some))
                .map(|account| account_shown(form, account, known))
                .collect()
        }),
        skips: form.kind.asks_permissions().then_some(form.skips),
        login: form
            .signing
            .as_ref()
            .map(|signing| login_shown(form.kind, &signing.seen)),
        note: form.note.map(str::to_owned),
    }
}

fn account_shown(
    form: &Form,
    account: Option<&Account>,
    known: &HashMap<SignIn, Known>,
) -> RunnerAccount {
    let said = &words().settings;
    let id = account.map(|account| account.id.clone());
    let chosen = form.account == id;
    let status = known
        .get(&form.sign_in(id.clone()))
        .map(|known| &known.status);
    let name = match (account, status) {
        (Some(account), _) => account
            .named()
            .unwrap_or_else(|| said.account_unnamed.to_owned()),
        (
            None,
            Some(Status::Ready {
                account: Some(email),
                ..
            }),
        ) => email.clone(),
        (None, _) => said.account_default.to_owned(),
    };
    let kept = account.and_then(|account| account.plan.as_deref());
    RunnerAccount {
        id: id.unwrap_or_default(),
        name,
        chosen,
        state: status.and_then(|status| noted(status, status.plan_beside(kept), chosen)),
    }
}

fn login_shown(kind: RunnerKind, seen: &Seen) -> RunnerLogin {
    let said = &words().settings;
    let url = seen
        .url
        .as_deref()
        .filter(|url| url.starts_with("https://"))
        .unwrap_or_default();
    RunnerLogin {
        said: if url.is_empty() {
            said.account_starting.to_owned()
        } else {
            said.account_waiting.to_owned()
        },
        url: url.to_owned(),
        shown: short_url(url),
        code: match kind {
            RunnerKind::Codex => seen.code.clone().unwrap_or_default(),
            _ => String::new(),
        },
        takes_code: kind == RunnerKind::ClaudeCode,
    }
}

#[cfg(test)]
#[path = "runners.test.rs"]
mod tests;
