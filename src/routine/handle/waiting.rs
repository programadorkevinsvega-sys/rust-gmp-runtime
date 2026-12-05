use std::sync::Arc;

use super::super::error::RoutineError;
use super::super::state::{RoutineCompletion, RoutineState};
use super::{Routine, WakeNotifier};

impl Routine {
    /// Makes a waiting routine eligible after its operation completes.
    ///
    /// The notifier is acquired before changing the lifecycle. If publication
    /// fails, the transition is rolled back while the routine is still
    /// unclaimed, so a failed wake cannot strand it in Runnable.
    ///
    /// # Errors
    ///
    /// Returns an error if the lifecycle lock is poisoned, the notifier cannot
    /// be accessed, publication fails, or the routine is not in `Waiting`.
    pub fn wake(&self) -> Result<(), RoutineError> {
        let notifier =
            self.inner
                .wake_notifier
                .lock()
                .map_err(|error| RoutineError::ContextTransfer {
                    message: format!("routine wake notifier lock poisoned: {error}"),
                })?;

        let mut lifecycle = self.inner.lock_lifecycle()?;
        if let Some(notifier) = notifier.as_ref() {
            // Keep the lifecycle lock across publication. A worker may observe
            // the queue entry immediately, but cannot claim the routine until
            // publication commits; on failure the prior state and metrics are
            // restored before the lock is released.
            lifecycle.transition_from_with_rollback(
                RoutineState::Waiting,
                RoutineState::Runnable,
                None,
                None,
                || notifier.notify(self.id()),
            )
        } else {
            lifecycle.transition_from(RoutineState::Waiting, RoutineState::Runnable, None, None)
        }
    }

    pub(crate) fn install_wake_notifier(
        &self,
        wake_notifier: Arc<WakeNotifier>,
    ) -> Result<(), RoutineError> {
        let mut slot =
            self.inner
                .wake_notifier
                .lock()
                .map_err(|error| RoutineError::ContextTransfer {
                    message: format!("routine wake notifier lock poisoned: {error}"),
                })?;
        *slot = Some(wake_notifier);
        Ok(())
    }

    pub(crate) fn cancel_waiting(&self) -> Result<(), RoutineError> {
        let mut lifecycle = self.inner.lock_lifecycle()?;
        let current = lifecycle.state();
        if !matches!(current, RoutineState::Waiting | RoutineState::Runnable) {
            return Err(RoutineError::InvalidTransition {
                current,
                requested: RoutineState::Dead,
            });
        }
        lifecycle.transition(RoutineState::Dead, Some(RoutineCompletion::Abandoned), None)
    }
}
