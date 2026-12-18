//! Which PC a request goes to, and the requests and answers that pass between the PC that runs
//! the main session and the others.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use dotori_connectors::peer::hub::Heard;
use dotori_desktop::Answer;
use dotori_desktop::Failure;
use dotori_desktop::Request;
use serde_json::Value;
use serde_json::json;
use tokio::sync::oneshot;
use tokio::time;

use crate::desktop_apps;
use crate::desktop_apps::Leave;
use crate::main_session::Linked;

use super::ALLOW_APP;
use super::Asked;
use super::Desktops;
use super::Place;
use super::same_name;

const ASK: &str = "desktop_ask";
const ANSWER: &str = "desktop_answer";

impl Desktops {
    fn name_here(&self) -> String {
        self.linked.get().map_or_else(
            || String::from("this PC"),
            |linked| linked.hub.name_of(&linked.own),
        )
    }

    pub(super) fn place(&self, pc: Option<&str>) -> Result<Place, String> {
        let Some(pc) = pc.map(str::trim) else {
            let others = self.others();
            if others.is_empty() {
                return Ok(Place::Here);
            }
            let mut names = others;
            names.push(self.name_here());
            names.sort();
            return Err(format!(
                "more than one PC is linked, so name the PC in `pc`, such as the one the owner \
                 typed on: {}",
                names.join(", ")
            ));
        };
        let Some(linked) = self.linked.get() else {
            return Err(String::from(
                "no other PC is linked; leave out `pc` to read this PC",
            ));
        };
        if same_name(&linked.hub.name_of(&linked.own), pc) {
            return Ok(Place::Here);
        }
        let named: Vec<String> = linked
            .hub
            .approved()
            .into_iter()
            .filter(|key| same_name(&linked.hub.name_of(key), pc))
            .collect();
        let [key] = named.as_slice() else {
            return Err(if named.is_empty() {
                let others = self.others();
                if others.is_empty() {
                    format!("no PC is named `{pc}`, and no other PC is linked now")
                } else {
                    format!(
                        "no PC is named `{pc}`; the PCs you can name are {}",
                        others.join(", ")
                    )
                }
            } else {
                format!("more than one PC is named `{pc}`, so none is read")
            });
        };
        if !linked.hub.linked().iter().any(|(linked, _)| linked == key) {
            return Err(format!(
                "{pc} is not linked now, as when it is off or asleep; try again once it is on"
            ));
        }
        Ok(Place::There(key.clone()))
    }

    pub(super) fn others(&self) -> Vec<String> {
        let Some(linked) = self.linked.get() else {
            return Vec::new();
        };
        let mut names: Vec<String> = linked
            .hub
            .linked()
            .into_iter()
            .map(|(key, _)| linked.hub.name_of(&key))
            .collect();
        names.sort();
        names
    }

    pub(super) fn place_at(&self, at: Option<&str>) -> Result<Place, String> {
        let Some(key) = at else {
            return Ok(Place::Here);
        };
        let linked = self
            .linked
            .get()
            .ok_or_else(|| String::from("no other PC is linked now"))?;
        if !linked.hub.linked().iter().any(|(linked, _)| linked == key) {
            return Err(format!(
                "{} is not linked now, as when it is off or asleep; try again once it is on",
                linked.hub.name_of(key)
            ));
        }
        Ok(Place::There(key.to_owned()))
    }

    pub(super) fn name_of(&self, place: &Place) -> String {
        match place {
            Place::Here => self.name_here(),
            Place::There(key) => self
                .linked
                .get()
                .map_or_else(|| key.clone(), |linked| linked.hub.name_of(key)),
        }
    }

    pub(super) async fn ask_there(
        &self,
        linked: &Linked,
        key: &str,
        name: &str,
        request: Request,
        needs: Option<Leave>,
    ) -> Result<(Answer, Option<Leave>), String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.waiting
            .lock()
            .expect("unpoisoned")
            .insert(id, (key.to_owned(), tx));
        let _asked = Asked {
            waiting: &self.waiting,
            id,
        };
        let request = serde_json::to_value(&request).map_err(|error| error.to_string())?;
        if !linked.hub.send(
            key,
            json!({ "kind": ASK, "id": id, "request": request, "needs": needs }),
        ) {
            return Err(format!("{name} cannot be reached now"));
        }
        match time::timeout(self.wait, rx).await {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(_)) => Err(format!("{name} stopped answering")),
            Err(_) => Err(format!("{name} did not answer in time")),
        }
    }

    /// Takes another PC's request to read this PC's windows, its answer to such a request, or
    /// its word that the owner let dotori act on an app here. Says whether it was one.
    pub(crate) fn hear(self: &Arc<Self>, heard: &Heard) -> bool {
        match heard.message.get("kind").and_then(Value::as_str) {
            Some(ALLOW_APP) => {
                self.allowed_there(heard);
                true
            }
            Some(ASK) => {
                let desktops = Arc::clone(self);
                let heard = heard.clone();
                tokio::spawn(async move { desktops.answer(heard).await });
                true
            }
            Some(ANSWER) => {
                let Some(id) = heard.message.get("id").and_then(Value::as_u64) else {
                    return true;
                };
                let answer = heard
                    .message
                    .get("answer")
                    .cloned()
                    .and_then(|answer| serde_json::from_value(answer).ok())
                    .unwrap_or_else(|| {
                        Answer::Failed(Failure::Other(String::from(
                            "the other PC answered with what could not be read",
                        )))
                    });
                let leave = heard
                    .message
                    .get("leave")
                    .cloned()
                    .and_then(|leave| serde_json::from_value(leave).ok());
                let mut waiting = self.waiting.lock().expect("unpoisoned");
                if waiting
                    .get(&id)
                    .is_some_and(|(pc, _)| *pc == heard.public_key)
                    && let Some((_, waiter)) = waiting.remove(&id)
                {
                    let _ = waiter.send((answer, leave));
                }
                true
            }
            _ => false,
        }
    }

    async fn answer(&self, heard: Heard) {
        let Some(linked) = self.linked.get() else {
            return;
        };
        let Some(id) = heard.message.get("id").and_then(Value::as_u64) else {
            return;
        };
        let request = heard
            .message
            .get("request")
            .cloned()
            .and_then(|request| serde_json::from_value::<Request>(request).ok());
        let answer = match request {
            _ if linked.main_pc().as_deref() != Some(heard.public_key.as_str()) => {
                Answer::Failed(Failure::Other(String::from(
                    "only the PC that runs the main session may read this PC's windows",
                )))
            }
            None => Answer::Failed(Failure::Other(String::from(
                "the request could not be read",
            ))),
            Some(request) => {
                let needs = heard
                    .message
                    .get("needs")
                    .cloned()
                    .and_then(|needs| serde_json::from_value(needs).ok());
                self.lets_or_reads(request, needs).await
            }
        };
        let leave = self.leave_here(&answer);
        let answer = serde_json::to_value(&answer).unwrap_or(Value::Null);
        linked.hub.send(
            &heard.public_key,
            json!({ "kind": ANSWER, "id": id, "answer": answer, "leave": leave }),
        );
    }

    fn allowed_there(&self, heard: &Heard) {
        let Some(linked) = self.linked.get() else {
            return;
        };
        if linked.main_pc().as_deref() != Some(heard.public_key.as_str()) {
            return;
        }
        let text = |key| heard.message.get(key).and_then(Value::as_str);
        if let (Some(program), Some(app)) = (text("program"), text("app"))
            && let Err(error) = desktop_apps::allow(&self.settings, program, app)
        {
            eprintln!("dotori: could not keep the app the owner allowed: {error}");
        }
    }
}
