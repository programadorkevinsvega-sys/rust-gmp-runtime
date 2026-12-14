use std::error::Error;
use std::fmt;

use super::WorkItem;
use crate::routine::{RoutineId, RoutineState};

/// Why a queue rejected an item. Rejection never destroys the item or its payload.
#[derive(Debug)]
pub enum QueueError {
    /// Scheduler admission has been closed.
    AdmissionClosed,
    /// Requested Processor identity does not exist in the owning pool.
    UnknownProcessor(usize),
    /// Queue capacity was configured as zero.
    InvalidCapacity,
    /// No worker accepted the work item for publication.
    WorkerUnavailable(String),
    /// The queue has reached its configured capacity.
    Full {
        /// Configured maximum number of entries.
        capacity: usize,
    },
    /// The same routine identity is already queued.
    DuplicateRoutine(RoutineId),
    /// Only published Runnable routines may be admitted.
    RoutineNotRunnable {
        /// Identity of the rejected routine.
        routine_id: RoutineId,
        /// Lifecycle state observed during admission.
        state: RoutineState,
    },
    /// A routine whose stack context has already started must be republished only by Scheduler.
    RoutineAlreadyStarted(RoutineId),
    /// The routine lifecycle could not be inspected.
    Routine(String),
    /// Queue synchronization failed because its mutex was poisoned.
    LockPoisoned(String),
    /// Queue storage and its duplicate index disagree.
    InvariantViolation(RoutineId),
}
impl fmt::Display for QueueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AdmissionClosed => f.write_str("queue admission is closed"),
            Self::UnknownProcessor(index) => write!(f, "unknown Processor index {index}"),
            Self::InvalidCapacity => f.write_str("queue capacity must be non-zero"),
            Self::WorkerUnavailable(message) => write!(f, "worker publication failed: {message}"),
            Self::Full { capacity } => write!(f, "queue is full (capacity {capacity})"),
            Self::DuplicateRoutine(id) => write!(f, "routine {} is already queued", id.get()),
            Self::RoutineNotRunnable { routine_id, state } => {
                write!(f, "routine {} is {state:?}, not Runnable", routine_id.get())
            }
            Self::RoutineAlreadyStarted(id) => write!(
                f,
                "routine {} already owns a suspended or active stack continuation",
                id.get()
            ),
            Self::Routine(message) => write!(f, "could not inspect routine: {message}"),
            Self::LockPoisoned(message) => write!(f, "queue lock poisoned: {message}"),
            Self::InvariantViolation(id) => {
                write!(f, "queue index mismatch for routine {}", id.get())
            }
        }
    }
}
impl Error for QueueError {}

/// Rejected admission carrying the original item back to its producer.
#[derive(Debug)]
pub struct RejectedWorkItem {
    error: QueueError,
    item: WorkItem,
}
impl RejectedWorkItem {
    pub(crate) fn new(error: QueueError, item: WorkItem) -> Self {
        Self { error, item }
    }
    /// Returns the admission failure.
    pub fn error(&self) -> &QueueError {
        &self.error
    }
    /// Recovers both the failure reason and the exact, unconsumed item.
    pub fn into_parts(self) -> (QueueError, WorkItem) {
        (self.error, self.item)
    }
    /// Recovers the exact, unconsumed item for retry or alternate admission.
    pub fn into_item(self) -> WorkItem {
        self.item
    }
}
impl fmt::Display for RejectedWorkItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}
impl Error for RejectedWorkItem {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.error)
    }
}
