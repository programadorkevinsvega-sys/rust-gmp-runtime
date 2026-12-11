use crate::machine::{MachineError, MachineId};
use crate::queue::WorkItem;

use super::MachineProcessorManager;

impl MachineProcessorManager {
    /// Publishes unclaimed work to a rotating worker-owned ingress shard.
    pub(crate) fn publish_work_item(
        &self,
        item: WorkItem,
    ) -> Result<(), (MachineError, WorkItem)> {
        self.machines.publish_work_item(item)
    }

    /// Publishes unclaimed work to the shard associated with a Processor/worker reference.
    pub(crate) fn publish_work_item_to(
        &self,
        machine_id: MachineId,
        item: WorkItem,
    ) -> Result<(), (MachineError, WorkItem)> {
        self.machines.publish_work_item_to(machine_id, item)
    }

    pub(crate) fn injected_work_len(&self) -> usize {
        self.machines.injected_work_len()
    }

    pub(crate) fn drain_injected_work(&self) -> Vec<WorkItem> {
        self.machines.drain_injected_work()
    }
}
