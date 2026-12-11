//! Scheduler queue inspection and coordinated shutdown.
use crate::machine::MachineState;
use crate::metrics::{QueueDepths, SchedulerMetricsSnapshot, WorkerActivity};
use crate::runtime::MachineProcessorSnapshot;
mod dispatch;
mod drain;
use super::{Scheduler, SchedulerError};
impl Scheduler {
    /// Returns per-worker lifecycle and runqueue counters in stable worker order.
    /// # Errors
    /// Returns an error if the runtime manager or a worker snapshot cannot be read.
    pub fn worker_snapshots(&self) -> Result<Vec<MachineProcessorSnapshot>, SchedulerError> {
        self.runtime
            .read()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?
            .machines()
            .map_err(SchedulerError::Machine)
    }

    /// Returns the total queued work across local, global, injection and continuation queues.
    /// # Errors
    /// Returns an error if a queue or Processor lock is poisoned.
    pub fn queued_len(&self) -> Result<usize, SchedulerError> {
        let injection = self
            .admission
            .injection_len()
            .map_err(SchedulerError::Queue)?;
        let global = self.admission.global_len().map_err(SchedulerError::Queue)?;
        let continuations = self
            .continuations
            .len()
            .map_err(SchedulerError::Synchronization)?;
        let runtime = self
            .runtime
            .read()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        let worker_ingress = runtime.injected_work_len();
        let local = runtime
            .machines()
            .map_err(SchedulerError::Machine)?
            .iter()
            .map(|worker| worker.runqueue_depth)
            .sum::<usize>();
        Ok(injection
            .saturating_add(worker_ingress)
            .saturating_add(local)
            .saturating_add(global)
            .saturating_add(continuations))
    }

    /// Returns cumulative scheduler counters and a point-in-time queue/worker snapshot.
    /// Queue lengths and worker states are sampled independently and therefore
    /// are diagnostic observations, not a globally atomic transaction.
    /// # Errors
    /// Returns an error if any queue, Processor, runtime, or Machine snapshot
    /// cannot be read because its synchronization state is poisoned.
    pub fn metrics_snapshot(&self) -> Result<SchedulerMetricsSnapshot, SchedulerError> {
        let legacy_injection = self
            .admission
            .injection_len()
            .map_err(SchedulerError::Queue)?;
        let runtime = self
            .runtime
            .read()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        let worker_ingress = runtime.injected_work_len();
        let machines = runtime.machines().map_err(SchedulerError::Machine)?;
        let injection = legacy_injection.saturating_add(worker_ingress);
        let global = self.admission.global_len().map_err(SchedulerError::Queue)?;
        // Local depths are read from the worker-owned runqueues, not the dormant
        // Processor queues retained solely for M-P resource binding compatibility.
        let local = machines
            .iter()
            .map(|worker| worker.runqueue_depth)
            .collect::<Vec<_>>();
        let continuations = self
            .continuations
            .len()
            .map_err(SchedulerError::Synchronization)?;
        let total = injection
            .saturating_add(global)
            .saturating_add(continuations)
            .saturating_add(local.iter().sum::<usize>());
        let mut workers = WorkerActivity::default();
        let mut steal_failures = 0u64;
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
            workers.local_queue_pops = workers
                .local_queue_pops
                .saturating_add(machine.local_queue_pops);
            workers.injector_batches = workers
                .injector_batches
                .saturating_add(machine.injector_batches);
            workers.steal_attempts = workers
                .steal_attempts
                .saturating_add(machine.steal_attempts);
            workers.steal_successes = workers
                .steal_successes
                .saturating_add(machine.steal_successes);
            steal_failures = steal_failures.saturating_add(machine.steal_failures);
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
        let (mut selected, dispatches, _, dispatches_by_machine) = self.stats.snapshot();
        selected.local = workers.local_queue_pops;
        selected.stealing = workers.steal_successes;
        let steals = crate::metrics::StealCounts {
            attempted: workers.steal_attempts,
            successful: workers.steal_successes,
            failed: steal_failures,
        };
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
            steals,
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
    /// # Errors
    /// Returns the first queue, Processor, lifecycle synchronization or Machine failure.
    pub fn shutdown(&self) -> Result<(), SchedulerError> {
        {
            let mut lifecycle = self
                .lifecycle
                .lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            lifecycle.closed = true;
            self.wake_closed
                .store(true, std::sync::atomic::Ordering::Release);
            let _work_guard = match self.work_lock.lock() {
                Ok(guard) => guard,
                Err(error) => error.into_inner(),
            };
            self.work_available.notify_all();
            drop(_work_guard);
            while lifecycle.active_dispatches != 0 {
                lifecycle = self
                    .idle
                    .wait(lifecycle)
                    .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            }
        }
        // Any wake that passed the atomic admission gate before closure must
        // finish its channel send before the waiting registry is drained.
        while self
            .wake_publishers
            .load(std::sync::atomic::Ordering::Acquire)
            != 0
        {
            std::thread::yield_now();
        }
        let drain_result = self.drain_pending_work();
        let shutdown_result = self
            .runtime
            .write()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?
            .shutdown()
            .map_err(SchedulerError::Machine);
        drain_result.and(shutdown_result)
    }
}
