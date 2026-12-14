use std::sync::atomic::AtomicBool;
use std::sync::{Condvar, Mutex};
use std::thread::ThreadId;

#[path = "control/lifecycle.rs"]
mod lifecycle;
#[path = "control/queue_metrics.rs"]
mod queue_metrics;

use super::super::error::MachineError;
use super::super::identity::MachineId;
use super::super::representation::MachineState;
use queue_metrics::WorkerQueueMetrics;

#[derive(Debug)]
struct WorkerStatus {
    state: MachineState,
    thread_id: Option<ThreadId>,
    tls_machine_id: Option<MachineId>,
    stop_requested: bool,
    park_transitions: u64,
    wake_transitions: u64,
    completed_dispatches: u64,
}

#[derive(Debug)]
pub(in crate::machine) struct WorkerControl {
    id: MachineId,
    status: Mutex<WorkerStatus>,
    changed: Condvar,
    accepting: AtomicBool,
    queue_metrics: WorkerQueueMetrics,
}

impl WorkerControl {
    #[cfg(test)]
    pub(super) fn new(id: MachineId) -> Self {
        Self::new_with_worker_count(id, 1)
    }

    pub(super) fn new_with_worker_count(id: MachineId, worker_count: usize) -> Self {
        Self {
            id,
            status: Mutex::new(WorkerStatus {
                state: MachineState::Starting,
                thread_id: None,
                tls_machine_id: None,
                stop_requested: false,
                park_transitions: 0,
                wake_transitions: 0,
                completed_dispatches: 0,
            }),
            changed: Condvar::new(),
            accepting: AtomicBool::new(true),
            queue_metrics: WorkerQueueMetrics::new(worker_count),
        }
    }

    pub(super) fn mark_idle(
        &self,
        thread_id: ThreadId,
        tls_machine_id: Option<MachineId>,
    ) -> Result<(), MachineError> {
        let mut status = self.lock()?;
        let was_starting = matches!(&status.state, MachineState::Starting);
        if matches!(&status.state, MachineState::Running { .. }) {
            status.completed_dispatches = status.completed_dispatches.saturating_add(1);
        }
        status.thread_id = Some(thread_id);
        status.tls_machine_id = tls_machine_id;
        status.state = if status.stop_requested {
            MachineState::Stopping
        } else {
            status.park_transitions = status.park_transitions.saturating_add(1);
            MachineState::Idle
        };
        if was_starting {
            self.changed.notify_all();
        }
        Ok(())
    }

    pub(super) fn record_local_pop(&self) {
        self.queue_metrics.record_local_pop();
    }

    pub(super) fn record_injector_batch(&self) {
        self.queue_metrics.record_injector_batch();
    }

    pub(super) fn record_steal_attempt(&self) {
        self.queue_metrics.record_steal_attempt();
    }

    pub(super) fn record_steal_success(&self) {
        self.queue_metrics.record_steal_success();
    }

    pub(super) fn record_steal_failure(&self) {
        self.queue_metrics.record_steal_failure();
    }

    pub(super) fn record_stolen_work_items(&self, count: u64) {
        self.queue_metrics.record_stolen_work_items(count);
    }

    pub(super) fn record_migration(&self, origin_worker: MachineId) {
        self.queue_metrics.record_migration(origin_worker.index());
    }

    pub(super) fn record_execution_time(&self, elapsed_ns: u64) {
        self.queue_metrics.record_execution_time(elapsed_ns);
    }

    pub(super) fn record_runqueue_depth(&self, depth: usize) {
        self.queue_metrics.record_runqueue_depth(depth);
    }
}
