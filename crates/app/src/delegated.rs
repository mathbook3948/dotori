//! The jobs dotori hands to sub-sessions, as every window shows them: the job where it sits in
//! the conversation, and how it goes now. The PC that runs a job words each step and tells its
//! own windows and every linked PC, whose windows show it too, so a phone or another PC's window
//! sees a job wherever it runs.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::peer::hub::Heard;
use dotori_core::clock::now_ms;
use dotori_core::sub_session::Ran;
use dotori_core::sub_session::Step;
use dotori_core::sub_session::Steps;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionReply;
use dotori_core::sub_session::SubSessionSpec;
use dotori_link::window::JobEnd;
use dotori_link::window::JobLimit;
use dotori_link::window::JobNow;
use dotori_link::window::JobRan;
use dotori_link::window::JobStep;
use serde_json::Value;
use serde_json::json;

use crate::main_session::Linked;
use crate::words::words;

const NOW: &str = "job_now";
/// How many of a job's last steps windows are told.
pub(crate) const SHOWN: usize = 30;

/// The jobs this PC hands out or runs, and the windows and PCs it tells about them.
#[derive(Default)]
pub(crate) struct Delegated {
    app: OnceLock<Arc<AppChannel>>,
    linked: OnceLock<Linked>,
    running: Mutex<HashMap<String, JobNow>>,
    last_at: Mutex<HashMap<String, i64>>,
}

impl Delegated {
    /// Tells the windows here through `app`. Give it before any job is handed out.
    pub(crate) fn serve(&self, app: Arc<AppChannel>) {
        let _ = self.app.set(app);
    }

    /// Tells the other PCs once they are linked.
    pub(crate) fn link(&self, linked: Linked) {
        let _ = self.linked.set(linked);
    }

    /// Keeps saying which jobs run on a PC out of reach, as PCs come and go.
    pub(crate) async fn follow_reach(self: Arc<Self>, linked: Linked) {
        let mut reach = linked.hub.reach();
        loop {
            self.mark_away();
            if reach.changed().await.is_err() {
                return;
            }
        }
    }

    fn mark_away(&self) {
        let (Some(linked), Some(app)) = (self.linked.get(), self.app.get()) else {
            return;
        };
        let hub = &linked.hub;
        app.jobs_away(|pc| pc != hub.own() && hub.line_of(pc).is_none());
    }

    /// Shows every window the job the main session here just handed out.
    pub(crate) fn handed(&self, spec: &SubSessionSpec) {
        let id = spec.card_id();
        if id.is_empty() {
            return;
        }
        let now = now_ms();
        let mut last_at = self.last_at.lock().expect("unpoisoned");
        let entry = last_at.entry(id.to_owned()).or_insert(0);
        *entry = (*entry).max(now);
        drop(last_at);
        if let Some(app) = self.app.get() {
            app.job(
                spec.topic.as_deref(),
                id.to_owned(),
                spec.title.clone(),
                spec.brief.clone(),
            );
        }
    }

    /// Starts telling how the job `spec`, which runs here now, goes.
    pub(crate) fn started(&self, spec: &SubSessionSpec) {
        let id = spec.card_id();
        if id.is_empty() {
            return;
        }
        let known = self
            .app
            .get()
            .and_then(|app| app.jobs_now().into_iter().find(|now| now.id == id))
            .map_or(0, |now| now.started.max(now.ended.map_or(0, |end| end.at)));
        let after = self
            .last_at
            .lock()
            .expect("unpoisoned")
            .get(id)
            .copied()
            .unwrap_or(0)
            .max(known);
        let started = now_ms().max(after.saturating_add(1));
        self.last_at
            .lock()
            .expect("unpoisoned")
            .insert(id.to_owned(), started);
        let now = JobNow {
            id: id.to_owned(),
            started,
            on: self.linked.get().map(|linked| linked.hub.own().to_owned()),
            ..JobNow::default()
        };
        self.change(id, Some(now), |_| {});
    }

    /// Tells where the job `spec` runs here and what runs it.
    pub(crate) fn taken(&self, spec: &SubSessionSpec, ran: &Ran) {
        self.change(spec.card_id(), None, |now| now.ran = Some(JobRan::of(ran)));
    }

    /// What hears the steps of the job `spec`, which runs here.
    pub(crate) fn steps(self: &Arc<Self>, spec: &SubSessionSpec) -> Arc<dyn Steps> {
        Arc::new(Heeding {
            delegated: Arc::clone(self),
            id: spec.card_id().to_owned(),
        })
    }

    /// Tells how the job `spec`, which ran here, ended.
    pub(crate) fn ended(&self, spec: &SubSessionSpec, outcome: &SubSessionOutcome) {
        let id = spec.card_id();
        let mut ended_at = now_ms();
        self.change(id, None, |now| {
            let at = now_ms().max(now.started);
            ended_at = at;
            now.ended = Some(end(at, outcome));
        });
        let mut last_at = self.last_at.lock().expect("unpoisoned");
        let entry = last_at.entry(id.to_owned()).or_insert(0);
        *entry = (*entry).max(ended_at);
        self.running.lock().expect("unpoisoned").remove(id);
    }

    /// Ends the job `spec` as its outcome reached this PC, wherever it ran, unless it already
    /// ended. A job on a PC that quit or unlinked ends this way too, with the outcome that says so.
    pub(crate) fn settled(&self, spec: &SubSessionSpec, reply: &SubSessionReply) {
        let Some(app) = self.app.get() else {
            return;
        };
        let id = spec.card_id();
        if id.is_empty() {
            return;
        }
        let known = app.jobs_now().into_iter().find(|now| now.id == id);
        if known.as_ref().is_some_and(|now| now.ended.is_some()) {
            return;
        }
        let at = now_ms();
        let mut now = known.unwrap_or_else(|| JobNow {
            id: id.to_owned(),
            started: at,
            ..JobNow::default()
        });
        let at = at.max(now.started);
        now.ended = Some(end(at, &reply.outcome));
        now.ran = now.ran.or_else(|| reply.ran.as_ref().map(JobRan::of));
        let mut last_at = self.last_at.lock().expect("unpoisoned");
        let entry = last_at.entry(id.to_owned()).or_insert(0);
        *entry = (*entry).max(at);
        self.tell(&now);
    }

    /// How the job whose card id is `id` goes now, as the windows here show it.
    pub(crate) fn now(&self, id: &str) -> Option<JobNow> {
        let app = self.app.get()?;
        app.jobs_now().into_iter().find(|now| now.id == id)
    }

    fn step(&self, id: &str, step: &Step) {
        let said = (words().chat.job_step)(step);
        self.change(id, None, |now| {
            if now.steps.last().is_some_and(|last| last.said == said) {
                return;
            }
            if now.steps.len() >= SHOWN {
                now.steps.remove(0);
            }
            now.steps.push(JobStep { at: now_ms(), said });
            now.count = now.count.saturating_add(1);
        });
    }

    fn change(&self, id: &str, fresh: Option<JobNow>, change: impl FnOnce(&mut JobNow)) {
        let now = {
            let mut running = self.running.lock().expect("unpoisoned");
            let now = match fresh {
                Some(fresh) => running.entry(id.to_owned()).insert_entry(fresh).into_mut(),
                None => match running.get_mut(id) {
                    Some(now) => now,
                    None => return,
                },
            };
            change(now);
            now.clone()
        };
        self.tell(&now);
    }

    fn tell(&self, now: &JobNow) {
        if let Some(app) = self.app.get() {
            app.job_now(now.clone());
            self.mark_away();
        }
        if let Some(linked) = self.linked.get() {
            linked.hub.broadcast(&json!({ "kind": NOW, "now": now }));
        }
    }

    /// Takes how a job another PC runs goes, and tells a PC that links how the jobs here go.
    /// Says whether `heard` was only about a job.
    pub(crate) fn hear(&self, heard: &Heard) -> bool {
        match heard.message.get("kind").and_then(Value::as_str) {
            Some(NOW) => {
                let now = heard
                    .message
                    .get("now")
                    .cloned()
                    .and_then(|now| serde_json::from_value::<JobNow>(now).ok());
                if let Some(now) = now {
                    let seen = now.started.max(now.ended.map_or(0, |end| end.at));
                    let mut last_at = self.last_at.lock().expect("unpoisoned");
                    let entry = last_at.entry(now.id.clone()).or_insert(0);
                    *entry = (*entry).max(seen);
                    if let Some(app) = self.app.get() {
                        app.job_now(now);
                        self.mark_away();
                    }
                }
                true
            }
            Some("linked") => {
                if let (Some(linked), Some(app)) = (self.linked.get(), self.app.get()) {
                    for now in app.jobs_now() {
                        linked
                            .hub
                            .send(&heard.public_key, json!({ "kind": NOW, "now": now }));
                    }
                }
                false
            }
            _ => false,
        }
    }
}

/// How a job with `outcome` ended at `at`, as windows show it.
pub(crate) fn end(at: i64, outcome: &SubSessionOutcome) -> JobEnd {
    JobEnd {
        at,
        finished: matches!(outcome, SubSessionOutcome::Finished(_)),
        stopped: matches!(outcome, SubSessionOutcome::Stopped(_)),
        no_model: matches!(outcome, SubSessionOutcome::NoModel(_)),
        limit: JobLimit::of(outcome),
    }
}

struct Heeding {
    delegated: Arc<Delegated>,
    id: String,
}

impl Steps for Heeding {
    fn step(&self, step: Step) {
        self.delegated.step(&self.id, &step);
    }
}

#[cfg(test)]
#[path = "delegated.test.rs"]
mod tests;
