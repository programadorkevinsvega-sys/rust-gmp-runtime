mod buffer;
mod errors;
mod receiver;
mod sender;

use buffer::QueueBuffer;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Condvar, Mutex};

struct State<T> {
    queue: QueueBuffer<T>,
    senders: usize,
    receiver_alive: bool,
    closed: bool,
}

struct Shared<T> {
    capacity: usize,
    state: Mutex<State<T>>,
    not_empty: Condvar,
    not_full: Condvar,
    spin_attempts: AtomicU64,
    spin_hits: AtomicU64,
    park_calls: AtomicU64,
    park_wait_ns: AtomicU64,
    wake_notifications: AtomicU64,
}

/// Multi-producer sender backed by a preallocated bounded queue. Sends block
/// when full; queue growth and per-message heap nodes are never used.
pub(crate) struct ReusableSender<T> {
    shared: Arc<Shared<T>>,
}

/// Single-consumer receiver paired with a reusable bounded sender.
pub(crate) struct ReusableReceiver<T> {
    shared: Arc<Shared<T>>,
}

pub(crate) struct SendError<T>(pub T);

pub(crate) enum TrySendError<T> {
    Full(T),
    Closed(T),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RecvError;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ReceiveMetrics {
    pub spin_attempts: u64,
    pub spin_hits: u64,
    pub park_calls: u64,
    pub park_wait_ns: u64,
    pub wake_notifications: u64,
}

/// Creates a bounded channel whose message storage is allocated up front.
pub(crate) fn bounded_channel<T>(capacity: usize) -> (ReusableSender<T>, ReusableReceiver<T>) {
    assert!(capacity > 0, "bounded channel capacity must be nonzero");
    let shared = Arc::new(Shared {
        capacity,
        state: Mutex::new(State {
            queue: QueueBuffer::with_capacity(capacity),
            senders: 1,
            receiver_alive: true,
            closed: false,
        }),
        not_empty: Condvar::new(),
        not_full: Condvar::new(),
        spin_attempts: AtomicU64::new(0),
        spin_hits: AtomicU64::new(0),
        park_calls: AtomicU64::new(0),
        park_wait_ns: AtomicU64::new(0),
        wake_notifications: AtomicU64::new(0),
    });
    (
        ReusableSender {
            shared: Arc::clone(&shared),
        },
        ReusableReceiver { shared },
    )
}

#[cfg(test)]
mod tests;
