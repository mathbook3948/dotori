//! Runs the Playwright-style code the model writes to drive the browser. The code runs in QuickJS;
//! code meant for inside the page runs in the page.

pub(crate) mod engine;
mod quickjs;
pub(crate) mod value;

pub(crate) use quickjs::check_syntax;
