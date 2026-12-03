//! Bounded concurrent scheduling pump.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use super::{Scheduler, SchedulerError};

impl Scheduler {
    /// Runs the scheduler selection/dispatch loop until queues are empty or the
    /// caller-supplied dispatch budget is exhausted.
    ///
    /// Dispatch coordinators run concurrently, bounded by the Machine count and
    /// the caller's budget. Machine workers execute each item on native threads;
    /// the pump returns after the queues are observed empty or the budget is used.
    ///
    /// # Errors
    /// Returns an error if any scheduler, queue, Processor, or Machine operation fails.
    pub fn run_until_idle(&self, max_dispatches: usize) -> Result<usize, SchedulerError> {
        if max_dispatches == 0 {
            return Ok(0);
        }

        let coordinator_count = self.machine_ids.len().min(max_dispatches);
        let remaining = AtomicUsize::new(max_dispatches);
        let dispatched = AtomicUsize::new(0);
        let first_error = Mutex::new(None);

        std::thread::scope(|scope| {
            let mut coordinators = Vec::with_capacity(coordinator_count);
            for _ in 0..coordinator_count {
                coordinators.push(scope.spawn(|| {
                    loop {
                        let reserved = remaining
                            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                                count.checked_sub(1)
                            })
                            .is_ok();
                        if !reserved {
                            break;
                        }

                        match self.dispatch_one() {
                            Ok(true) => {
                                dispatched.fetch_add(1, Ordering::Relaxed);
                            }
                            Ok(false) => {
                                remaining.fetch_add(1, Ordering::Release);
                                break;
                            }
                            Err(error) => {
                                remaining.fetch_add(1, Ordering::Release);
                                if let Ok(mut first) = first_error.lock() {
                                    if first.is_none() {
                                        *first = Some(error);
                                    }
                                }
                                break;
                            }
                        }
                    }
                }));
            }
            for coordinator in coordinators {
                if coordinator.join().is_err() {
                    if let Ok(mut first) = first_error.lock() {
                        if first.is_none() {
                            *first = Some(SchedulerError::Synchronization(
                                "scheduler coordinator panicked".into(),
                            ));
                        }
                    }
                }
            }
        });

        let error = first_error
            .into_inner()
            .map_err(|poisoned| SchedulerError::Synchronization(poisoned.to_string()))?;
        if let Some(error) = error {
            return Err(error);
        }
        Ok(dispatched.load(Ordering::Relaxed))
    }


}
