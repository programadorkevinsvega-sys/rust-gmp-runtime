//! Bounded concurrent scheduling pump.

use crate::machine::RoutineJoinHandle;
use crate::queue::WorkCompletionSender;

use super::{Scheduler, SchedulerError};

impl Scheduler {
    /// Runs the scheduler selection/dispatch loop until queues are empty or the
    /// caller-supplied dispatch budget is exhausted.
    ///
    /// Work is submitted to Machine workers without joining each item first,
    /// allowing the established native workers to execute concurrently. Pending
    /// joins are bounded by the Machine count and all are completed before return.
    ///
    /// # Errors
    /// Returns an error if scheduler selection or lifecycle operations fail.
    pub fn run_until_idle(&self, max_dispatches: usize) -> Result<usize, SchedulerError> {
        if max_dispatches == 0 {
            return Ok(0);
        }

        let _active = self.begin_dispatch()?;
        let concurrency_limit = self.machine_ids.len();
        let mut dispatched = 0;

        while dispatched < max_dispatches {
            let mut joins: Vec<(WorkCompletionSender, RoutineJoinHandle)> =
                Vec::with_capacity(concurrency_limit);
            let mut exhausted = false;
            let mut selection_error = None;

            while joins.len() < concurrency_limit && dispatched < max_dispatches {
                match self.take_next_work() {
                    Ok(Some((item, machine_id))) => {
                        dispatched += 1;
                        if let Some(join) = self.prepare_dispatch(item, machine_id) {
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

            for (completion, join) in joins {
                self.complete_dispatch(completion, join);
            }

            if let Some(error) = selection_error {
                return Err(error);
            }
            if exhausted {
                break;
            }
        }

        Ok(dispatched)
    }
}
