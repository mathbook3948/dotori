//! Where whoever listens last hears what the owner does in a channel.

use std::sync::Mutex;

use dotori_core::lock::locked;
use tokio::sync::mpsc;

#[derive(Debug)]
pub(crate) struct Ear<T>(Mutex<Option<mpsc::UnboundedSender<T>>>);

impl<T> Default for Ear<T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<T> Ear<T> {
    /// What is told from now on. Whoever listened before hears nothing more.
    pub(crate) fn listen(&self) -> mpsc::UnboundedReceiver<T> {
        let (told, heard) = mpsc::unbounded_channel();
        *locked(&self.0) = Some(told);
        heard
    }

    /// Tells the listener, or nobody while none listens.
    pub(crate) fn tell(&self, what: T) {
        if let Some(told) = locked(&self.0).as_ref() {
            let _ = told.send(what);
        }
    }
}
