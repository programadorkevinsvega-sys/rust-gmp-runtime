//! Bounded scheduler dispatch over the established Machine-Processor topology.

use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{mpsc::{self, Receiver, Sender}, Arc, Condvar, Mutex};
use std::collections::{HashMap, HashSet, VecDeque};
use crate::routine::RoutineId;
use crate::queue::WorkItem;

use crate::machine::{DispatchEvent, MachineError, MachineId, RoutineJoinHandle};
use crate::metrics::SchedulerStats;
use crate::processor::{ProcessorError, ProcessorPool};
use crate::queue::QueueError;
use crate::runtime::MachineProcessorManager;

use super::AdmissionQueues;

mod admission;
mod host;
mod lifecycle;
mod pump;
mod selection;

/// Errors returned by scheduler construction or a dispatch operation.
#[derive(Debug)]
pub enum SchedulerError {
    /// Processor resources could not be created.
    Processor(ProcessorError),
    /// Machine workers could not be started or observed.
    Machine(MachineError),
    /// Admission queue synchronization or invariants failed.
    Queue(QueueError),
    /// Scheduler lifecycle synchronization failed.
    Synchronization(String),
    /// The scheduler has been shut down and no longer accepts work.
    Shutdown,
}

impl fmt::Display for SchedulerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Processor(error) => write!(formatter, "processor operation failed: {error}"),
            Self::Machine(error) => write!(formatter, "machine operation failed: {error}"),
            Self::Queue(error) => write!(formatter, "scheduler queue failed: {error}"),
            Self::Synchronization(error) => {
                write!(formatter, "scheduler synchronization failed: {error}")
            }
            Self::Shutdown => formatter.write_str("scheduler is shut down"),
        }
    }
}

impl Error for SchedulerError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Processor(error) => Some(error),
            Self::Machine(error) => Some(error),
            Self::Queue(error) => Some(error),
            Self::Synchronization(_) | Self::Shutdown => None,
        }
    }
}

#[derive(Debug, Default)]
struct Lifecycle {
    closed: bool,
    active_dispatches: usize,
}

/// Scheduler coordinating bounded admission, local queues, exclusive Routine claims,
/// bounded stealing, and resumable Machine dispatch.
///
/// Routine remains the sole lifecycle authority. The scheduler never holds its
/// lifecycle or queue locks while claiming a Routine or dispatching to Machine.
/// A worker returns after each execution slice; Scheduler republishes yielded
/// continuations and only resolves the original completion sender at termination.
#[derive(Debug)]
pub struct Scheduler {
    admission: AdmissionQueues,
    processors: Arc<ProcessorPool>,
    runtime: Mutex<MachineProcessorManager>,
    machine_ids: Vec<MachineId>,
    next_machine: AtomicUsize,
    next_processor: AtomicUsize,
    next_source: AtomicUsize,
    lifecycle: Arc<Mutex<Lifecycle>>,
    idle: Condvar,
    work_available: Arc<Condvar>,
    stats: SchedulerStats,
    continuations: Mutex<ContinuationQueue>,
    wake_sender: Sender<RoutineId>,
    wake_receiver: Mutex<Receiver<RoutineId>>,
    wake_pending: Arc<AtomicBool>,
    wake_notifier: Arc<crate::routine::WakeNotifier>,
    waiting: Mutex<HashMap<RoutineId, SuspendedContinuation>>,
}

#[derive(Debug)]
struct SuspendedContinuation {
    item: WorkItem,
    sender: Sender<DispatchEvent>,
    join: RoutineJoinHandle,
}

#[derive(Debug, Default)]
struct ContinuationQueue {
    items: VecDeque<WorkItem>,
    ids: HashSet<RoutineId>,
    channels: HashMap<RoutineId, (std::sync::mpsc::Sender<DispatchEvent>, RoutineJoinHandle)>,
}

struct ActiveDispatch<'scheduler> {
    scheduler: &'scheduler Scheduler,
}

impl Drop for ActiveDispatch<'_> {
    fn drop(&mut self) {
        if let Ok(mut lifecycle) = self.scheduler.lifecycle.lock() {
            lifecycle.active_dispatches = lifecycle.active_dispatches.saturating_sub(1);
            if lifecycle.active_dispatches == 0 {
                self.scheduler.idle.notify_all();
            }
        }
    }
}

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
            let lifecycle = notifier_lifecycle.lock().map_err(|error| format!("scheduler lifecycle lock poisoned: {error}"))?;
            if lifecycle.closed { return Err("scheduler is shut down".into()); }
            notifier_sender.send(id).map_err(|_| "scheduler wake channel is closed".to_owned())?;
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
            wake_sender,
            wake_receiver: Mutex::new(wake_receiver),
            wake_pending,
            wake_notifier,
            waiting: Mutex::new(HashMap::new()),
        })
    }

    /// Selects one item, claims its Routine, and dispatches one execution slice.
    /// A yielded continuation is republished before this method returns; the
    /// original completion handle remains pending until terminal completion.
    ///
    /// Selection rotates its first-choice source across local, injection, global,
    /// and stealing paths. Each steal inspects every other Processor at most once
    /// and transfers no more than one item.
    /// Empty queues return false. A failed Routine claim is consumed and reported
    /// through the WorkItem completion channel without dispatch.
    ///
    /// # Errors
    /// Returns an error if lifecycle, queue, Processor, or Machine operations fail.
    pub fn dispatch_one(&self) -> Result<bool, SchedulerError> {
        let _active = self.begin_dispatch()?;
        let Some((item, machine_id)) = self.take_next_work()? else {
            return Ok(false);
        };
        self.dispatch_item(item, machine_id);
        Ok(true)
    }

    fn begin_dispatch(&self) -> Result<ActiveDispatch<'_>, SchedulerError> {
        let mut lifecycle = self
            .lifecycle
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        if lifecycle.closed {
            return Err(SchedulerError::Shutdown);
        }
        lifecycle.active_dispatches =
            lifecycle.active_dispatches.checked_add(1).ok_or_else(|| {
                SchedulerError::Synchronization("active dispatch counter overflow".into())
            })?;
        Ok(ActiveDispatch { scheduler: self })
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() {
            eprintln!("error: Scheduler shutdown during drop failed: {error}");
        }
    }
}
