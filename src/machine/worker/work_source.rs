use std::collections::VecDeque;

use crate::queue::WorkItem;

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

pub(crate) trait MachineWorkerWorkSource: Send + Sync + 'static {
    fn prepare_selection(&self, machine_id: MachineId) -> Result<(), MachineError>;

    fn fill_runqueue(
        &self,
        machine_id: MachineId,
        source: WorkerQueueSource,
        output: &mut VecDeque<WorkItem>,
        limit: usize,
    ) -> Result<usize, MachineError>;

    fn dispatch_completed(
        &self,
        machine_id: MachineId,
        routine_id: crate::routine::RoutineId,
    ) -> Result<(), MachineError>;

    fn record_failure(&self, machine_id: MachineId, message: String) -> Result<(), MachineError>;

    fn has_work(&self, machine_id: MachineId) -> Result<bool, MachineError>;
}
