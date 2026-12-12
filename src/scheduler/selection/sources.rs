use crate::machine::{MachineId, WorkerQueueSource};
use crate::metrics::QueueSource;
use crate::queue::WorkItem;

use super::super::{SchedulerError, SchedulerShared};

impl SchedulerShared {
    pub(in crate::scheduler) fn take_worker_queue_item(
        &self,
        machine_id: MachineId,
        source: WorkerQueueSource,
    ) -> Result<Option<WorkItem>, SchedulerError> {
        let item = match source {
            WorkerQueueSource::Global => self
                .admission
                .take_global()
                .map_err(SchedulerError::Queue)?,
            WorkerQueueSource::Continuation => self.take_continuation(machine_id.index())?,
        };
        if item.is_some() {
            self.stats.selected(match source {
                WorkerQueueSource::Global => QueueSource::Global,
                WorkerQueueSource::Continuation => QueueSource::Continuation,
            });
        }
        Ok(item)
    }
}
