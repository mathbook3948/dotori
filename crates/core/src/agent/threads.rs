use std::collections::HashMap;

use crate::conversation::ThreadRef;
use crate::message::Address;

/// The two-way map between connector addresses and the handles the model sees.
#[derive(Debug, Default)]
pub(crate) struct Threads {
    addresses: Vec<Address>,
    refs: HashMap<Address, ThreadRef>,
}

impl Threads {
    pub(crate) fn intern(&mut self, address: Address) -> ThreadRef {
        if let Some(thread) = self.refs.get(&address) {
            return *thread;
        }
        let index = u32::try_from(self.addresses.len()).expect("fewer than 2^32 threads");
        let thread = ThreadRef::new(index);
        self.addresses.push(address.clone());
        self.refs.insert(address, thread);
        thread
    }

    /// Forgets the addresses heard from after the first `count`.
    pub(crate) fn keep(&mut self, count: usize) {
        for address in self.addresses.drain(count.min(self.addresses.len())..) {
            self.refs.remove(&address);
        }
    }

    /// Every address heard from, in the order of their handles.
    pub(crate) fn addresses(&self) -> &[Address] {
        &self.addresses
    }

    pub(crate) fn resolve(&self, thread: ThreadRef) -> Option<&Address> {
        self.addresses.get(thread.get() as usize)
    }
}
