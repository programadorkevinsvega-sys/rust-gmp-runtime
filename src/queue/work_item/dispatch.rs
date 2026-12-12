use crate::machine::{DispatchEvent, MachineId, ReusableSender};
use crate::routine::ExecutionPermit;

use super::super::completion::WorkCompletionSender;
use super::{MachineDispatchParts, WorkEntry, WorkItem};

impl WorkItem {
    /// Returns true when this item already carries a Machine dispatch permit/channel.
    /// Scheduler-admitted items remain unclaimed until a worker pops them.
    pub(crate) fn is_machine_dispatch(&self) -> bool {
        self.execution_permit.is_some() || self.dispatch_completion.is_some()
    }

    /// Creates a queue item for a suspended continuation and preserves its last
    /// execution worker for accurate migration accounting on the next resume.
    /// The stack and instruction pointer remain owned by Routine.
    pub(crate) fn from_continuation(
        routine: crate::routine::Routine,
        completion: WorkCompletionSender,
        last_machine_id: MachineId,
    ) -> Self {
        Self {
            routine,
            entry: None,
            completion_sender: Some(completion.0),
            completion_receiver: None,
            execution_permit: None,
            dispatch_completion: None,
            dispatch_machine: None,
            dispatch_origin_machine: Some(last_machine_id),
            legacy_routine_only: false,
        }
    }

    /// Returns the worker that last executed this item, if it is a continuation.
    pub(crate) fn dispatch_origin_machine(&self) -> Option<MachineId> {
        self.dispatch_origin_machine
    }

    /// Creates a machine-queue item with an exclusive permit and dispatch channel.
    pub(crate) fn for_machine_dispatch(
        machine_id: MachineId,
        routine: crate::routine::Routine,
        entry: Option<WorkEntry>,
        permit: ExecutionPermit,
        completion: ReusableSender<DispatchEvent>,
    ) -> Self {
        Self::for_machine_dispatch_from(machine_id, machine_id, routine, entry, permit, completion)
    }

    /// Creates a dispatch item while preserving the worker that last ran a continuation.
    pub(crate) fn for_machine_dispatch_from(
        machine_id: MachineId,
        origin_machine_id: MachineId,
        routine: crate::routine::Routine,
        entry: Option<WorkEntry>,
        permit: ExecutionPermit,
        completion: ReusableSender<DispatchEvent>,
    ) -> Self {
        Self {
            routine,
            entry,
            completion_sender: None,
            completion_receiver: None,
            execution_permit: Some(permit),
            dispatch_completion: Some(completion),
            dispatch_machine: Some(machine_id),
            dispatch_origin_machine: Some(origin_machine_id),
            legacy_routine_only: false,
        }
    }

    /// Splits a machine-queue item into execution state without losing its payload.
    pub(crate) fn into_machine_dispatch_parts(mut self) -> MachineDispatchParts {
        MachineDispatchParts {
            routine: self.routine.clone(),
            entry: self.entry.take(),
            permit: self.execution_permit.take(),
            completion: self.dispatch_completion.take(),
            machine_id: self
                .dispatch_origin_machine
                .take()
                .or_else(|| self.dispatch_machine.take()),
        }
    }
}
