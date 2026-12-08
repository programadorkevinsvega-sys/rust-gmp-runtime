use crate::machine::{ReusableReceiver, ReusableSender, bounded_channel};
use std::panic::UnwindSafe;

use crate::routine::{ExecutionPermit, Routine};

use super::super::identity::MachineId;
use super::super::join::DispatchEvent;

#[path = "dispatch/failure.rs"]
mod failure;
#[path = "dispatch/outcome.rs"]
mod outcome;
#[path = "dispatch/task_drop.rs"]
mod task_drop;

const COMMAND_QUEUE_CAPACITY: usize = 64;

pub(super) enum WorkerCommand {
    Run(DispatchTask),
    Stop,
}

pub(super) struct DispatchTask {
    machine_id: MachineId,
    routine: Option<Routine>,
    permit: Option<ExecutionPermit>,
    entry: Option<Box<dyn FnOnce() + Send + UnwindSafe>>,
    completion: Option<ReusableSender<DispatchEvent>>,
}

impl DispatchTask {
    pub(super) fn new<F>(
        machine_id: MachineId,
        routine: Routine,
        permit: ExecutionPermit,
        entry: F,
    ) -> (Self, crate::machine::RoutineJoinHandle)
    where
        F: FnOnce() + Send + UnwindSafe + 'static,
    {
        Self::new_with_entry(machine_id, routine, permit, Some(Box::new(entry)))
    }

    pub(super) fn new_continuation(
        machine_id: MachineId,
        routine: Routine,
        permit: ExecutionPermit,
        completion: ReusableSender<DispatchEvent>,
    ) -> Self {
        Self {
            machine_id,
            routine: Some(routine),
            permit: Some(permit),
            entry: None,
            completion: Some(completion),
        }
    }

    fn new_with_entry(
        machine_id: MachineId,
        routine: Routine,
        permit: ExecutionPermit,
        entry: Option<Box<dyn FnOnce() + Send + UnwindSafe>>,
    ) -> (Self, crate::machine::RoutineJoinHandle) {
        let (completion, receiver) = bounded_channel(1);
        let routine_id = routine.id();
        (
            Self {
                machine_id,
                routine: Some(routine),
                permit: Some(permit),
                entry,
                completion: Some(completion),
            },
            crate::machine::RoutineJoinHandle::new(machine_id, routine_id, receiver),
        )
    }

    #[inline]
    pub(super) fn routine(&self) -> &Routine {
        match self.routine.as_ref() {
            Some(routine) => routine,
            None => std::process::abort(),
        }
    }

    pub(super) fn take_routine(&mut self) -> Routine {
        match self.routine.take() {
            Some(routine) => routine,
            None => std::process::abort(),
        }
    }

    pub(super) fn take_permit(&mut self) -> Option<ExecutionPermit> {
        self.permit.take()
    }

    pub(super) fn take_entry(&mut self) -> Option<Box<dyn FnOnce() + Send + UnwindSafe>> {
        self.entry.take()
    }
}

pub(super) fn command_channel() -> (
    ReusableSender<WorkerCommand>,
    ReusableReceiver<WorkerCommand>,
) {
    // This is a bounded backlog, not a routine-count limit: senders block
    // under pressure, and the scheduler retains work in its own queues. The
    // buffer is allocated once and reused instead of allocating per command.
    bounded_channel(COMMAND_QUEUE_CAPACITY)
}

#[cfg(test)]
#[path = "dispatch/tests.rs"]
mod tests;
