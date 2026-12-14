use crate::routine::{RoutineId, RoutineRunError};
use std::error::Error;
use std::fmt;
use std::sync::mpsc::{Receiver, Sender};

/// Result delivered to the completion handle associated with a work item.
pub type WorkItemResult = Result<(), WorkItemError>;

/// Failure delivered when a queued item cannot complete normally.
#[derive(Debug)]
pub enum WorkItemError {
    /// The routine entry returned a runtime error or panic.
    Execution(RoutineRunError),
    /// The worker or transport failed before routine completion.
    WorkerFailed(String),
    /// The scheduler cancelled work before dispatch or completion.
    Cancelled(String),
    /// The sender disappeared before publishing an outcome.
    CompletionLost,
    /// The item represents a suspended continuation and has no initial entry.
    MissingExecutionPayload,
    /// The item has no scheduler-owned completion channel.
    MissingCompletionSender,
}
impl fmt::Display for WorkItemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Execution(error) => write!(f, "{error}"),
            Self::WorkerFailed(message) => write!(f, "work item worker failed: {message}"),
            Self::Cancelled(message) => write!(f, "work item cancelled: {message}"),
            Self::CompletionLost => f.write_str("work item completion was lost"),
            Self::MissingExecutionPayload => {
                f.write_str("work item continuation has no initial execution payload")
            }
            Self::MissingCompletionSender => {
                f.write_str("work item has no scheduler completion sender")
            }
        }
    }
}
impl Error for WorkItemError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Execution(error) => Some(error),
            Self::WorkerFailed(_)
            | Self::Cancelled(_)
            | Self::CompletionLost
            | Self::MissingExecutionPayload => None,
            Self::MissingCompletionSender => None,
        }
    }
}

/// One-shot sender owned by a WorkItem until execution or failure is reported.
#[derive(Debug)]
pub struct WorkCompletionSender(pub(super) Sender<WorkItemResult>);
impl WorkCompletionSender {
    /// Publishes the final result to the associated completion handle.
    ///
    /// # Errors
    /// Returns CompletionLost if the completion receiver has already been dropped.
    pub fn send(self, result: WorkItemResult) -> Result<(), WorkItemError> {
        match self.0.send(result) {
            Ok(()) => Ok(()),
            Err(error) => {
                drop(error.0);
                Err(WorkItemError::CompletionLost)
            }
        }
    }
}

/// Wait handle for the result associated with a WorkItem.
#[derive(Debug)]
pub struct WorkItemCompletionHandle {
    pub(super) routine_id: RoutineId,
    pub(super) receiver: Receiver<WorkItemResult>,
}
impl WorkItemCompletionHandle {
    /// Returns the identity of the routine associated with this result.
    pub fn routine_id(&self) -> RoutineId {
        self.routine_id
    }

    /// Waits for the one-shot completion result.
    ///
    /// # Errors
    /// Returns execution, worker, cancellation, or CompletionLost errors.
    pub fn join(self) -> WorkItemResult {
        self.receiver
            .recv()
            .unwrap_or(Err(WorkItemError::CompletionLost))
    }
}
