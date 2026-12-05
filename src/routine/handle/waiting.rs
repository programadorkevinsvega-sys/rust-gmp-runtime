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
        let notifier = self
            .inner
            .wake_notifier
            .lock()
            .map_err(|error| RoutineError::ContextTransfer {
                message: format!("routine wake notifier lock poisoned: {error}"),
            })?;

        self.transition_from(RoutineState::Waiting, RoutineState::Runnable, None, None)?;

        if let Some(notifier) = notifier.as_ref() {
            if let Err(message) = notifier.notify(self.id()) {
                let rollback = self.transition_from(
                    RoutineState::Runnable,
                    RoutineState::Waiting,
                    None,
                    None,
                );
                let message = match rollback {
                    Ok(()) => message,
                    Err(error) => format!(
                        "{message}; failed to roll back unqueued wake transition: {error}"
                    ),
                };
                return Err(RoutineError::ContextTransfer { message });
            }
        }
        Ok(())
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
