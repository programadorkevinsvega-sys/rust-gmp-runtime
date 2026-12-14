use super::super::super::identity::MachineId;
use super::super::super::join::RoutineJoinError;
use super::DispatchTask;
use crate::routine::RoutineState;

impl DispatchTask {
    pub(in crate::machine::worker) fn fail(self, machine_id: MachineId, message: String) {
        let mut task = self;
        task.fail_if_pending(machine_id, message);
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
