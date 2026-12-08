use super::super::super::identity::MachineId;
use super::super::super::join::{DispatchEvent, RoutineJoinError};
use super::DispatchTask;
use crate::routine::RoutineState;

impl DispatchTask {
    pub(in crate::machine::worker) fn complete(
        mut self,
        outcome: Result<(), RoutineJoinError>,
    ) {
        self.send_completion(outcome);
    }

    pub(in crate::machine::worker) fn waiting(mut self) {
        if let Some(completion) = self.completion.take() {
            let event = DispatchEvent::Waiting(self.routine.clone(), completion.clone());
            #[cfg(feature = "allocation-instrumentation")]
            let send_result = {
                let _send_stage =
                    crate::metrics::allocation_instrumentation::enter_worker_stage(
                        self.machine_id.index(),
                        crate::metrics::allocation_instrumentation::AllocationStage::YieldEventSend,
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
                let _release_stage =
                    crate::metrics::allocation_instrumentation::enter_worker_stage(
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
            let _release_stage =
                crate::metrics::allocation_instrumentation::enter_worker_stage(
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
                DispatchEvent::Yielded(self.routine.clone(), completion.clone())
            };
            #[cfg(not(feature = "allocation-instrumentation"))]
            let event = DispatchEvent::Yielded(self.routine.clone(), completion.clone());

            #[cfg(feature = "allocation-instrumentation")]
            let send_result = {
                let _send_stage =
                    crate::metrics::allocation_instrumentation::enter_worker_stage(
                        self.machine_id.index(),
                        crate::metrics::allocation_instrumentation::AllocationStage::YieldEventSend,
                    );
                completion.send(event)
            };
            #[cfg(not(feature = "allocation-instrumentation"))]
            let send_result = completion.send(event);

            if let Err(error) = send_result {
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
                let _release_stage =
                    crate::metrics::allocation_instrumentation::enter_worker_stage(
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
            let _release_stage =
                crate::metrics::allocation_instrumentation::enter_worker_stage(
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
                let _send_stage =
                    crate::metrics::allocation_instrumentation::enter_worker_stage(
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
                let _release_stage =
                    crate::metrics::allocation_instrumentation::enter_worker_stage(
                        self.machine_id.index(),
                        crate::metrics::allocation_instrumentation::AllocationStage::CompletionSenderRelease,
                    );
                drop(completion);
            }
            #[cfg(not(feature = "allocation-instrumentation"))]
            drop(completion);
        }
    }

    fn fail_if_pending(&mut self, machine_id: MachineId, message: String) {
        if self.completion.is_none() {
            return;
        }
        let message = match self.routine.state() {
            Ok(RoutineState::Created | RoutineState::Runnable) => {
                match self.routine.discard() {
                    Ok(()) => message,
                    Err(error) => format!("{message}; routine rollback failed: {error}"),
                }
            }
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
        #[cfg(feature = "allocation-instrumentation")]
        let _drop_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
            self.machine_id.index(),
            crate::metrics::allocation_instrumentation::AllocationStage::DispatchTaskDrop,
        );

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
