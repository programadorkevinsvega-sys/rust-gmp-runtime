//! Identity, metadata, and lifecycle for stackful execution routines.

mod context_storage;
mod error;
mod handle;
mod id;
mod lifecycle;
mod metadata;
mod permit;
mod scheduling;
mod state;
mod wake;

pub use context_storage::RoutineContextInfo;
pub use error::{RoutineError, RoutinePanicPayload, RoutineRunError};
pub use handle::Routine;
pub(crate) use wake::WakeNotifier;
pub use id::{RoutineId, RoutineIdError};
pub use metadata::RoutineMetadata;
pub use permit::ExecutionPermit;
pub use scheduling::{BlockingReason, RoutineBlockingInfo, RoutineSchedulingInfo, WaitReason};
pub use state::{RoutineCompletion, RoutineState};

/// Result of one worker dispatch slice for a stackful routine.
#[derive(Debug)]
pub(crate) enum RoutineDispatchOutcome {
    /// The continuation yielded and requires another permit before resuming.
    Yielded,
    /// The routine suspended while waiting for an external event.
    Waiting,
    /// The routine reached its terminal return.
    Completed,
}

#[cfg(test)]
#[path = "backend_conformance_tests.rs"]
mod backend_conformance_tests;

#[cfg(test)]
#[path = "handle_tests.rs"]
mod handle_tests;
