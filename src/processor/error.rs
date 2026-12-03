use crate::queue::{QueueError, WorkItem};
use crate::routine::{RoutineError, RoutineId, RoutineState};
use std::error::Error;
use std::fmt;

/// Failure while configuring or using a Processor.
#[derive(Debug)]
pub enum ProcessorError {
    /// A Processor pool cannot contain zero Processors.
    EmptyPool,
    /// The operating system could not report the available parallelism.
    ParallelismUnavailable(std::io::Error),
    /// The Processor is already associated with a thread.
    AlreadyOwned,
    /// The current thread does not own this Processor.
    NotOwner,
    /// A routine was already present in this local queue.
    DuplicateRoutine(RoutineId),
    /// Only published routines can enter a Processor-local queue.
    RoutineNotRunnable {
        /// Identifier of the rejected routine.
        routine_id: RoutineId,
        /// State observed during queue admission.
        state: RoutineState,
    },
    /// Queue storage and its duplicate index no longer agree.
    QueueInvariantViolation(RoutineId),
    /// The Processor state/queue lock was poisoned.
    LockPoisoned(String),
    /// A local queue admission or retrieval failed.
    Queue(QueueError),
    /// A full WorkItem was requested through the legacy routine-only dequeue API.
    /// The original item is retained here and can be recovered without losing its payload.
    WorkItemRequiresFullDequeue(WorkItem),
    /// A routine lifecycle query failed.
    Routine(RoutineError),
}
impl fmt::Display for ProcessorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPool => f.write_str("Processor pool must not be empty"),
            Self::ParallelismUnavailable(error) => {
                write!(f, "could not determine available parallelism: {error}")
            }
            Self::AlreadyOwned => f.write_str("Processor is already bound"),
            Self::NotOwner => f.write_str("current thread does not own the Processor"),
            Self::DuplicateRoutine(id) => write!(f, "routine {} is already queued", id.get()),
            Self::RoutineNotRunnable { routine_id, state } => {
                write!(f, "routine {} is {state:?}, not Runnable", routine_id.get())
            }
            Self::QueueInvariantViolation(id) => write!(
                f,
                "Processor queue index is inconsistent for routine {}",
                id.get()
            ),
            Self::LockPoisoned(message) => {
                write!(f, "Processor state lock was poisoned: {message}")
            }
            Self::Queue(error) => error.fmt(f),
            Self::WorkItemRequiresFullDequeue(item) => write!(
                f,
                "work item for routine {} contains a payload; use dequeue_work_item",
                item.routine_id().get()
            ),
            Self::Routine(error) => write!(f, "could not inspect routine: {error}"),
        }
    }
}
impl Error for ProcessorError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ParallelismUnavailable(error) => Some(error),
            Self::Queue(error) => Some(error),
            Self::Routine(error) => Some(error),
            Self::EmptyPool
            | Self::AlreadyOwned
            | Self::NotOwner
            | Self::DuplicateRoutine(_)
            | Self::RoutineNotRunnable { .. }
            | Self::QueueInvariantViolation(_)
            | Self::LockPoisoned(_)
            | Self::WorkItemRequiresFullDequeue(_) => None,
        }
    }
}
impl From<RoutineError> for ProcessorError {
    fn from(error: RoutineError) -> Self {
        Self::Routine(error)
    }
}
