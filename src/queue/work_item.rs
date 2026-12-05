use std::error::Error;
use std::fmt;
use std::panic::UnwindSafe;
use std::sync::mpsc::{self, Receiver, Sender};
use crate::routine::{Routine, RoutineId, RoutineRunError};
/// Thread-safe, one-shot entry payload carried by a WorkItem.
pub type WorkEntry = Box<dyn FnOnce() + Send + UnwindSafe + 'static>;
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
}
impl fmt::Display for WorkItemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Execution(error) => write!(f, "{error}"),
            Self::WorkerFailed(message) => write!(f, "work item worker failed: {message}"),
            Self::Cancelled(message) => write!(f, "work item cancelled: {message}"),
            Self::CompletionLost => f.write_str("work item completion was lost"),
            Self::MissingExecutionPayload => f.write_str("work item continuation has no initial execution payload"),
        }
    }
}
impl Error for WorkItemError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Execution(error) => Some(error),
            Self::WorkerFailed(_) | Self::Cancelled(_) | Self::CompletionLost | Self::MissingExecutionPayload => None,
        }
    }
}

/// One-shot sender owned by a WorkItem until execution or failure is reported.
#[derive(Debug)]
pub struct WorkCompletionSender(Sender<WorkItemResult>);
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
    routine_id: RoutineId,
    receiver: Receiver<WorkItemResult>,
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

/// A routine, its one-shot execution payload, and its completion channel.
///
/// Queue membership does not claim the routine. The Scheduler must still obtain
/// an ExecutionPermit from Routine before handing this item to Machine.
pub struct WorkItem {
    routine: Routine,
    entry: Option<WorkEntry>,
    completion_sender: Sender<WorkItemResult>,
    completion_receiver: Option<Receiver<WorkItemResult>>,
    legacy_routine_only: bool,
}
impl WorkItem {
    /// Creates a work item with an owned, one-shot execution payload and result channel.
    pub fn new<F>(routine: Routine, entry: F) -> Self
    where
        F: FnOnce() + Send + UnwindSafe + 'static,
    {
        let (completion_sender, completion_receiver) = mpsc::channel();
        Self {
            routine,
            entry: Some(Box::new(entry)),
            completion_sender,
            completion_receiver: Some(completion_receiver),
            legacy_routine_only: false,
        }
    }

    /// Compatibility constructor for queue-only callers without an execution payload.
    ///
    /// New scheduling code should use new and supply the real one-shot closure.
    pub fn without_payload(routine: Routine) -> Self {
        let mut item = Self::new(routine, || {});
        item.legacy_routine_only = true;
        item
    }

    /// Converts a compatibility-only item to its routine without losing a real payload.
    ///
    /// Conversion is allowed only when the item was created without a payload and
    /// its completion handle was never taken. Otherwise the original item is returned.
    ///
    /// # Errors
    /// Returns the original WorkItem when it contains a real payload or an extracted completion handle.
    pub fn into_legacy_routine(self) -> Result<Routine, Self> {
        if !self.legacy_routine_only || self.completion_receiver.is_none() {
            return Err(self);
        }
        let Self { routine, .. } = self;
        Ok(routine)
    }

    /// Returns the routine carried by this item.
    pub fn routine(&self) -> &Routine {
        &self.routine
    }

    /// Returns the stable routine identifier.
    pub fn routine_id(&self) -> RoutineId {
        self.routine.id()
    }

    /// Takes the associated completion receiver exactly once, before queue admission.
    pub fn take_completion_handle(&mut self) -> Option<WorkItemCompletionHandle> {
        self.completion_receiver
            .take()
            .map(|receiver| WorkItemCompletionHandle {
                routine_id: self.routine.id(),
                receiver,
            })
    }

    /// Splits the item into its routine, entry payload, and completion sender.
    ///
    /// # Errors
    ///
    /// Returns MissingExecutionPayload when called for a suspended continuation.
    pub fn into_parts(self) -> Result<(Routine, WorkEntry, WorkCompletionSender), WorkItemError> {
        let (routine, entry, completion) = self.into_dispatch_parts();
        match entry {
            Some(entry) => Ok((routine, entry, completion)),
            None => Err(WorkItemError::MissingExecutionPayload),
        }
    }

    /// Creates a queue item for a suspended continuation. The original FnOnce
    /// has already been consumed; its stack and instruction pointer live in Routine.
    pub(crate) fn from_continuation(
        routine: Routine,
        completion: WorkCompletionSender,
    ) -> Self {
        Self {
            routine,
            entry: None,
            completion_sender: completion.0,
            completion_receiver: None,
            legacy_routine_only: false,
        }
    }

    /// Splits either an initial item or a yielded continuation without
    /// fabricating or re-executing an entry closure.
    pub(crate) fn into_dispatch_parts(
        self,
    ) -> (Routine, Option<WorkEntry>, WorkCompletionSender) {
        (
            self.routine,
            self.entry,
            WorkCompletionSender(self.completion_sender),
        )
    }
}
impl fmt::Debug for WorkItem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WorkItem")
            .field("routine_id", &self.routine.id())
            .field(
                "completion_handle_available",
                &self.completion_receiver.is_some(),
            )
            .finish_non_exhaustive()
    }
}
