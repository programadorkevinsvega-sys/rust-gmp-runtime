use crate::queue::WorkItem;
use std::sync::atomic::Ordering;

use super::super::error::MachineError;
use super::super::identity::MachineId;
use super::MachineManager;

impl MachineManager {
    /// Publishes an unclaimed WorkItem through a rotating worker-owned ingress shard.
    pub(crate) fn publish_work_item(
        &self,
        item: WorkItem,
    ) -> Result<(), (MachineError, WorkItem)> {
        if self.workers.is_empty() {
            return Err((MachineError::EmptyWorkerSet, item));
        }
        let start = self.next_dispatcher.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            % self.workers.len();
        let mut pending = item;
        let mut last_error = None;
        for offset in 0..self.workers.len() {
            let index = (start + offset) % self.workers.len();
            match self.workers[index].publish_work_item(pending) {
                Ok(()) => return Ok(()),
                Err((error, item)) => {
                    pending = item;
                    last_error = Some(error);
                }
            }
        }
        Err((last_error.unwrap_or(MachineError::EmptyWorkerSet), pending))
    }

    /// Publishes to the ingress shard assigned to a specific worker reference.
    pub(crate) fn publish_work_item_to(
        &self,
        machine_id: MachineId,
        item: WorkItem,
    ) -> Result<(), (MachineError, WorkItem)> {
        let Some(worker) = self.workers.get(machine_id.index()) else {
            return Err((MachineError::UnknownMachine { machine_id }, item));
        };
        if worker.id != machine_id {
            return Err((MachineError::UnknownMachine { machine_id }, item));
        }
        worker.publish_work_item(item)
    }

    /// Returns the aggregate worker-ingress depth without double-counting shared shards.
    pub(crate) fn injected_work_len(&self) -> usize {
        self.workers.first().map_or(0, |worker| worker.injected_work_len())
    }

    /// Drains ingress shards after admission closes and workers are quiescent.
    pub(crate) fn drain_injected_work(&self) -> Vec<WorkItem> {
        self.workers
            .first()
            .map_or_else(Vec::new, |worker| worker.drain_injected_work())
    }
}
