mod buffer;

use buffer::QueueBuffer;
use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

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

impl<T> ReusableSender<T> {
    pub(crate) fn send(&self, value: T) -> Result<(), SendError<T>> {
        let mut state = lock_state(&self.shared);
        loop {
            if state.closed || !state.receiver_alive {
                return Err(SendError(value));
            }
            if state.queue.len() < self.shared.capacity {
                state.queue.push_back(value);
                self.shared
                    .wake_notifications
                    .fetch_add(1, Ordering::Relaxed);
                self.shared.not_empty.notify_one();
                return Ok(());
            }
            state = wait(&self.shared.not_full, state);
        }
    }
}

impl<T> Clone for ReusableSender<T> {
    fn clone(&self) -> Self {
        let shared = Arc::clone(&self.shared);
        lock_state(&shared).senders += 1;
        Self { shared }
    }
}

impl<T> Drop for ReusableSender<T> {
    fn drop(&mut self) {
        let mut state = lock_state(&self.shared);
        state.senders = state.senders.saturating_sub(1);
        if state.senders == 0 {
            state.closed = true;
            self.shared.not_empty.notify_all();
            self.shared.not_full.notify_all();
        }
    }
}

impl<T> ReusableReceiver<T> {
    /// Receives a value after a bounded busy-spin, then parks on the condition variable.
    ///
    /// Spinning is deliberately bounded and configured by the worker. The final
    /// empty check and Condvar wait happen while holding the same mutex used by
    /// senders, closing the wake-before-park window.
    pub(crate) fn recv_with_spin(&self, spin_iterations: usize) -> Result<T, RecvError> {
        for _ in 0..spin_iterations {
            self.shared.spin_attempts.fetch_add(1, Ordering::Relaxed);
            match self.shared.state.try_lock() {
                Ok(mut state) => {
                    if let Some(value) = state.queue.pop_front() {
                        self.shared.spin_hits.fetch_add(1, Ordering::Relaxed);
                        self.shared.not_full.notify_one();
                        return Ok(value);
                    }
                    if state.closed {
                        return Err(RecvError);
                    }
                }
                Err(std::sync::TryLockError::Poisoned(error)) => {
                    let mut state = error.into_inner();
                    if let Some(value) = state.queue.pop_front() {
                        self.shared.spin_hits.fetch_add(1, Ordering::Relaxed);
                        self.shared.not_full.notify_one();
                        return Ok(value);
                    }
                    if state.closed {
                        return Err(RecvError);
                    }
                }
                Err(std::sync::TryLockError::WouldBlock) => {}
            }
            std::hint::spin_loop();
        }
        self.recv()
    }

    /// Returns cumulative receive-side spin, park, and wake counters.
    pub(crate) fn metrics_snapshot(&self) -> ReceiveMetrics {
        ReceiveMetrics {
            spin_attempts: self.shared.spin_attempts.load(Ordering::Relaxed),
            spin_hits: self.shared.spin_hits.load(Ordering::Relaxed),
            park_calls: self.shared.park_calls.load(Ordering::Relaxed),
            park_wait_ns: self.shared.park_wait_ns.load(Ordering::Relaxed),
            wake_notifications: self.shared.wake_notifications.load(Ordering::Relaxed),
        }
    }

    pub(crate) fn recv(&self) -> Result<T, RecvError> {
        let mut state = lock_state(&self.shared);
        loop {
            if let Some(value) = state.queue.pop_front() {
                self.shared.not_full.notify_one();
                return Ok(value);
            }
            if state.closed {
                return Err(RecvError);
            }
            self.shared.park_calls.fetch_add(1, Ordering::Relaxed);
            let parked_at = Instant::now();
            state = wait(&self.shared.not_empty, state);
            let waited = parked_at.elapsed().as_nanos().min(u64::MAX as u128) as u64;
            self.shared
                .park_wait_ns
                .fetch_add(waited, Ordering::Relaxed);
        }
    }
}

impl<T> Drop for ReusableReceiver<T> {
    fn drop(&mut self) {
        let queued = {
            let mut state = lock_state(&self.shared);
            state.receiver_alive = false;
            state.closed = true;
            let queued = state.queue.take();
            self.shared.not_empty.notify_all();
            self.shared.not_full.notify_all();
            queued
        };
        drop(queued);
    }
}

impl<T> fmt::Debug for ReusableSender<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ReusableSender")
            .field("capacity", &self.shared.capacity)
            .finish()
    }
}

impl<T> fmt::Debug for ReusableReceiver<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ReusableReceiver")
            .field("capacity", &self.shared.capacity)
            .finish()
    }
}

impl<T> fmt::Debug for SendError<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SendError(..)")
    }
}

impl<T> fmt::Display for SendError<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("channel receiver is closed")
    }
}

impl<T> Error for SendError<T> {}

impl fmt::Display for RecvError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("channel is closed")
    }
}

impl Error for RecvError {}

fn lock_state<T>(shared: &Shared<T>) -> MutexGuard<'_, State<T>> {
    shared
        .state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn wait<'a, T>(condition: &Condvar, state: MutexGuard<'a, State<T>>) -> MutexGuard<'a, State<T>> {
    condition
        .wait(state)
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
