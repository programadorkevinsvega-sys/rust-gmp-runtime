use std::sync::atomic::Ordering;

use super::super::super::error::MachineError;
use super::super::super::representation::{MachineSnapshot, MachineState};
use super::{WorkerControl, WorkerStatus};
use crate::routine::RoutineId;

impl WorkerControl {
    pub(in crate::machine::worker) fn mark_failed(
        &self,
        message: String,
    ) -> Result<(), MachineError> {
        self.accepting.store(false, Ordering::Release);
        let mut status = self.lock()?;
        status.state = MachineState::Failed { message };
        self.changed.notify_all();
        Ok(())
    }

    pub(in crate::machine::worker) fn mark_terminated(&self) -> Result<(), MachineError> {
        self.accepting.store(false, Ordering::Release);
        let mut status = self.lock()?;
        status.state = MachineState::Terminated;
        self.changed.notify_all();
        Ok(())
    }

    pub(in crate::machine::worker) fn mark_running(
        &self,
        routine_id: RoutineId,
    ) -> Result<(), MachineError> {
        let mut status = self.lock()?;
        status.wake_transitions = status.wake_transitions.saturating_add(1);
        status.state = MachineState::Running { routine_id };
        Ok(())
    }

    pub(in crate::machine::worker) fn wait_started(&self) -> Result<(), MachineError> {
        let mut status = self.lock()?;
        while status.state == MachineState::Starting {
            status = self
                .changed
                .wait(status)
                .map_err(|error| self.poisoned(error.to_string()))?;
        }
        match &status.state {
            MachineState::Idle => Ok(()),
            MachineState::Stopping if status.thread_id.is_some() => Ok(()),
            MachineState::Failed { message } => Err(MachineError::WorkerFailed {
                machine_id: self.id,
                message: message.clone(),
            }),
            state @ (MachineState::Starting
            | MachineState::Running { .. }
            | MachineState::Stopping
            | MachineState::Terminated) => Err(MachineError::WorkerFailed {
                machine_id: self.id,
                message: format!("unexpected startup state {state:?}"),
            }),
        }
    }

    pub(in crate::machine::worker) fn is_stopping(&self) -> Result<bool, MachineError> {
        Ok(!self.accepting.load(Ordering::Acquire))
    }

    pub(in crate::machine::worker) fn is_idle(&self) -> Result<bool, MachineError> {
        let status = self.lock()?;
        Ok(matches!(&status.state, MachineState::Idle))
    }

    pub(in crate::machine::worker) fn request_stop(&self) -> Result<bool, MachineError> {
        self.accepting.store(false, Ordering::Release);
        let mut status = match self.status.lock() {
            Ok(status) => status,
            Err(error) => {
                let mut status = error.into_inner();
                status.stop_requested = true;
                status.state = MachineState::Stopping;
                self.changed.notify_all();
                return Err(self.poisoned("stop requested after recovering poisoned state".into()));
            }
        };
        match status.state {
            MachineState::Terminated | MachineState::Failed { .. } => return Ok(false),
            MachineState::Stopping => {}
            MachineState::Starting | MachineState::Idle | MachineState::Running { .. } => {
                status.state = MachineState::Stopping;
            }
        }
        status.stop_requested = true;
        self.changed.notify_all();
        Ok(true)
    }

    pub(in crate::machine::worker) fn snapshot(&self) -> Result<MachineSnapshot, MachineError> {
        let status = self.lock()?;
        let queue_metrics = self.queue_metrics.snapshot();
        Ok(MachineSnapshot {
            id: self.id,
            thread_id: status.thread_id,
            tls_machine_id: status.tls_machine_id,
            state: status.state.clone(),
            park_transitions: status.park_transitions,
            wake_transitions: status.wake_transitions,
            completed_dispatches: status.completed_dispatches,
            local_queue_pops: queue_metrics.local_queue_pops,
            injector_batches: queue_metrics.injector_batches,
            steal_attempts: queue_metrics.steal_attempts,
            steal_successes: queue_metrics.steal_successes,
            steal_failures: queue_metrics.steal_failures,
            stolen_work_items: queue_metrics.stolen_work_items,
            migrated_dispatches: queue_metrics.migrated_dispatches,
            execution_time_ns: queue_metrics.execution_time_ns,
            migrations_from_workers: queue_metrics.migrations_from_workers,
            runqueue_depth: queue_metrics.runqueue_depth,
            runqueue_high_watermark: queue_metrics.runqueue_high_watermark,
        })
    }

    pub(super) fn lock(&self) -> Result<std::sync::MutexGuard<'_, WorkerStatus>, MachineError> {
        self.status
            .lock()
            .map_err(|error| self.poisoned(error.to_string()))
    }

    pub(super) fn poisoned(&self, message: String) -> MachineError {
        MachineError::ControlPoisoned {
            machine_id: self.id,
            message,
        }
    }
}
