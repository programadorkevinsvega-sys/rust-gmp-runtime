use super::super::super::identity::MachineId;
use super::super::super::join::{DispatchEvent, RoutineJoinError};
use super::DispatchTask;
use crate::routine::RoutineState;

impl DispatchTask {
    pub(in crate::machine::worker) fn complete(
        mut self,
        outcome: Result<(), RoutineJoinError>,
    ) {
        #[cfg(feature = "allocation-instrumentation")]
        {
            let _routine_release = crate::metrics::allocation_instrumentation::enter_worker_stage(
                self.machine_id.index(),
                crate::metrics::allocation_instrumentation::AllocationStage::RoutineFieldRelease,
            );
            drop(self.routine.take());
        }
        #[cfg(not(feature = "allocation-instrumentation"))]
        drop(self.routine.take());
        self.send_completion(outcome);
    }

    pub(in crate::machine::worker) fn waiting(mut self) {
        if let Some(completion) = self.completion.take() {
            let routine = self.take_routine();
            let event = DispatchEvent::Waiting(routine, completion.clone());
            #[cfg(feature = "allocation-instrumentation")]
            let send_result = {
                let _send_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
                    self.machine_id.index(),
                    crate::metrics::allocation_instrumentation::AllocationStage::WaitingEventSend,
                );
                completion.send(event)
            };
            #[cfg(not(feature = "allocation-instrumentation"))]
            let send_result = completion.send(event);

            if let Err(error) = send_result {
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
            #[cfg(feature = "allocation-instrumentation")]
            {
                let _release_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
                    self.machine_id.index(),
                    crate::metrics::allocation_instrumentation::AllocationStage::WaitingSenderRelease,
                );
                drop(completion);
            }
            #[cfg(not(feature = "allocation-instrumentation"))]
            drop(completion);
        }

        #[cfg(feature = "allocation-instrumentation")]
        {
            let _release_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
                self.machine_id.index(),
                crate::metrics::allocation_instrumentation::AllocationStage::PermitRelease,
            );
            drop(self.permit.take());
        }
        #[cfg(not(feature = "allocation-instrumentation"))]
        drop(self.permit.take());
    }

    pub(in crate::machine::worker) fn yielded(mut self) {
        if let Some(completion) = self.completion.take() {
            #[cfg(feature = "allocation-instrumentation")]
            let event = {
                let _stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
                    self.machine_id.index(),
                    crate::metrics::allocation_instrumentation::AllocationStage::YieldEventConstruction,
                );
                DispatchEvent::Yielded(self.take_routine(), completion.clone())
            };
            #[cfg(not(feature = "allocation-instrumentation"))]
            let event = DispatchEvent::Yielded(self.routine().clone(), completion.clone());

            #[cfg(feature = "allocation-instrumentation")]
            let send_result = {
                let _send_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
                    self.machine_id.index(),
                    crate::metrics::allocation_instrumentation::AllocationStage::YieldEventSend,
                );
                completion.send(event)
            };
            #[cfg(not(feature = "allocation-instrumentation"))]
            let send_result = completion.send(event);

            if let Err(error) = send_result {
                #[cfg(feature = "allocation-instrumentation")]
                let _error_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
                    self.machine_id.index(),
                    crate::metrics::allocation_instrumentation::AllocationStage::YieldSendErrorRecovery,
                );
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

            #[cfg(feature = "allocation-instrumentation")]
            {
                let _release_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
                    self.machine_id.index(),
                    crate::metrics::allocation_instrumentation::AllocationStage::YieldSenderRelease,
                );
                drop(completion);
            }
            #[cfg(not(feature = "allocation-instrumentation"))]
            drop(completion);
        }

        // The permit was disarmed by yield_from_context before the context switch.
        #[cfg(feature = "allocation-instrumentation")]
        {
            let _release_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
                self.machine_id.index(),
                crate::metrics::allocation_instrumentation::AllocationStage::PermitRelease,
            );
            drop(self.permit.take());
        }
        #[cfg(not(feature = "allocation-instrumentation"))]
        drop(self.permit.take());
    }

    pub(in crate::machine::worker) fn fail(self, machine_id: MachineId, message: String) {
        let mut task = self;
        task.fail_if_pending(machine_id, message);
    }

    fn send_completion(&mut self, outcome: Result<(), RoutineJoinError>) {
        if let Some(completion) = self.completion.take() {
            #[cfg(feature = "allocation-instrumentation")]
            let send_result = {
                let _send_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
                    self.machine_id.index(),
                    crate::metrics::allocation_instrumentation::AllocationStage::CompletionEventSend,
                );
                completion.send(DispatchEvent::Completed(outcome))
            };
            #[cfg(not(feature = "allocation-instrumentation"))]
            let send_result = completion.send(DispatchEvent::Completed(outcome));

            if let Err(error) = send_result {
                drop(error.0);
            }
            #[cfg(feature = "allocation-instrumentation")]
            {
                let _release_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
                    self.machine_id.index(),
                    crate::metrics::allocation_instrumentation::AllocationStage::CompletionSenderRelease,
                );
                drop(completion);
            }
            #[cfg(not(feature = "allocation-instrumentation"))]
            drop(completion);
        }
    }

    pub(super) fn fail_if_pending(&mut self, machine_id: MachineId, message: String) {
        #[cfg(feature = "allocation-instrumentation")]
        let _failure_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
            self.machine_id.index(),
            crate::metrics::allocation_instrumentation::AllocationStage::OutcomeFailureHandling,
        );
        if self.completion.is_none() {
            return;
        }
        let routine_id = self.routine().id();
        let message = match self.routine().state() {
            Ok(RoutineState::Created | RoutineState::Runnable) => match self.routine().discard() {
                Ok(()) => message,
                Err(error) => format!("{message}; routine rollback failed: {error}"),
            },
            Ok(_) => message,
            Err(error) => format!("{message}; routine state unavailable: {error}"),
        };
        // Release the execution capability and routine ownership before publishing failure.
        // The joiner must never observe failure while the routine is still Running.
        drop(self.permit.take());
        #[cfg(feature = "allocation-instrumentation")]
        {
            let _routine_release = crate::metrics::allocation_instrumentation::enter_worker_stage(
                self.machine_id.index(),
                crate::metrics::allocation_instrumentation::AllocationStage::RoutineFieldRelease,
            );
            drop(self.routine.take());
        }
        #[cfg(not(feature = "allocation-instrumentation"))]
        drop(self.routine.take());
        self.send_completion(Err(RoutineJoinError::WorkerFailed {
            machine_id,
            routine_id,
            message,
        }));
    }
}
