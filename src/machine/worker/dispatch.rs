use crate::machine::{ReusableReceiver, ReusableSender, bounded_channel};
use crossbeam_deque::{Injector, Stealer, Worker as LocalDeque};
use std::panic::UnwindSafe;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::routine::{ExecutionPermit, Routine};
use super::control::WorkerControl;

use super::super::identity::MachineId;
use super::super::join::DispatchEvent;

#[path = "dispatch/failure.rs"]
mod failure;
#[path = "dispatch/outcome.rs"]
mod outcome;
#[path = "dispatch/task_drop.rs"]
mod task_drop;

const COMMAND_QUEUE_CAPACITY: usize = 1;

/// A FIFO deque owned exclusively by its native worker, with a shared stealer.
pub(in crate::machine) struct WorkerRunQueue {
    pub(super) local: LocalDeque<DispatchTask>,
    stealer: Stealer<DispatchTask>,
}

impl WorkerRunQueue {
    pub(super) fn new() -> Self {
        let local = LocalDeque::new_fifo();
        let stealer = local.stealer();
        Self {
            local,
            stealer,
        }
    }
}

/// Shared lock-free ingress for tasks published by external producers.
#[derive(Clone)]
pub(in crate::machine) struct WorkerInjector(pub(super) Arc<Injector<DispatchTask>>);

impl WorkerInjector {
    pub(super) fn new() -> Self {
        Self(Arc::new(Injector::new()))
    }
}

/// Peer-stealer topology shared with every native worker.
#[derive(Clone)]
pub(in crate::machine) struct WorkerTopology {
    pub(super) stealers: Vec<Stealer<DispatchTask>>,
}

impl WorkerTopology {
    pub(super) fn from_queues(queues: &[WorkerRunQueue]) -> Self {
        Self {
            stealers: queues
                .iter()
                .map(|queue| queue.stealer.clone())
                .collect(),
        }
    }
}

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
