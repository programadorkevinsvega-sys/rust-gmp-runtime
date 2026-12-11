use std::sync::Arc;

use super::dispatch::command_channel;
use super::{Worker, WorkerControl, WorkerInjector, WorkerRunQueue, WorkerTopology};
use super::{WorkerWakeChannel, WorkerWakeSignal};
use crate::machine::identity::MachineId;

impl Worker {
    pub(in crate::machine) fn create_injectors(
        count: usize,
        capacity: usize,
    ) -> Vec<WorkerInjector> {
        WorkerInjector::for_workers_with_capacity(count, capacity)
    }

    pub(in crate::machine) fn create_runqueues(count: usize) -> Vec<WorkerRunQueue> {
        (0..count).map(|_| WorkerRunQueue::new()).collect()
    }

    pub(in crate::machine) fn create_topology(queues: &[WorkerRunQueue]) -> WorkerTopology {
        WorkerTopology::from_queues(queues)
    }

    pub(in crate::machine) fn create_controls(count: usize) -> Vec<Arc<WorkerControl>> {
        (0..count)
            .map(|index| {
                Arc::new(WorkerControl::new_with_worker_count(
                    MachineId::new(index),
                    count,
                ))
            })
            .collect()
    }

    pub(in crate::machine) fn create_wake_channels(
        controls: &[Arc<WorkerControl>],
    ) -> (Vec<WorkerWakeChannel>, Arc<Vec<WorkerWakeSignal>>) {
        let channels: Vec<WorkerWakeChannel> = controls.iter().map(|_| command_channel()).collect();
        let signals = channels
            .iter()
            .zip(controls)
            .map(|(channel, control)| WorkerWakeSignal {
                sender: channel.sender.clone(),
                pending: Arc::clone(&channel.pending),
                control: Arc::clone(control),
            })
            .collect();
        (channels, Arc::new(signals))
    }
}
