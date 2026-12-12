//! Bounded scheduler dispatch over the established Machine-Processor topology.

use crate::queue::WorkItem;
use crate::routine::RoutineId;
use std::collections::HashMap;
use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Condvar, Mutex, RwLock, mpsc::Receiver};

use crate::machine::{DispatchEvent, MachineError, MachineId, ReusableSender, RoutineJoinHandle};
use crate::metrics::SchedulerStats;
use crate::processor::{ProcessorError, ProcessorPool};
use crate::queue::QueueError;
use crate::runtime::MachineProcessorManager;

use super::AdmissionQueues;
use construction::WorkerWakeCallback;
use continuation_queue::{ContinuationEntry, ContinuationQueue};

mod admission;
mod construction;
#[path = "continuation_queue.rs"]
mod continuation_queue;
mod host;
mod lifecycle;
mod pump;
mod selection;
mod worker_source;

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

/// Scheduler coordinating bounded admission, worker-owned selection, and
/// resumable Machine dispatch.
///
/// Routine remains the sole lifecycle authority. The scheduler never holds its
/// lifecycle or queue locks while claiming a Routine or dispatching to Machine.
/// Workers select and steal queued work; Scheduler coordinates admission,
/// continuation publication, completion, and lifecycle.
#[derive(Debug)]
pub struct Scheduler {
    shared: Arc<SchedulerShared>,
    runtime: Arc<RwLock<MachineProcessorManager>>,
    machine_ids: Vec<MachineId>,
}

#[derive(Debug)]
#[doc(hidden)]
pub struct SchedulerShared {
    admission: AdmissionQueues,
    processors: Arc<ProcessorPool>,
    lifecycle: Arc<Mutex<Lifecycle>>,
    idle: Condvar,
    work_available: Arc<Condvar>,
    work_lock: Arc<Mutex<()>>,
    stats: SchedulerStats,
    continuations: ContinuationQueue,
    wake_receiver: Mutex<Receiver<RoutineId>>,
    wake_pending: Arc<AtomicBool>,
    wake_publishers: Arc<AtomicUsize>,
    wake_closed: Arc<AtomicBool>,
    wake_notifier: Arc<crate::routine::WakeNotifier>,
    waiting: Mutex<HashMap<RoutineId, SuspendedContinuation>>,
    pending_dispatches:
        Mutex<HashMap<RoutineId, (crate::queue::WorkCompletionSender, RoutineJoinHandle)>>,
    run_state: Mutex<RunState>,
    run_gate: Mutex<()>,
    worker_wake: WorkerWakeCallback,
}

#[derive(Debug)]
struct RunState {
    active: bool,
    remaining: usize,
    reserved: usize,
    selecting: usize,
    dispatched: usize,
    failure: Option<String>,
}

impl Default for RunState {
    fn default() -> Self {
        Self {
            // Worker execution is enabled at construction. Pump APIs only
            // apply an optional bounded observation budget.
            active: true,
            remaining: usize::MAX,
            reserved: 0,
            selecting: 0,
            dispatched: 0,
            failure: None,
        }
    }
}

#[derive(Debug)]
struct SuspendedContinuation {
    item: WorkItem,
    sender: ReusableSender<DispatchEvent>,
    join: RoutineJoinHandle,
}

impl std::ops::Deref for Scheduler {
    type Target = SchedulerShared;

    fn deref(&self) -> &Self::Target {
        &self.shared
    }
}

impl Scheduler {
    /// Compatibility helper that observes a bounded worker execution slice.
    ///
    /// Workers already consume published work autonomously; callers do not need
    /// this method to start the runtime. Prefer submitting a WorkItem and waiting
    /// on its completion handle.
    ///
    /// Workers prioritize their owner deque, then drain migratable worker-ingress
    /// shards, then poll shared global and continuation queues. Stealing probes
    /// peer workers and transfers batches without Processor affinity.
    /// Empty queues return false. A failed Routine claim is consumed and reported
    /// through the WorkItem completion channel without dispatch.
    ///
    /// # Errors
    /// Returns an error if lifecycle, queue, Processor, or Machine operations fail.
    #[deprecated(note = "workers dispatch autonomously; wait on the WorkItem completion handle")]
    pub fn dispatch_one(&self) -> Result<bool, SchedulerError> {
        Ok(self.run_until_idle(1)? > 0)
    }

    pub(super) fn notify_work_available(&self) {
        self.shared.notify_work_available();
    }
}

impl SchedulerShared {
    pub(super) fn wake_workers(&self) {
        self.worker_wake.wake();
    }

    pub(super) fn notify_work_available(&self) {
        let _guard = match self.work_lock.lock() {
            Ok(guard) => guard,
            Err(error) => error.into_inner(),
        };
        self.work_available.notify_one();
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() {
            eprintln!("error: Scheduler shutdown during drop failed: {error}");
        }
    }
}
