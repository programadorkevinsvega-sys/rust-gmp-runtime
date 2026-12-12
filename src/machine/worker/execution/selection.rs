use crate::machine::identity::MachineId;

const STEAL_RETRY_ROUNDS_PER_WORKER: usize = 2;

#[path = "selection/owner.rs"]
mod owner;
#[path = "selection/notifications.rs"]
mod notifications;
#[path = "selection/next_task.rs"]
mod next_task;

pub(in crate::machine) use notifications::notify_peer_stealers;
pub(super) use next_task::take_next_task;

pub(super) struct WorkerSelectionState {
    worker_id: MachineId,
    steal_cursor: usize,
    notification_cursor: usize,
    source_cursor: usize,
    stopping: bool,
    pub(super) retry_steal: bool,
    steal_retry_rounds: usize,
}

impl WorkerSelectionState {
    pub(super) fn new(worker_id: MachineId, worker_count: usize) -> Self {
        Self {
            worker_id,
            steal_cursor: (worker_id.index() + 1) % worker_count.max(1),
            notification_cursor: 0,
            source_cursor: 0,
            stopping: false,
            retry_steal: false,
            steal_retry_rounds: 0,
        }
    }

    pub(super) fn set_stopping(&mut self, stopping: bool) {
        self.stopping = stopping;
    }
}


