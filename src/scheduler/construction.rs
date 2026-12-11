use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Condvar, Mutex, RwLock, mpsc};

use crate::metrics::SchedulerStats;
use crate::processor::ProcessorPool;
use crate::runtime::MachineProcessorManager;

type WorkerWakeFn = Arc<dyn Fn() + Send + Sync>;
type WorkerWakeSlot = Arc<Mutex<Option<WorkerWakeFn>>>;

#[derive(Clone, Default)]
pub(super) struct WorkerWakeCallback(WorkerWakeSlot);

impl fmt::Debug for WorkerWakeCallback {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("WorkerWakeCallback").finish()
    }
}

impl WorkerWakeCallback {
    pub(super) fn set(&self, callback: Arc<dyn Fn() + Send + Sync>) {
        let mut slot = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot = Some(callback);
    }

    pub(super) fn wake(&self) {
        let callback = self
            .0
            .lock()
            .ok()
            .and_then(|callback| callback.as_ref().map(Arc::clone));
        if let Some(callback) = callback {
            callback();
        }
    }
}

use super::{
    AdmissionQueues, ContinuationQueue, Lifecycle, RunState, Scheduler, SchedulerError,
    SchedulerShared,
};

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
        let (wake_sender, wake_receiver) = mpsc::channel();
        let lifecycle = Arc::new(Mutex::new(Lifecycle::default()));
        let work_available = Arc::new(Condvar::new());
        let work_lock = Arc::new(Mutex::new(()));
        let wake_pending = Arc::new(AtomicBool::new(false));
        let wake_publishers = Arc::new(AtomicUsize::new(0));
        let wake_closed = Arc::new(AtomicBool::new(false));
        let notifier_condition = Arc::clone(&work_available);
        let notifier_work_lock = Arc::clone(&work_lock);
        let notifier_pending = Arc::clone(&wake_pending);
        let notifier_publishers = Arc::clone(&wake_publishers);
        let notifier_closed = Arc::clone(&wake_closed);
        let notifier_sender = wake_sender.clone();
        let worker_wake = super::WorkerWakeCallback::default();
        let notifier_worker_wake = worker_wake.clone();
        // The callback must not take Scheduler::lifecycle: queue admission
        // takes that lock before checking Routine state, while Routine::wake
        // holds the Routine lifecycle lock before invoking this callback.
        // An atomic in-flight gate serializes the send with shutdown without
        // introducing a Scheduler-lock -> Routine-lock / Routine-lock ->
        // Scheduler-lock inversion.
        let wake_notifier = Arc::new(crate::routine::WakeNotifier::new(move |id| {
            if notifier_closed.load(std::sync::atomic::Ordering::Acquire) {
                return Err("scheduler is shutting down".into());
            }
            notifier_publishers.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            if notifier_closed.load(std::sync::atomic::Ordering::Acquire) {
                notifier_publishers.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                return Err("scheduler is shutting down".into());
            }
            let work_guard = match notifier_work_lock.lock() {
                Ok(guard) => guard,
                Err(error) => error.into_inner(),
            };
            let published = notifier_sender.send(id);
            if published.is_ok() {
                notifier_pending.store(true, std::sync::atomic::Ordering::Release);
                notifier_condition.notify_one();
            }
            drop(work_guard);
            if published.is_ok() {
                notifier_worker_wake.wake();
            }
            notifier_publishers.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
            published.map_err(|error| format!("scheduler wake channel is closed: {error}"))
        }));
        let shared = Arc::new(SchedulerShared {
            admission,
            processors: Arc::clone(&processors),
            lifecycle,
            idle: Condvar::new(),
            work_available,
            work_lock,
            stats: SchedulerStats::new(worker_count),
            continuations: ContinuationQueue::new(worker_count, local_queue_capacity),
            wake_receiver: Mutex::new(wake_receiver),
            wake_pending,
            wake_publishers,
            wake_closed,
            wake_notifier,
            waiting: Mutex::new(HashMap::new()),
            pending_dispatches: Mutex::new(HashMap::new()),
            run_state: Mutex::new(RunState::default()),
            run_gate: Mutex::new(()),
            worker_wake,
        });
        let runtime = Arc::new(RwLock::new(
            MachineProcessorManager::start_with_bounded_work_source(
                processors,
                shared.clone(),
                injection_queue_capacity,
            )
                .map_err(SchedulerError::Machine)?,
        ));
        let runtime_for_wake = Arc::downgrade(&runtime);
        let shared_for_wake = Arc::downgrade(&shared);
        shared.worker_wake.set(Arc::new(move || {
            let result = runtime_for_wake
                .upgrade()
                .ok_or_else(|| "worker runtime is no longer available".to_owned())
                .and_then(|runtime| {
                    runtime
                        .read()
                        .map_err(|error| error.to_string())?
                        .wake_workers()
                        .map_err(|error| error.to_string())
                });
            if let Err(message) = result {
                if let Some(shared) = shared_for_wake.upgrade() {
                    if let Ok(mut state) = shared.run_state.lock() {
                        if state.failure.is_none() {
                            state.failure = Some(message);
                        }
                    }
                    shared.notify_work_available();
                }
            }
        }));
        let machine_ids = runtime
            .read()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?
            .machine_ids()
            .collect();
        Ok(Self {
            shared,
            runtime,
            machine_ids,
        })
    }
}
