use crate::stack::admission::VmaAdmission;
use crate::stack::error::StackError;
use crate::stack::vma::{VmaSnapshot, read_vma_snapshot};
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{MutexGuard};

use super::Admission;

impl Admission {
    pub fn snapshot(&self) -> Result<VmaSnapshot, StackError> {
        self.snapshot_with(read_vma_snapshot)
    }

    #[cfg(test)]
    pub(super) fn snapshot_using(
        &self,
        read: impl Fn() -> Result<VmaSnapshot, StackError>,
    ) -> Result<VmaSnapshot, StackError> {
        self.snapshot_with(read)
    }

    fn snapshot_with(
        &self,
        read: impl Fn() -> Result<VmaSnapshot, StackError>,
    ) -> Result<VmaSnapshot, StackError> {
        if self.margin.is_none() {
            return read();
        }
        loop {
            let mut state = self.lock()?;
            if state.is_refreshing() {
                let generation = state.snapshot_generation();
                state = self.wait(state)?;
                let snapshot = (state.snapshot_generation() != generation)
                    .then(|| state.snapshot())
                    .flatten();
                drop(state);
                if let Some(snapshot) = snapshot {
                    return Ok(snapshot);
                }
                continue;
            }
            let token = state.begin_refresh().ok_or(StackError::MetricsOverflow)?;
            drop(state);
            self.refresh_with(token, &read)?;
            let state = self.lock()?;
            return state.snapshot().ok_or(StackError::MalformedVmaLimit);
        }
    }

    pub(super) fn refresh(&self, token: crate::stack::admission::RefreshToken) -> Result<(), StackError> {
        self.refresh_with(token, read_vma_snapshot)
    }

    fn refresh_with(
        &self,
        token: crate::stack::admission::RefreshToken,
        read: impl FnOnce() -> Result<VmaSnapshot, StackError>,
    ) -> Result<(), StackError> {
        let observed = read();
        let mut state = self.lock()?;
        let result = state.finish_refresh(observed, token);
        self.changed.notify_all();
        result
    }

    fn lock(&self) -> Result<MutexGuard<'_, VmaAdmission>, StackError> {
        self.state
            .lock()
            .map_err(|error| StackError::AdmissionPoisoned {
                message: error.to_string(),
            })
    }

    pub(super) fn wait<'a>(
        &self,
        state: MutexGuard<'a, VmaAdmission>,
    ) -> Result<MutexGuard<'a, VmaAdmission>, StackError> {
        #[cfg(test)]
        self.refresh_waiters.fetch_add(1, Ordering::AcqRel);
        let result = self.changed.wait(state);
        #[cfg(test)]
        self.refresh_waiters.fetch_sub(1, Ordering::AcqRel);
        result.map_err(|error| StackError::AdmissionPoisoned {
            message: error.to_string(),
        })
    }

    #[cfg(test)]
    pub(super) fn refresh_waiters_for_test(&self) -> usize {
        self.refresh_waiters.load(Ordering::Acquire)
    }
}
