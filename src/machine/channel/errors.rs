use super::{RecvError, ReusableReceiver, ReusableSender, SendError, Shared, State};
use std::error::Error;
use std::fmt;
use std::sync::{Condvar, MutexGuard};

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

pub(super) fn lock_state<T>(shared: &Shared<T>) -> MutexGuard<'_, State<T>> {
    shared
        .state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) fn wait<'a, T>(
    condition: &Condvar,
    state: MutexGuard<'a, State<T>>,
) -> MutexGuard<'a, State<T>> {
    condition
        .wait(state)
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
