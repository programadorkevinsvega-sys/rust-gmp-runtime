use super::errors::{lock_state, wait};
use super::{ReusableSender, SendError, TrySendError};
use std::sync::Arc;
use std::sync::atomic::Ordering;

impl<T> ReusableSender<T> {
    pub(crate) fn try_send(&self, value: T) -> Result<(), TrySendError<T>> {
        let mut state = lock_state(&self.shared);
        if state.closed || !state.receiver_alive {
            return Err(TrySendError::Closed(value));
        }
        if state.queue.len() >= self.shared.capacity {
            return Err(TrySendError::Full(value));
        }
        state.queue.push_back(value);
        self.shared
            .wake_notifications
            .fetch_add(1, Ordering::Relaxed);
        self.shared.not_empty.notify_one();
        Ok(())
    }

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
