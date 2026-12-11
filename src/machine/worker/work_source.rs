use std::collections::VecDeque;

use crate::queue::{WorkCompletionSender, WorkEntry, WorkItem, WorkItemError};
use crate::routine::{ExecutionPermit, Routine, RoutineId};

use super::super::error::MachineError;
use super::super::identity::MachineId;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WorkerQueueSource {
    /// Legacy Processor-local source retained for Machine test adapters.
    ProcessorLocal,
    /// Legacy scheduler injection source; production submissions use WorkerInjector.
    Injection,
    Global,
    Continuation,
}

impl WorkerQueueSource {
    /// Production workers poll only shared scheduler sources here. Processor-local
    /// and injection work are handled by worker-owned runqueues and injectors.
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

    /// Reserves a bounded execution slice before the worker drains its own Injector.
    fn reserve_worker_batch(
        &self,
        _machine_id: MachineId,
        limit: usize,
    ) -> Result<usize, MachineError> {
        Ok(limit)
    }

    /// Accounts work moved from an Injector into the worker-owned deque.
    fn finish_worker_batch(
        &self,
        _machine_id: MachineId,
        _requested: usize,
        _consumed: usize,
        _produced: usize,
    ) -> Result<(), MachineError> {
        Ok(())
    }

    /// Called only after the owning worker has successfully claimed the Routine.
    fn prepare_dispatch(
        &self,
        machine_id: MachineId,
        _routine: Routine,
        _entry: Option<WorkEntry>,
        _completion: WorkCompletionSender,
        _permit: ExecutionPermit,
        _origin_machine_id: MachineId,
    ) -> Result<Option<WorkItem>, MachineError> {
        Err(MachineError::WorkerFailed {
            machine_id,
            message: "worker work source does not implement dispatch preparation".into(),
        })
    }

    /// Completes a failed claim without moving the claim operation back into Scheduler.
    fn dispatch_claim_failed(
        &self,
        _machine_id: MachineId,
        _routine_id: RoutineId,
        _is_continuation: bool,
        completion: WorkCompletionSender,
        message: String,
    ) -> Result<(), MachineError> {
        drop(completion.send(Err(WorkItemError::WorkerFailed(message))));
        Ok(())
    }

    fn dispatch_completed(
        &self,
        machine_id: MachineId,
        routine_id: RoutineId,
    ) -> Result<(), MachineError>;

    fn record_failure(&self, machine_id: MachineId, message: String) -> Result<(), MachineError>;

    fn can_dispatch(&self, _machine_id: MachineId) -> Result<bool, MachineError> {
        Ok(true)
    }

    fn has_work(&self, machine_id: MachineId) -> Result<bool, MachineError>;
}
