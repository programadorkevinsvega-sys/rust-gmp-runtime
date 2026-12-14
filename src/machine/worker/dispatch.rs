use crate::machine::{MachineError, ReusableReceiver, ReusableSender, bounded_channel};
use std::panic::UnwindSafe;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::control::WorkerControl;
use crate::queue::{MachineDispatchParts, WorkItem};
use crate::routine::{ExecutionPermit, Routine};

use super::super::identity::MachineId;
use super::super::join::DispatchEvent;

#[path = "dispatch/failure.rs"]
mod failure;
#[path = "dispatch/outcome.rs"]
mod outcome;
#[path = "dispatch/task_drop.rs"]
mod task_drop;

const COMMAND_QUEUE_CAPACITY: usize = 1;

/// Commands are notifications only; work payloads live in the runqueues.
pub(super) enum WorkerCommand {
    Wake,
    Stop,
}

pub(in crate::machine) struct WorkerWakeChannel {
    pub(super) sender: ReusableSender<WorkerCommand>,
    pub(super) receiver: ReusableReceiver<WorkerCommand>,
    pub(super) pending: Arc<AtomicBool>,
}

pub(in crate::machine) struct WorkerWakeSignal {
    pub(super) sender: ReusableSender<WorkerCommand>,
    pub(super) pending: Arc<AtomicBool>,
    pub(super) control: Arc<WorkerControl>,
}

pub(super) struct DispatchTask {
    machine_id: MachineId,
    origin_machine_id: MachineId,
    routine: Option<Routine>,
    permit: Option<ExecutionPermit>,
    entry: Option<Box<dyn FnOnce() + Send + UnwindSafe>>,
    completion: Option<ReusableSender<DispatchEvent>>,
}

impl DispatchTask {
    pub(super) fn from_work_item(
        machine_id: MachineId,
        item: WorkItem,
    ) -> Result<Self, MachineError> {
        let MachineDispatchParts {
            routine,
            entry,
            permit,
            completion,
            machine_id: origin_machine_id,
        } = item.into_machine_dispatch_parts();
        let routine_id = routine.id();
        let permit = permit.ok_or_else(|| MachineError::WorkerFailed {
            machine_id,
            message: format!(
                "queued WorkItem for routine {} has no execution permit",
                routine_id.get()
            ),
        })?;
        if permit.routine_id() != routine_id {
            return Err(MachineError::Routine(
                crate::routine::RoutineError::ExecutionPermitMismatch,
            ));
        }
        let completion = completion.ok_or_else(|| MachineError::WorkerFailed {
            machine_id,
            message: format!(
                "queued WorkItem for routine {} has no dispatch completion channel",
                routine_id.get()
            ),
        })?;
        let origin_machine_id = origin_machine_id.ok_or_else(|| MachineError::WorkerFailed {
            machine_id,
            message: format!(
                "queued WorkItem for routine {} has no originating machine",
                routine_id.get()
            ),
        })?;
        Ok(Self {
            machine_id,
            origin_machine_id,
            routine: Some(routine),
            permit: Some(permit),
            entry,
            completion: Some(completion),
        })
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

    pub(super) fn origin_machine_id(&self) -> MachineId {
        self.origin_machine_id
    }
}

pub(super) fn command_channel() -> WorkerWakeChannel {
    let (sender, receiver) = bounded_channel(COMMAND_QUEUE_CAPACITY);
    WorkerWakeChannel {
        sender,
        receiver,
        pending: Arc::new(AtomicBool::new(false)),
    }
}

#[cfg(test)]
#[path = "dispatch/tests.rs"]
mod tests;
