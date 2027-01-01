use super::*;

type Words<'a> = Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>>;

/// A tool called for its text alone.
pub(crate) trait Worded {
    fn words(&self, arguments: Value) -> Words<'_>;

    fn words_in(&self, tab: Tab, arguments: Value) -> Words<'_>;
}

impl<T: Tool + ?Sized> Worded for T {
    fn words(&self, arguments: Value) -> Words<'_> {
        Box::pin(async move { self.call(arguments).await.map(|given| given.text) })
    }

    fn words_in(&self, tab: Tab, arguments: Value) -> Words<'_> {
        Box::pin(async move { self.call_in(tab, arguments).await.map(|given| given.text) })
    }
}
