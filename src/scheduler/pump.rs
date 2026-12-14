use std::sync::atomic::Ordering;

use super::{RunState, Scheduler, SchedulerError};

impl Scheduler {
    /// Opens a bounded worker execution window and waits for workers to finish
    /// their own selection/dispatch until queues are empty or the budget expires.
    /// This compatibility barrier never drains queues or dispatches a WorkItem.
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
            let already_reserved = state.selecting.saturating_add(state.reserved);
            state.active = true;
            state.remaining = max_dispatches.saturating_sub(already_reserved);
            state.dispatched = 0;
            state.failure = None;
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
        drop(state);
        // Resume autonomous worker dispatch if the bounded observation window
        // ended while globally queued work remained.
        if self.queued_len()? > 0 {
            self.wake_workers()?;
        }
        Ok((dispatched, failure))
    }

    fn wake_workers(&self) -> Result<(), SchedulerError> {
        self.runtime
            .read()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?
            .wake_workers()
            .map_err(SchedulerError::Machine)
    }

    /// Runs the worker pool continuously until coordinated shutdown closes
    /// admission. Producers and routine wake notifications wake workers directly;
    /// this method does not pump queues or dispatch work itself.
    ///
    /// # Errors
    /// Returns an error if worker coordination or synchronization fails.
    pub fn run_until_shutdown(&self) -> Result<(), SchedulerError> {
        let _run_guard = self
            .run_gate
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        let _active = match self.begin_dispatch() {
            Ok(active) => active,
            // A run-until-shutdown consumer that starts after shutdown has
            // already completed has nothing left to run. Treat that state as
            // successful termination, while preserving other lifecycle errors.
            Err(SchedulerError::Shutdown) if self.wake_closed.load(Ordering::Acquire) => {
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        {
            let mut state = self
                .run_state
                .lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            let already_reserved = state.selecting.saturating_add(state.reserved);
            state.active = true;
            state.remaining = usize::MAX.saturating_sub(already_reserved);
            state.dispatched = 0;
            state.failure = None;
        }
        if let Err(error) = self.wake_workers() {
            let _finished = self.finish_worker_run()?;
            return Err(error);
        }

        let mut wake_guard = self
            .work_lock
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        loop {
            if self.wake_closed.load(Ordering::Acquire) {
                break;
            }
            let state = self
                .run_state
                .lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            let failure = state.failure.clone();
            drop(state);
            if let Some(error) = failure {
                drop(wake_guard);
                let _finished = self.finish_worker_run()?;
                return Err(SchedulerError::Synchronization(format!(
                    "worker-side scheduling failed: {error}"
                )));
            }
            wake_guard = self
                .work_available
                .wait(wake_guard)
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        }
        drop(wake_guard);
        let (_, failure) = self.finish_worker_run()?;
        if let Some(error) = failure {
            return Err(SchedulerError::Synchronization(format!(
                "worker-side scheduling failed: {error}"
            )));
        }
        Ok(())
    }
}
