use std::sync::atomic::Ordering;

use crate::machine::MachineId;

use super::{RunState, Scheduler, SchedulerError};

impl Scheduler {
    /// Wakes workers and waits for their selections until the runnable queues
    /// are empty or the execution-slice budget is exhausted.
    ///
    /// # Errors
    /// Returns an error if worker coordination, queue inspection, or scheduling fails.
    pub fn run_until_idle(&self, max_dispatches: usize) -> Result<usize, SchedulerError> {
        if max_dispatches == 0 {
            return Ok(0);
        }
        let _run_guard = self
            .run_gate
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        let _active = self.begin_dispatch()?;
        {
            let mut state = self
                .run_state
                .lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            *state = RunState {
                active: true,
                remaining: max_dispatches,
                ..RunState::default()
            };
        }
        if let Err(error) = self.wake_workers() {
            let _finished = self.finish_worker_run()?;
            return Err(error);
        }
        let wait_result = self.wait_for_workers();
        let (dispatched, failure) = self.finish_worker_run()?;
        wait_result?;
        if let Some(error) = failure {
            return Err(SchedulerError::Synchronization(format!(
                "worker-side scheduling failed: {error}"
            )));
        }
        Ok(dispatched)
    }

    fn wait_for_workers(&self) -> Result<(), SchedulerError> {
        let mut wake_guard = self
            .work_lock
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        loop {
            let queued = self.queued_len()?;
            let wake_pending = self.wake_pending.load(Ordering::Acquire);
            let state = self
                .run_state
                .lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            let finished = state.selecting == 0
                && state.reserved == 0
                && !wake_pending
                && (state.remaining == 0 || queued == 0 || state.failure.is_some());
            if finished {
                return Ok(());
            }
            let should_wake = queued > 0 || wake_pending;
            drop(state);
            if should_wake {
                drop(wake_guard);
                self.wake_workers()?;
                wake_guard = self
                    .work_lock
                    .lock()
                    .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
                continue;
            }
            wake_guard = self
                .work_available
                .wait(wake_guard)
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        }
    }

    fn finish_worker_run(&self) -> Result<(usize, Option<String>), SchedulerError> {
        let mut state = self
            .run_state
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        let dispatched = state.dispatched;
        let failure = state.failure.take();
        *state = RunState::default();
        Ok((dispatched, failure))
    }

    fn wake_workers(&self) -> Result<(), SchedulerError> {
        self.runtime
            .read()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?
            .wake_workers()
            .map_err(SchedulerError::Machine)
    }

    /// Blocks the caller while idle and resumes worker scheduling as producers
    /// publish work. Returns after coordinated shutdown closes admission.
    ///
    /// # Errors
    /// Returns an error if worker coordination, queue inspection, or synchronization fails.
    pub fn run_until_shutdown(&self) -> Result<(), SchedulerError> {
        loop {
            self.process_wakeups(MachineId::new(0))?;
            if self.wake_closed.load(Ordering::Acquire) {
                return Ok(());
            }
            let wake_guard = self
                .work_lock
                .lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            if self.wake_closed.load(Ordering::Acquire) {
                drop(wake_guard);
                return Ok(());
            }
            if self.wake_pending.load(Ordering::Acquire) {
                drop(wake_guard);
                continue;
            }
            if self.queued_len()? == 0 {
                let wake_guard = self
                    .work_available
                    .wait(wake_guard)
                    .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
                drop(wake_guard);
                continue;
            }
            drop(wake_guard);
            match self.run_until_idle(usize::MAX) {
                Ok(_) => {}
                Err(SchedulerError::Shutdown) => return Ok(()),
                Err(error) => return Err(error),
            }
        }
    }
}
