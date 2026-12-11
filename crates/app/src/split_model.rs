use std::sync::Arc;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::carried::Room;
use dotori_core::llm::CheckError;
use dotori_core::llm::Model;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::SummaryRequest;
use dotori_core::llm::TaskRequest;

/// Two models behind one: the `chat` model replies in the conversation, and the `summary` model
/// does the work that goes on behind it: tasks, and summaries that cannot read the chat model's
/// cache. A summary that can stays with the chat model, since reading its cache costs less than
/// sending the whole conversation to any other model. Everything about the
/// conversation itself, such as its room and how long its cache lasts, is the chat model's.
pub(crate) struct Split {
    pub(crate) chat: Arc<dyn Model>,
    pub(crate) summary: Arc<dyn Model>,
}

impl Model for Split {
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        self.chat.complete(request)
    }

    fn summarize(&self, request: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        if request.branch.is_some() {
            self.chat.summarize(request)
        } else {
            self.summary.summarize(request)
        }
    }

    fn task(&self, request: TaskRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        self.summary.task(request)
    }

    fn room(&self) -> Room {
        self.chat.room()
    }

    fn cache(&self) -> Option<Duration> {
        self.chat.cache()
    }

    fn check(&self) -> BoxFuture<'_, Result<(), CheckError>> {
        self.chat.check()
    }
}

#[cfg(test)]
#[path = "split_model.test.rs"]
mod tests;
