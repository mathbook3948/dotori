//! The thread a GPUI event loop runs on. GPUI polls its own tasks there, so the thread stays out
//! of every tokio runtime. A runtime's `block_on` gives its thread a budget for one poll of its
//! future, and an event loop started inside that poll never ends it. The budget is then never
//! refilled, and once it is spent every tokio channel GPUI polls there refuses for good and wakes
//! its task again at once, which spins the thread.

/// Whether a GPUI event loop may start on this thread: only when no tokio runtime is entered here.
pub(crate) fn may_start_here() -> Result<(), String> {
    match tokio::runtime::Handle::try_current() {
        Ok(_) => Err(String::from(
            "the window loop cannot start inside a tokio runtime, whose budget it would never refill",
        )),
        Err(_) => Ok(()),
    }
}

#[cfg(test)]
#[path = "event_loop.test.rs"]
mod tests;
