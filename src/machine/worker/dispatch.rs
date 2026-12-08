use crate::machine::{ReusableReceiver, ReusableSender, bounded_channel};
use std::panic::UnwindSafe;

use crate::routine::{ExecutionPermit, Routine, RoutineState};

use super::super::identity::MachineId;
use super::super::join::{DispatchEvent, RoutineJoinError};

const COMMAND_QUEUE_CAPACITY: usize = 64;

pub(super) enum WorkerCommand {
    Run(DispatchTask),
    Stop,
}

pub(super) struct DispatchTask {
    machine_id: MachineId,
    pub(super) routine: Routine,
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
            routine,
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
                routine,
                permit: Some(permit),
                entry,
                completion: Some(completion),
            },
            crate::machine::RoutineJoinHandle::new(machine_id, routine_id, receiver),
        )
    }

    pub(super) fn take_permit(&mut self) -> Option<ExecutionPermit> {
        self.permit.take()
    }

    pub(super) fn take_entry(&mut self) -> Option<Box<dyn FnOnce() + Send + UnwindSafe>> {
        self.entry.take()
    }

    pub(super) fn complete(mut self, outcome: Result<(), RoutineJoinError>) {
        self.send_completion(outcome);
    }

    pub(super) fn waiting(mut self) {
        if let Some(completion) = self.completion.take() {
            let event = DispatchEvent::Waiting(self.routine.clone(), completion.clone());
            if let Err(error) = completion.send(event) {
                if let DispatchEvent::Waiting(routine, sender) = error.0 {
                    if let Err(error) = routine.cancel_waiting() {
                        eprintln!(
                            "failed to cancel orphaned waiting routine {}: {error}",
                            routine.id().get()
                        );
                    }
                    drop(sender);
                }
            }
        }
        drop(self.permit.take());
    }

    pub(super) fn yielded(mut self) {
        if let Some(completion) = self.completion.take() {
            #[cfg(feature = "allocation-instrumentation")]
            let event = {
                let _stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
                    self.machine_id.index(),
                    crate::metrics::allocation_instrumentation::AllocationStage::YieldEventConstruction,
                );
                DispatchEvent::Yielded(self.routine.clone(), completion.clone())
            };
            #[cfg(not(feature = "allocation-instrumentation"))]
            let event = DispatchEvent::Yielded(self.routine.clone(), completion.clone());
            #[cfg(feature = "allocation-instrumentation")]
            let _send_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
                self.machine_id.index(),
                crate::metrics::allocation_instrumentation::AllocationStage::YieldEventSend,
            );
            if let Err(error) = completion.send(event) {
                if let DispatchEvent::Yielded(routine, sender) = error.0 {
                    if let Err(error) = routine.discard() {
                        eprintln!(
                            "failed to discard orphaned continuation {}: {error}",
                            routine.id().get()
                        );
                    }
                    drop(sender);
                }
            }
        }
        // The permit was disarmed by yield_from_context before the context switch.
        drop(self.permit.take());
    }

    pub(super) fn fail(mut self, machine_id: MachineId, message: String) {
        self.fail_if_pending(machine_id, message);
    }

    fn send_completion(&mut self, outcome: Result<(), RoutineJoinError>) {
        if let Some(completion) = self.completion.take() {
            #[cfg(feature = "allocation-instrumentation")]
            let _send_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
                self.machine_id.index(),
                crate::metrics::allocation_instrumentation::AllocationStage::CompletionEventSend,
            );
            if let Err(error) = completion.send(DispatchEvent::Completed(outcome)) {
                drop(error.0);
            }
        }
    }

    fn fail_if_pending(&mut self, machine_id: MachineId, message: String) {
        if self.completion.is_none() {
            return;
        }
        let message = match self.routine.state() {
            Ok(RoutineState::Created | RoutineState::Runnable) => match self.routine.discard() {
                Ok(()) => message,
                Err(error) => format!("{message}; routine rollback failed: {error}"),
            },
            Ok(_) => message,
            Err(error) => format!("{message}; routine state unavailable: {error}"),
        };
        // Publish failure only after the execution capability has been dropped.
        // Otherwise the joiner could observe failure while the routine is still Running.
        drop(self.permit.take());
        self.send_completion(Err(RoutineJoinError::WorkerFailed {
            machine_id,
            routine_id: self.routine.id(),
            message,
        }));
    }
}

impl Drop for DispatchTask {
    fn drop(&mut self) {
        // Successful yield/completion already consumed the completion sender.
        // Check before constructing the fallback String: Drop runs on every
        // dispatch, so eagerly formatting this message allocated on every resume.
        if self.completion.is_none() {
            return;
        }
        self.fail_if_pending(
            self.machine_id,
            "worker exited before dispatch completed".into(),
        );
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
