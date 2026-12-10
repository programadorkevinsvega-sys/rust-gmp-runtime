//! Bounded concurrent scheduling pump.

use crate::machine::RoutineJoinHandle;
use crate::queue::WorkCompletionSender;
use std::cell::RefCell;

use super::{Scheduler, SchedulerError};

thread_local! {
    static PUMP_JOINS: RefCell<Vec<(WorkCompletionSender, RoutineJoinHandle)>> =
        const { RefCell::new(Vec::new()) };
}

impl Scheduler {
    /// Runs the scheduler selection/dispatch loop until runnable queues are empty or the
    /// caller-supplied execution-slice budget is exhausted.
    ///
    /// Work is submitted to Machine workers without waiting for terminal routine
    /// completion. Each worker returns a Yielded event after one execution slice;
    /// the continuation is republished and may be assigned to another worker.
    /// At most one event per worker is awaited at a time.
    ///
    /// # Errors
    /// Returns an error if scheduler selection or lifecycle operations fail.
    pub fn run_until_idle(&self, max_dispatches: usize) -> Result<usize, SchedulerError> {
        if max_dispatches == 0 {
            return Ok(0);
        }

        #[cfg(feature = "allocation-instrumentation")]
        let _allocation_stage = crate::metrics::allocation_instrumentation::enter_scheduler_stage(
            crate::metrics::allocation_instrumentation::AllocationStage::SchedulerSelection,
        );
        let _active = self.begin_dispatch()?;
        let concurrency_limit = self.machine_ids.len();
        // Keep one reusable in-flight buffer per native pump thread.
        PUMP_JOINS.with(|buffer| {
            let mut joins = std::mem::take(&mut *buffer.borrow_mut());
            if joins.capacity() < concurrency_limit {
                joins.reserve(concurrency_limit);
            }
            let result = self.run_until_idle_with_buffer(max_dispatches, &mut joins);
            *buffer.borrow_mut() = joins;
            result
        })
    }

    fn run_until_idle_with_buffer(
        &self,
        max_dispatches: usize,
        joins: &mut Vec<(WorkCompletionSender, RoutineJoinHandle)>,
    ) -> Result<usize, SchedulerError> {
        let concurrency_limit = self.machine_ids.len();
        let mut dispatched = 0;

        while dispatched < max_dispatches {
            let mut exhausted = false;
            let mut selection_error = None;

            while joins.len() < concurrency_limit && dispatched < max_dispatches {
                match self.take_next_work() {
                    Ok(Some(item)) => {
                        dispatched += 1;
                        if let Some(join) = self.prepare_dispatch(item) {
                            joins.push(join);
                        }
                    }
                    Ok(None) => {
                        exhausted = true;
                        break;
                    }
                    Err(error) => {
                        selection_error = Some(error);
                        exhausted = true;
                        break;
                    }
                }
            }

            let had_inflight = !joins.is_empty();
            for (completion, join) in joins.drain(..) {
                self.complete_dispatch(completion, join);
            }

            if let Some(error) = selection_error {
                return Err(error);
            }
            if exhausted && (!had_inflight || self.queued_len()? == 0) {
                break;
            }
        }

        Ok(dispatched)
    }
    /// Blocks the calling thread while idle and dispatches work as producers
    /// publish it. Returns after coordinated shutdown closes admission.
    ///
    /// A dedicated notification mutex is shared by publishers and this wait
    /// path. The pump rechecks closure, wake-pending state and queue depth while
    /// holding it; publishers acquire the same mutex before notifying. This
    /// closes the notify-before-park window without nesting the scheduler
    /// lifecycle lock with Routine lifecycle locks.
    ///
    /// This method uses the caller as the scheduling pump; it does not create
    /// a background coordinator thread. Machine workers independently block
    /// on their command receivers while idle.
    ///
    /// # Errors
    /// Returns an error if queue selection, dispatch, or synchronization fails.
    pub fn run_until_shutdown(&self) -> Result<(), SchedulerError> {
        loop {
            self.process_wakeups()?;
            if self.wake_closed.load(std::sync::atomic::Ordering::Acquire) {
                return Ok(());
            }

            let wake_guard = self
                .work_lock
                .lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            if self.wake_closed.load(std::sync::atomic::Ordering::Acquire) {
                drop(wake_guard);
                return Ok(());
            }
            if self.wake_pending.load(std::sync::atomic::Ordering::Acquire) {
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
