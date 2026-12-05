//! Scheduler queue inspection and coordinated shutdown.
use crate::machine::MachineState;
use crate::metrics::{QueueDepths, SchedulerMetricsSnapshot, WorkerActivity};
use crate::queue::{WorkItem, WorkItemError};

use super::{Scheduler, SchedulerError};

impl Scheduler {
    /// Returns the total queued work across local, global, injection and continuation queues.
    ///
    /// # Errors
    /// Returns an error if a queue or Processor lock is poisoned.
    pub fn queued_len(&self) -> Result<usize, SchedulerError> {
        let injection = self
            .admission
            .injection_len()
            .map_err(SchedulerError::Queue)?;
        let global = self.admission.global_len().map_err(SchedulerError::Queue)?;
        let continuations = self.continuations.lock().map_err(|error| SchedulerError::Synchronization(error.to_string()))?.items.len();
        self.processors
            .iter()
            .try_fold(injection.saturating_add(global).saturating_add(continuations), |total, processor| {
                let local = processor
                    .local_queue_len()
                    .map_err(SchedulerError::Processor)?;
                Ok(total.saturating_add(local))
            })
    }

    /// Returns cumulative scheduler counters and a point-in-time queue/worker snapshot.
    ///
    /// Queue lengths and worker states are sampled independently and therefore
    /// are diagnostic observations, not a globally atomic transaction.
    ///
    /// # Errors
    /// Returns an error if any queue, Processor, runtime, or Machine snapshot
    /// cannot be read because its synchronization state is poisoned.
    pub fn metrics_snapshot(&self) -> Result<SchedulerMetricsSnapshot, SchedulerError> {
        let injection = self
            .admission
            .injection_len()
            .map_err(SchedulerError::Queue)?;
        let global = self.admission.global_len().map_err(SchedulerError::Queue)?;
        let mut local = Vec::with_capacity(self.processors.len());
        let continuations = self.continuations.lock().map_err(|error| SchedulerError::Synchronization(error.to_string()))?.items.len();
        let mut total = injection.saturating_add(global).saturating_add(continuations);
        for processor in self.processors.iter() {
            let depth = processor
                .local_queue_len()
                .map_err(SchedulerError::Processor)?;
            total = total.saturating_add(depth);
            local.push(depth);
        }

        let machines = self
            .runtime
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?
            .machines()
            .map_err(SchedulerError::Machine)?;
        let mut workers = WorkerActivity::default();
        for machine in &machines {
            workers.park_transitions = workers
                .park_transitions
                .saturating_add(machine.park_transitions);
            workers.wake_transitions = workers
                .wake_transitions
                .saturating_add(machine.wake_transitions);
            workers.completed_dispatches = workers
                .completed_dispatches
                .saturating_add(machine.completed_dispatches);
            match &machine.state {
                MachineState::Starting => workers.starting += 1,
                MachineState::Idle => workers.parked += 1,
                MachineState::Running { .. } => workers.running += 1,
                MachineState::Stopping | MachineState::Terminated => {
                    workers.stopping_or_terminated += 1;
                }
                MachineState::Failed { .. } => workers.failed += 1,
            }
        }
        let (selected, dispatches, dispatches_by_machine) = self.stats.snapshot();
        let mut local_queue_locks = Vec::with_capacity(self.processors.len());
        for processor in self.processors.iter() {
            local_queue_locks.push(
                processor
                    .local_queue_lock_metrics()
                    .map_err(SchedulerError::Processor)?,
            );
        }
        let global_queue_locks = self.admission.global_lock_metrics();
        let injection_queue_locks = self.admission.injection_lock_metrics();
        Ok(SchedulerMetricsSnapshot {
            queues: QueueDepths {
                local,
                global,
                injection,
                continuations,
                total,
            },
            selected,
            dispatches,
            workers,
            dispatches_by_machine,
            local_queue_locks,
            global_queue_locks,
            injection_queue_locks,
        })
    }

    /// Closes admission, waits for active dispatch operations, cancels pending
    /// work with explicit completion errors, then stops and joins every Machine.
    /// Repeated shutdown is safe.
    ///
    /// # Errors
    /// Returns the first queue, Processor, lifecycle synchronization or Machine failure.
    pub fn shutdown(&self) -> Result<(), SchedulerError> {
        {
            let mut lifecycle = self
                .lifecycle
                .lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            lifecycle.closed = true;
            self.work_available.notify_all();
            while lifecycle.active_dispatches != 0 {
                lifecycle = self
                    .idle
                    .wait(lifecycle)
                    .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            }
        }
        let drain_result = self.drain_pending_work();
        let shutdown_result = self
            .runtime
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?
            .shutdown()
            .map_err(SchedulerError::Machine);
        drain_result.and(shutdown_result)
    }

    fn drain_pending_work(&self) -> Result<(), SchedulerError> {
        let mut first_error = None;

        loop {
            match self.admission.take_injection() {
                Ok(Some(item)) => cancel_pending_item(item),
                Ok(None) => break,
                Err(error) => {
                    first_error.get_or_insert(SchedulerError::Queue(error));
                    break;
                }
            }
        }

        loop {
            match self.admission.take_global() {
                Ok(Some(item)) => cancel_pending_item(item),
                Ok(None) => break,
                Err(error) => {
                    first_error.get_or_insert(SchedulerError::Queue(error));
                    break;
                }
            }
        }

        let pending_waiting = {
            let mut waiting = self.waiting.lock().map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            waiting.drain().map(|(_, suspended)| suspended).collect::<Vec<_>>()
        };
        for suspended in pending_waiting {
            let (routine, entry, completion) = suspended.item.into_dispatch_parts();
            drop(entry); drop(suspended.sender); drop(suspended.join);
            let message = match routine.cancel_waiting() {
                Ok(()) => "scheduler shut down while routine was waiting".to_owned(),
                Err(error) => format!("scheduler shut down while routine was waiting; cancellation failed: {error}"),
            };
            let _ = completion.send(Err(WorkItemError::Cancelled(message)));
        }

        let pending_continuations = {
            let mut queue = self.continuations.lock().map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            queue.ids.clear();
            queue.channels.clear();
            queue.items.drain(..).collect::<Vec<_>>()
        };
        for item in pending_continuations { cancel_pending_item(item); }

        for processor in self.processors.iter() {
            loop {
                match processor.take_scheduled_work_item() {
                    Ok(Some(item)) => cancel_pending_item(item),
                    Ok(None) => break,
                    Err(error) => {
                        first_error.get_or_insert(SchedulerError::Processor(error));
                        break;
                    }
                }
            }
        }

        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

fn cancel_pending_item(item: WorkItem) {
    let (routine, entry, completion) = item.into_dispatch_parts();
    drop(entry);
    let message = match routine.discard() {
        Ok(()) => "scheduler shut down before dispatch".to_owned(),
        Err(error) => {
            format!("scheduler shut down before dispatch; routine cancellation failed: {error}")
        }
    };
    drop(completion.send(Err(WorkItemError::Cancelled(message))));
}
