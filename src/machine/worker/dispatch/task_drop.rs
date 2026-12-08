use super::DispatchTask;

impl Drop for DispatchTask {
    fn drop(&mut self) {
        #[cfg(feature = "allocation-instrumentation")]
        let _drop_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
            self.machine_id.index(),
            crate::metrics::allocation_instrumentation::AllocationStage::DispatchTaskDrop,
        );
        if self.completion.is_some() {
            self.fail_if_pending(
                self.machine_id,
                "worker exited before dispatch completed".into(),
            );
        }
        #[cfg(feature = "allocation-instrumentation")]
        {
            let _routine_release =
                crate::metrics::allocation_instrumentation::enter_worker_stage(
                    self.machine_id.index(),
                    crate::metrics::allocation_instrumentation::AllocationStage::RoutineFieldRelease,
                );
            drop(self.routine.take());
        }
        #[cfg(not(feature = "allocation-instrumentation"))]
        drop(self.routine.take());

        #[cfg(feature = "allocation-instrumentation")]
        {
            let _permit_release =
                crate::metrics::allocation_instrumentation::enter_worker_stage(
                    self.machine_id.index(),
                    crate::metrics::allocation_instrumentation::AllocationStage::PermitRelease,
                );
            drop(self.permit.take());
        }
        #[cfg(not(feature = "allocation-instrumentation"))]
        drop(self.permit.take());

        #[cfg(feature = "allocation-instrumentation")]
        {
            let _entry_release =
                crate::metrics::allocation_instrumentation::enter_worker_stage(
                    self.machine_id.index(),
                    crate::metrics::allocation_instrumentation::AllocationStage::EntryFieldRelease,
                );
            drop(self.entry.take());
        }
        #[cfg(not(feature = "allocation-instrumentation"))]
        drop(self.entry.take());

        #[cfg(feature = "allocation-instrumentation")]
        {
            let _completion_release =
                crate::metrics::allocation_instrumentation::enter_worker_stage(
                    self.machine_id.index(),
                    crate::metrics::allocation_instrumentation::AllocationStage::CompletionSenderRelease,
                );
            drop(self.completion.take());
        }
        #[cfg(not(feature = "allocation-instrumentation"))]
        drop(self.completion.take());
    }
}
