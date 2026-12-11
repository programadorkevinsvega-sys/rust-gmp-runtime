use std::collections::VecDeque;

use crate::queue::{WorkCompletionSender, WorkEntry, WorkItem};
use crate::routine::{ExecutionPermit, Routine, RoutineId};

use super::super::error::MachineError;
use super::super::identity::MachineId;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WorkerQueueSource {
    ProcessorLocal,
    Injection,
    Global,
    Continuation,
}

impl WorkerQueueSource {
    pub(crate) const ALL: [Self; 4] = [
        Self::ProcessorLocal,
        Self::Injection,
        Self::Global,
        Self::Continuation,
    ];
}

/// Scheduler-owned admission/lifecycle bridge. Selection order, claiming and
/// execution remain in the worker; this interface only exposes bounded source
/// extraction and terminal bookkeeping.
pub(crate) trait MachineWorkerWorkSource: Send + Sync + 'static {
    fn prepare_selection(&self, machine_id: MachineId) -> Result<(), MachineError>;

    fn fill_runqueue(
        &self,
        machine_id: MachineId,
        source: WorkerQueueSource,
        output: &mut VecDeque<WorkItem>,
        limit: usize,
    ) -> Result<usize, MachineError>;

    /// Called only after the owning worker has successfully claimed the Routine.
    fn prepare_dispatch(
        &self,
        machine_id: MachineId,
        routine: Routine,
        entry: Option<WorkEntry>,
        completion: WorkCompletionSender,
        permit: ExecutionPermit,
        origin_machine_id: MachineId,
    ) -> Result<Option<WorkItem>, MachineError>;

    /// Completes a failed claim without moving the claim operation back into Scheduler.
    fn dispatch_claim_failed(
        &self,
        machine_id: MachineId,
        routine_id: RoutineId,
        is_continuation: bool,
        completion: WorkCompletionSender,
        message: String,
    ) -> Result<(), MachineError>;

    fn dispatch_completed(
        &self,
        machine_id: MachineId,
        routine_id: RoutineId,
    ) -> Result<(), MachineError>;

    fn record_failure(&self, machine_id: MachineId, message: String) -> Result<(), MachineError>;

    fn has_work(&self, machine_id: MachineId) -> Result<bool, MachineError>;
}
