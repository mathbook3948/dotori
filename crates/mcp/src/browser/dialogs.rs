//! The page's dialogs while the model's code listens for them with `page.on('dialog')` or
//! `page.waitForEvent('dialog')`: held open until the code answers, and answered by dotori's own
//! rule once the run ends.

use std::sync::Arc;

use serde_json::Value;
use serde_json::json;

use super::page::Page;
use super::tabs::Answered;
use super::tabs::HeldDialog;

impl Page<'_> {
    /// Waits for the next dialog this page's window shows after the dialog `after`, held open
    /// for the code to answer.
    pub(crate) async fn next_dialog(&self, after: u64) -> Result<Value, String> {
        let session = self.window.session.as_str();
        let mut held = self.tab.held_dialogs.subscribe();
        let found = |held: &Vec<Arc<HeldDialog>>| {
            held.iter()
                .find(|dialog| dialog.session == session && dialog.id > after)
                .cloned()
        };
        let dialog = found(
            &*held
                .wait_for(|held| found(held).is_some())
                .await
                .map_err(|_| String::from("the page closed"))?,
        )
        .ok_or("the page closed")?;
        Ok(json!({
            "id": dialog.id,
            "type": dialog.shown.kind,
            "message": dialog.shown.message,
            "defaultValue": dialog.default,
        }))
    }

    /// Answers the held dialog `id` as the code asked, with `text` for a prompt, or by dotori's
    /// own rule when the code no longer listens for it.
    pub(crate) async fn answer_dialog(
        &self,
        id: u64,
        answer: Option<(bool, Option<&str>)>,
    ) -> Result<(), String> {
        let dialog = self
            .take_held(|dialog| dialog.id == id)
            .into_iter()
            .next()
            .ok_or("the dialog is already answered")?;
        match answer {
            Some((accept, text)) => self.close_held(&dialog, accept, text, true).await,
            None => self.close_by_rule(&dialog).await,
        }
    }

    /// Holds the dialogs of this page's window for the code from now on.
    pub(crate) fn listen_for_dialogs(&self) {
        self.tab
            .listening
            .lock()
            .expect("unpoisoned")
            .insert(self.window.session.clone());
    }

    /// Stops holding the dialogs of this page's window, and answers one still held by dotori's
    /// own rule.
    pub(crate) async fn stop_listening_for_dialogs(&self) {
        let session = self.window.session.clone();
        self.tab
            .listening
            .lock()
            .expect("unpoisoned")
            .remove(&session);
        for dialog in self.take_held(|dialog| dialog.session == session) {
            let _ = self.close_by_rule(&dialog).await;
        }
    }

    /// Stops holding dialogs on every window, and answers every dialog still held by dotori's own
    /// rule, once the code is done.
    pub(crate) async fn stop_dialogs(&self) {
        self.tab.listening.lock().expect("unpoisoned").clear();
        for dialog in self.take_held(|_| true) {
            let _ = self.close_by_rule(&dialog).await;
        }
    }

    fn take_held(&self, which: impl Fn(&HeldDialog) -> bool) -> Vec<Arc<HeldDialog>> {
        let mut taken = Vec::new();
        self.tab.held_dialogs.send_if_modified(|held| {
            let (chosen, kept) = held.drain(..).partition(|dialog| which(dialog));
            *held = kept;
            taken = chosen;
            !taken.is_empty()
        });
        taken
    }

    async fn close_by_rule(&self, dialog: &HeldDialog) -> Result<(), String> {
        let accept = dialog.shown.kind == "alert";
        self.close_held(dialog, accept, None, false).await
    }

    async fn close_held(
        &self,
        dialog: &HeldDialog,
        accept: bool,
        text: Option<&str>,
        by_code: bool,
    ) -> Result<(), String> {
        let mut answer = json!({ "accept": accept });
        if let Some(text) = text.filter(|_| accept && dialog.shown.kind == "prompt") {
            answer["promptText"] = json!(text);
        }
        self.tab.answered(Answered {
            by_code,
            accepted: accept,
            ..dialog.shown.clone()
        });
        self.running
            .cdp
            .send(
                "Page.handleJavaScriptDialog",
                answer,
                Some(dialog.session.as_str()),
            )
            .await
            .map(|_| ())
    }
}
