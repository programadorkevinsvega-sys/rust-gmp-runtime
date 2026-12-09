use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::thread::ThreadId;

use super::super::error::MachineError;
use super::super::identity::MachineId;
use super::super::representation::{MachineSnapshot, MachineState};
use crate::routine::RoutineId;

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
    local_queue_pops: AtomicU64,
    injector_batches: AtomicU64,
    steal_attempts: AtomicU64,
    steal_successes: AtomicU64,
}

impl WorkerControl {
    pub(super) fn new(id: MachineId) -> Self {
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
            local_queue_pops: AtomicU64::new(0),
            injector_batches: AtomicU64::new(0),
            steal_attempts: AtomicU64::new(0),
            steal_successes: AtomicU64::new(0),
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
        self.local_queue_pops.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn record_injector_batch(&self) {
        self.injector_batches.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn record_steal_attempt(&self) {
        self.steal_attempts.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn record_steal_success(&self) {
        self.steal_successes.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn mark_failed(&self, message: String) -> Result<(), MachineError> {
        self.accepting.store(false, Ordering::Release);
        let mut status = self.lock()?;
        status.state = MachineState::Failed { message };
        self.changed.notify_all();
        Ok(())
    }

    pub(super) fn mark_terminated(&self) -> Result<(), MachineError> {
        self.accepting.store(false, Ordering::Release);
        let mut status = self.lock()?;
        status.state = MachineState::Terminated;
        self.changed.notify_all();
        Ok(())
    }

    pub(super) fn mark_running(&self, routine_id: RoutineId) -> Result<(), MachineError> {
        let mut status = self.lock()?;
        status.wake_transitions = status.wake_transitions.saturating_add(1);
        status.state = MachineState::Running { routine_id };
        Ok(())
    }

    pub(super) fn wait_started(&self) -> Result<(), MachineError> {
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

    pub(super) fn is_stopping(&self) -> Result<bool, MachineError> {
        Ok(!self.accepting.load(Ordering::Acquire))
    }

    pub(super) fn request_stop(&self) -> Result<bool, MachineError> {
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

    pub(super) fn snapshot(&self) -> Result<MachineSnapshot, MachineError> {
        let status = self.lock()?;
        Ok(MachineSnapshot {
            id: self.id,
            thread_id: status.thread_id,
            tls_machine_id: status.tls_machine_id,
            state: status.state.clone(),
            park_transitions: status.park_transitions,
            wake_transitions: status.wake_transitions,
            completed_dispatches: status.completed_dispatches,
            local_queue_pops: self.local_queue_pops.load(Ordering::Relaxed),
            injector_batches: self.injector_batches.load(Ordering::Relaxed),
            steal_attempts: self.steal_attempts.load(Ordering::Relaxed),
            steal_successes: self.steal_successes.load(Ordering::Relaxed),
        })
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, WorkerStatus>, MachineError> {
        self.status
            .lock()
            .map_err(|error| self.poisoned(error.to_string()))
    }

    fn poisoned(&self, message: String) -> MachineError {
        MachineError::ControlPoisoned {
            machine_id: self.id,
            message,
        }
    }
}
