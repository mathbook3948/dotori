//! The page's dialogs while the model's code listens for them with `page.on('dialog')` or
//! `page.waitForEvent('dialog')`: held open until the code answers, and answered by dotori's own
//! rule once the code stops listening.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::Value;
use serde_json::json;

use super::page::Page;
use super::tabs::Answered;
use super::tabs::HeldDialog;

impl Page<'_> {
    /// Waits for the next dialog the page shows, held open for the code to answer.
    pub(crate) async fn next_dialog(&self, after: u64) -> Result<Value, String> {
        self.tab.listening.store(true, Ordering::SeqCst);
        let mut held = self.tab.held_dialog.subscribe();
        let dialog = held
            .wait_for(|held| held.as_ref().is_some_and(|dialog| dialog.id > after))
            .await
            .map_err(|_| String::from("the page closed"))?
            .clone()
            .ok_or("the page closed")?;
        Ok(json!({
            "id": dialog.id,
            "type": dialog.shown.kind,
            "message": dialog.shown.message,
            "defaultValue": dialog.default,
        }))
    }

    /// Answers the held dialog `id` as the code asked, with `text` for a prompt.
    pub(crate) async fn answer_dialog(
        &self,
        id: u64,
        accept: bool,
        text: Option<&str>,
    ) -> Result<(), String> {
        let dialog = self
            .take_held(|dialog| dialog.id == id)
            .ok_or("the dialog is already answered")?;
        self.close_held(&dialog, accept, text, true).await
    }

    /// Stops holding dialogs for the code, and answers one still held by dotori's own rule.
    pub(crate) async fn stop_dialogs(&self) {
        self.tab.listening.store(false, Ordering::SeqCst);
        if let Some(dialog) = self.take_held(|_| true) {
            let accept = dialog.shown.kind == "alert";
            let _ = self.close_held(&dialog, accept, None, false).await;
        }
    }

    fn take_held(&self, which: impl Fn(&HeldDialog) -> bool) -> Option<Arc<HeldDialog>> {
        let mut taken = None;
        self.tab.held_dialog.send_if_modified(|held| {
            if held.as_deref().is_some_and(&which) {
                taken = held.take();
                true
            } else {
                false
            }
        });
        taken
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
