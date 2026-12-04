//! Host-sized Scheduler construction and topology inspection.

use crate::processor::ProcessorError;

use super::{Scheduler, SchedulerError};

impl Scheduler {
    /// Starts a scheduler using the logical parallelism reported by the host.
    ///
    /// Queue capacities remain explicit: callers choose admission/backpressure
    /// according to their memory budget. Existing `Scheduler::new` remains
    /// available when a deployment needs an explicit worker count.
    ///
    /// # Errors
    /// Returns an error if parallelism cannot be determined or resources cannot
    /// be created.
    pub fn for_host(
        local_queue_capacity: usize,
        global_queue_capacity: usize,
        injection_queue_capacity: usize,
    ) -> Result<Self, SchedulerError> {
        let worker_count = std::thread::available_parallelism()
            .map_err(ProcessorError::ParallelismUnavailable)
            .map_err(SchedulerError::Processor)?
            .get();
        Self::new(
            worker_count,
            local_queue_capacity,
            global_queue_capacity,
            injection_queue_capacity,
        )
    }

    /// Returns the number of native Machine workers managed by this scheduler.
    pub fn worker_count(&self) -> usize {
        self.machine_ids.len()
    }
}
