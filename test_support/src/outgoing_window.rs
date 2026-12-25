//! An Outgoing window that lives in memory, as [`crate::FakeDiffWindow`] is for the diff window.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};

use core_domain::{
    DomainError, FromOutgoing, OutgoingWindowLauncher, OutgoingWindowLink, OutgoingWindowReceiver, OutgoingWindowSender,
    ToOutgoing,
};

/// What the fake window will say next: a message, an error, or `None` for the window closing.
pub type OutgoingInbox = Arc<Mutex<VecDeque<Option<Result<FromOutgoing, DomainError>>>>>;

/// `launch` hands back a sender that records into `sent` and a receiver that pops `inbox`,
/// blocking while it is empty until [`Self::push`]. `launches` counts the windows started.
pub struct FakeOutgoingWindow {
    pub found: bool,
    pub sent: Arc<Mutex<Vec<ToOutgoing>>>,
    pub inbox: OutgoingInbox,
    pub launch_result: Result<(), DomainError>,
    pub launches: Mutex<usize>,
    wake: Arc<Condvar>,
}

impl FakeOutgoingWindow {
    pub fn new(found: bool) -> Self {
        Self {
            found,
            sent: Default::default(),
            inbox: Default::default(),
            launch_result: Ok(()),
            launches: Default::default(),
            wake: Default::default(),
        }
    }

    /// Queue what the window "sends" next (`None` ends the stream) and wake the receiver.
    pub fn push(&self, item: Option<Result<FromOutgoing, DomainError>>) {
        self.inbox.lock().expect("unpoisoned").push_back(item);
        self.wake.notify_all();
    }
}

impl OutgoingWindowLauncher for FakeOutgoingWindow {
    fn found(&self) -> bool {
        self.found
    }

    fn launch(&self) -> Result<OutgoingWindowLink, DomainError> {
        self.launch_result.clone()?;
        *self.launches.lock().expect("unpoisoned") += 1;
        Ok((
            Box::new(FakeSender { sent: Arc::clone(&self.sent) }),
            Box::new(FakeReceiver { inbox: Arc::clone(&self.inbox), wake: Arc::clone(&self.wake) }),
        ))
    }
}

struct FakeSender {
    sent: Arc<Mutex<Vec<ToOutgoing>>>,
}

impl OutgoingWindowSender for FakeSender {
    fn send(&mut self, message: &ToOutgoing) -> Result<(), DomainError> {
        self.sent.lock().expect("unpoisoned").push(message.clone());
        Ok(())
    }
}

struct FakeReceiver {
    inbox: OutgoingInbox,
    wake: Arc<Condvar>,
}

impl OutgoingWindowReceiver for FakeReceiver {
    fn receive(&mut self) -> Option<Result<FromOutgoing, DomainError>> {
        let mut inbox = self.inbox.lock().expect("unpoisoned");
        loop {
            if let Some(item) = inbox.pop_front() {
                return item;
            }
            inbox = self.wake.wait(inbox).expect("unpoisoned");
        }
    }
}
