//! Bounded concurrent scheduling pump.

use crate::machine::RoutineJoinHandle;
use crate::queue::WorkCompletionSender;

use super::{Scheduler, SchedulerError};

impl Scheduler {
    /// Runs the scheduler selection/dispatch loop until queues are empty or the
    /// caller-supplied dispatch budget is exhausted.
    ///
    /// Work is submitted to Machine workers without joining each item first,
    /// allowing the established native workers to execute concurrently. The
    /// finite budget bounds admission and the method joins every submitted item
    /// before returning.
    ///
    /// # Errors
    /// Returns an error if scheduler selection or lifecycle operations fail.
    pub fn run_until_idle(&self, max_dispatches: usize) -> Result<usize, SchedulerError> {
        if max_dispatches == 0 {
            return Ok(0);
        }

        let _active = self.begin_dispatch()?;
        let mut dispatched = 0;
        let mut joins: Vec<(WorkCompletionSender, RoutineJoinHandle)> =
            Vec::with_capacity(max_dispatches.min(self.machine_ids.len()));
        let mut selection_error = None;

        while dispatched < max_dispatches {
            match self.take_next_work() {
                Ok(Some((item, machine_id))) => {
                    dispatched += 1;
                    if let Some(join) = self.prepare_dispatch(item, machine_id) {
                        joins.push(join);
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    selection_error = Some(error);
                    break;
                }
            }
        }

        for (completion, join) in joins {
            self.complete_dispatch(completion, join);
        }

        match selection_error {
            Some(error) => Err(error),
            None => Ok(dispatched),
        }
    }
}
