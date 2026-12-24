//! The jobs dotori hands to sub-sessions, as every window shows them: the job where it sits in
//! the conversation, and how it goes now. The PC that runs a job words each step and tells its
//! own windows and every linked PC, whose windows show it too, so a phone or another PC's window
//! sees a job wherever it runs.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::peer::hub::Heard;
use dotori_core::clock::now_ms;
use dotori_core::sub_session::Step;
use dotori_core::sub_session::Steps;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;
use dotori_link::window::JobEnd;
use dotori_link::window::JobNow;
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

    /// Shows every window the job the main session here just handed out.
    pub(crate) fn handed(&self, spec: &SubSessionSpec) {
        if spec.id.is_empty() {
            return;
        }
        if let Some(app) = self.app.get() {
            app.job(spec.id.clone(), spec.title.clone(), spec.brief.clone());
        }
    }

    /// Starts telling how the job `spec`, which runs here now, goes.
    pub(crate) fn started(&self, spec: &SubSessionSpec) {
        if spec.id.is_empty() {
            return;
        }
        let now = JobNow {
            id: spec.id.clone(),
            started: now_ms(),
            ..JobNow::default()
        };
        self.change(&spec.id, Some(now), |_| {});
    }

    /// What hears the steps of the job `spec`, which runs here.
    pub(crate) fn steps(self: &Arc<Self>, spec: &SubSessionSpec) -> Arc<dyn Steps> {
        Arc::new(Heeding {
            delegated: Arc::clone(self),
            id: spec.id.clone(),
        })
    }

    /// Tells how the job `spec`, which ran here, ended.
    pub(crate) fn ended(&self, spec: &SubSessionSpec, outcome: &SubSessionOutcome) {
        self.end(&spec.id, matches!(outcome, SubSessionOutcome::Finished(_)));
    }

    /// Tells every window that dotori waits on a page of `host` since `since`, as the job
    /// `id`, which no sub-session runs. With `title` the job is new and shown under it; without,
    /// the conversation already shows it.
    pub(crate) fn watching(&self, id: &str, title: Option<&str>, host: &str, since: SystemTime) {
        if let (Some(app), Some(title)) = (self.app.get(), title) {
            app.job(id.to_owned(), title.to_owned(), String::new());
        }
        let at = since.duration_since(UNIX_EPOCH).map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        });
        let now = JobNow {
            id: id.to_owned(),
            started: at,
            steps: vec![JobStep {
                at,
                said: host.to_owned(),
            }],
            count: 1,
            ended: None,
        };
        self.change(id, Some(now), |_| {});
    }

    /// Tells that the wait shown as the job `id` is over, and whether its condition held. Ends
    /// it even when it never started here, such as a wait past the limit when taking up waits.
    pub(crate) fn watched(&self, id: &str, met: bool) {
        let running = self.running.lock().expect("unpoisoned").remove(id);
        if let Some(mut now) = running {
            now.ended = Some(JobEnd {
                at: now_ms(),
                finished: met,
            });
            self.tell(&now);
            return;
        }
        self.settle_id(id, met);
    }

    fn end(&self, id: &str, finished: bool) {
        self.change(id, None, |now| {
            now.ended = Some(JobEnd {
                at: now_ms(),
                finished,
            });
        });
        self.running.lock().expect("unpoisoned").remove(id);
    }

    /// Ends the job `spec` as its outcome reached this PC, wherever it ran, unless it already
    /// ended. A job on a PC that quit or unlinked ends this way too, with the outcome that says so.
    pub(crate) fn settled(&self, spec: &SubSessionSpec, outcome: &SubSessionOutcome) {
        if self.app.get().is_none() {
            return;
        }
        self.settle_id(&spec.id, matches!(outcome, SubSessionOutcome::Finished(_)));
    }

    fn settle_id(&self, id: &str, finished: bool) {
        if id.is_empty() {
            return;
        }
        let known = self
            .app
            .get()
            .and_then(|app| app.jobs_now().into_iter().find(|now| now.id == id));
        if known.as_ref().is_some_and(|now| now.ended.is_some()) {
            return;
        }
        let at = now_ms();
        let mut now = known.unwrap_or_else(|| JobNow {
            id: id.to_owned(),
            started: at,
            ..JobNow::default()
        });
        now.ended = Some(JobEnd { at, finished });
        self.tell(&now);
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
                if let (Some(now), Some(app)) = (now, self.app.get()) {
                    app.job_now(now);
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
