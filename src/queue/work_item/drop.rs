use crate::machine::{DispatchEvent, RoutineJoinError};
use crate::routine::RoutineState;

use super::WorkItem;

impl Drop for WorkItem {
    fn drop(&mut self) {
        let Some(completion) = self.dispatch_completion.take() else {
            return;
        };
        let routine_id = self.routine.id();
        let Some(machine_id) = self.dispatch_machine.take() else {
            eprintln!(
                "queued WorkItem for routine {} lost its dispatch machine identity",
                routine_id.get()
            );
            drop(completion);
            return;
        };
        let mut message = "worker dropped a queued WorkItem before execution".to_owned();
        if let Some(permit) = self.execution_permit.take() {
            drop(permit);
        } else {
            match self.routine.state() {
                Ok(RoutineState::Created | RoutineState::Runnable) => {
                    if let Err(error) = self.routine.discard() {
                        message = format!("{message}; routine rollback failed: {error}");
                    }
                }
                Ok(state) => {
                    message = format!("{message}; routine entered state {state:?}");
                }
                Err(error) => {
                    message = format!("{message}; routine state unavailable: {error}");
                }
            }
        }
        let outcome = DispatchEvent::Completed(Err(RoutineJoinError::WorkerFailed {
            machine_id,
            routine_id,
            message,
        }));
        if let Err(error) = completion.send(outcome) {
            eprintln!(
                "worker failure for routine {} could not be reported: {:?}",
                routine_id.get(),
                error.0
            );
            drop(error.0);
        }
    }
}
