use super::DispatchTask;

impl Drop for DispatchTask {
    fn drop(&mut self) {
        #[cfg(feature = "allocation-instrumentation")]
        let _drop_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
            self.machine_id.index(),
            crate::metrics::allocation_instrumentation::AllocationStage::DispatchTaskDrop,
        );
        if self.completion.is_none() {
            return;
        }
        self.fail_if_pending(
            self.machine_id,
            "worker exited before dispatch completed".into(),
        );
    }
}
