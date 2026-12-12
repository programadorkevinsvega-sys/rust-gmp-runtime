use super::errors::{lock_state, wait};
use super::{ReceiveMetrics, RecvError, ReusableReceiver};
use std::sync::atomic::Ordering;
use std::time::Instant;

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
