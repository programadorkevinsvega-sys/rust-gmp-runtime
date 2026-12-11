//! Queue selection, bounded stealing, and one-shot dispatch policy.

use crate::machine::{MachineId, WorkerQueueSource};
use crate::metrics::QueueSource;
use crate::queue::WorkItem;

mod completion;
mod continuations;
mod wakeups;

use super::{SchedulerError, SchedulerShared};

impl SchedulerShared {
    pub(super) fn take_worker_queue_item(
        &self,
        machine_id: MachineId,
        source: WorkerQueueSource,
    ) -> Result<Option<WorkItem>, SchedulerError> {
        let item = match source {
            WorkerQueueSource::ProcessorLocal => {
                let processor =
                    self.processors
                        .iter()
                        .nth(machine_id.index())
                        .ok_or_else(|| {
                            SchedulerError::Synchronization(format!(
                                "Machine {} has no matching Processor queue",
                                machine_id.index()
                            ))
                        })?;
                processor
                    .take_scheduled_work_item()
                    .map_err(SchedulerError::Processor)?
            }
            WorkerQueueSource::Injection => self
                .admission
                .take_injection()
                .map_err(SchedulerError::Queue)?,
            WorkerQueueSource::Global => self
                .admission
                .take_global()
                .map_err(SchedulerError::Queue)?,
            WorkerQueueSource::Continuation => self.take_continuation(machine_id.index())?,
        };
        if item.is_some() {
            self.stats.selected(match source {
                WorkerQueueSource::ProcessorLocal => QueueSource::Local,
                WorkerQueueSource::Injection => QueueSource::Injection,
                WorkerQueueSource::Global => QueueSource::Global,
                WorkerQueueSource::Continuation => QueueSource::Continuation,
            });
        }
        Ok(item)
    }
}
