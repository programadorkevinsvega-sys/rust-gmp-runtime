use std::error::Error;
use std::fmt;
use std::sync::mpsc::Receiver;

use crate::routine::{RoutineId, RoutineRunError};

use super::MachineId;

/// Result of waiting for a dispatched routine.
#[derive(Debug)]
pub enum RoutineJoinError {
    /// The routine's execution returned a runtime error or panic payload.
    Execution(RoutineRunError),
    /// The selected worker encountered a dispatch or completion failure.
    WorkerFailed {
        /// Worker that attempted this routine.
        machine_id: MachineId,
        /// Routine associated with the failed dispatch.
        routine_id: RoutineId,
        /// Failure details.
        message: String,
    },
    /// The worker exited before publishing the routine outcome.
    CompletionLost {
        /// Worker assigned to the routine.
        machine_id: MachineId,
        /// Routine whose result was not delivered.
        routine_id: RoutineId,
    },
}

impl fmt::Display for RoutineJoinError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Execution(error) => write!(formatter, "{error}"),
            Self::WorkerFailed {
                machine_id,
                routine_id,
                message,
            } => write!(
                formatter,
                "Machine {} failed while dispatching routine {}: {message}",
                machine_id.index(),
                routine_id.get()
            ),
            Self::CompletionLost {
                machine_id,
                routine_id,
            } => write!(
                formatter,
                "Machine {} exited before routine {} completed",
                machine_id.index(),
                routine_id.get()
            ),
        }
    }
}

impl Error for RoutineJoinError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Execution(error) => Some(error),
            Self::WorkerFailed { .. } | Self::CompletionLost { .. } => None,
        }
    }
}

/// Wait handle for one routine dispatched to a Machine worker.
#[derive(Debug)]
pub struct RoutineJoinHandle {
    machine_id: MachineId,
    routine_id: RoutineId,
    completion: Receiver<Result<(), RoutineJoinError>>,
}

impl RoutineJoinHandle {
    pub(super) fn new(
        machine_id: MachineId,
        routine_id: RoutineId,
        completion: Receiver<Result<(), RoutineJoinError>>,
    ) -> Self {
        Self {
            machine_id,
            routine_id,
            completion,
        }
    }

    /// Returns the identity of the dispatched routine.
    pub fn routine_id(&self) -> RoutineId {
        self.routine_id
    }

    /// Blocks until the routine completes or reports its execution failure.
    ///
    /// # Errors
    ///
    /// Returns the routine's panic/runtime outcome, a worker failure, or an
    /// explicit completion-loss error if the worker exits unexpectedly.
    pub fn join(self) -> Result<(), RoutineJoinError> {
        match self.completion.recv() {
            Ok(result) => result,
            Err(source) => Err(RoutineJoinError::WorkerFailed {
                machine_id: self.machine_id,
                routine_id: self.routine_id,
                message: format!("completion result channel closed: {source}"),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{RoutineJoinError, RoutineJoinHandle};
    use crate::machine::{MachineError, MachineId};
    use crate::routine::RoutineId;
    use std::error::Error;
    use std::sync::mpsc;

    #[test]
    fn public_error_variants_keep_legacy_shapes() -> Result<(), Box<dyn Error>> {
        let machine_id = MachineId::new(2);
        let routine_id = RoutineId::allocate()?;
        let panic_error = MachineError::WorkerPanicked { machine_id };
        match panic_error {
            MachineError::WorkerPanicked { machine_id: actual } => {
                assert_eq!(actual.index(), machine_id.index())
            }
            other @ (MachineError::EmptyWorkerSet
            | MachineError::UnknownMachine { .. }
            | MachineError::Routine(_)
            | MachineError::WorkerChannelClosed { .. }
            | MachineError::DispatchRejected { .. }
            | MachineError::ThreadSpawn { .. }
            | MachineError::StartupCleanup { .. }
            | MachineError::ControlPoisoned { .. }
            | MachineError::WorkerFailed { .. }) => {
                return Err(other.to_string().into());
            }
        }

        let completion_error = RoutineJoinError::CompletionLost {
            machine_id,
            routine_id,
        };
        match completion_error {
            RoutineJoinError::CompletionLost {
                machine_id: actual_machine,
                routine_id: actual_routine,
            } => {
                assert_eq!(actual_machine.index(), machine_id.index());
                assert_eq!(actual_routine, routine_id);
            }
            RoutineJoinError::Execution(error) => return Err(error.into()),
            RoutineJoinError::WorkerFailed { message, .. } => return Err(message.into()),
        }
        Ok(())
    }

    #[test]
    fn disconnected_completion_reports_receive_error_context() -> Result<(), Box<dyn Error>> {
        let (sender, receiver) = mpsc::channel();
        drop(sender);
        let routine_id = RoutineId::allocate()?;
        let handle = RoutineJoinHandle::new(MachineId::new(2), routine_id, receiver);

        let error = match handle.join() {
            Err(error) => error,
            Ok(()) => return Err("disconnected completion unexpectedly succeeded".into()),
        };
        match error {
            RoutineJoinError::WorkerFailed { message, .. } => {
                assert!(message.contains("closed"));
                Ok(())
            }
            RoutineJoinError::CompletionLost { .. } => {
                Err("disconnected completion used the incomplete error variant".into())
            }
            RoutineJoinError::Execution(error) => Err(error.into()),
        }
    }
}
