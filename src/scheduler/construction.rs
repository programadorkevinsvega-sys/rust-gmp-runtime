use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Condvar, Mutex, mpsc};

use crate::metrics::SchedulerStats;
use crate::processor::ProcessorPool;
use crate::runtime::MachineProcessorManager;

use super::{AdmissionQueues, ContinuationQueue, Lifecycle, Scheduler, SchedulerError};

impl Scheduler {
    /// Starts a scheduler with explicit worker and queue capacities.
    ///
    /// # Errors
    /// Returns an error if queue/Processor configuration is invalid or any
    /// Machine worker fails to start. Machine startup performs its own rollback.
    pub fn new(
        worker_count: usize,
        local_queue_capacity: usize,
        global_queue_capacity: usize,
        injection_queue_capacity: usize,
    ) -> Result<Self, SchedulerError> {
        let processors = Arc::new(
            ProcessorPool::new_with_queue_capacity(worker_count, local_queue_capacity)
                .map_err(SchedulerError::Processor)?,
        );
        let admission = AdmissionQueues::new(global_queue_capacity, injection_queue_capacity)
            .map_err(SchedulerError::Queue)?;
        let runtime = MachineProcessorManager::start(Arc::clone(&processors))
            .map_err(SchedulerError::Machine)?;
        let machine_ids = runtime.machine_ids().collect();
        let (wake_sender, wake_receiver) = mpsc::channel();
        let lifecycle = Arc::new(Mutex::new(Lifecycle::default()));
        let work_available = Arc::new(Condvar::new());
        let wake_pending = Arc::new(AtomicBool::new(false));
        let notifier_lifecycle = Arc::clone(&lifecycle);
        let notifier_condition = Arc::clone(&work_available);
        let notifier_pending = Arc::clone(&wake_pending);
        let notifier_sender = wake_sender.clone();
        let wake_notifier = Arc::new(crate::routine::WakeNotifier::new(move |id| {
            let lifecycle = notifier_lifecycle
                .lock()
                .map_err(|error| format!("scheduler lifecycle lock poisoned: {error}"))?;
            // A wake racing with shutdown must still publish its id. Shutdown
            // waits for active dispatches and drains both the waiting registry
            // and continuation queue, so the routine is cancelled exactly once
            // instead of being stranded in Runnable after a rejected notify.
            let _is_closing = lifecycle.closed;
            notifier_sender
                .send(id)
                .map_err(|error| format!("scheduler wake channel is closed: {error}"))?;
            notifier_pending.store(true, std::sync::atomic::Ordering::Release);
            notifier_condition.notify_one();
            drop(lifecycle);
            Ok(())
        }));
        Ok(Self {
            admission,
            processors,
            runtime: Mutex::new(runtime),
            machine_ids,
            next_machine: AtomicUsize::new(0),
            next_processor: AtomicUsize::new(0),
            next_source: AtomicUsize::new(0),
            lifecycle,
            idle: Condvar::new(),
            work_available,
            stats: SchedulerStats::new(worker_count),
            continuations: Mutex::new(ContinuationQueue::default()),
            wake_receiver: Mutex::new(wake_receiver),
            wake_pending,
            wake_notifier,
            waiting: Mutex::new(HashMap::new()),
        })
    }
}
