use std::thread::ThreadId;

use crate::routine::RoutineId;

use super::MachineId;

/// Lifecycle state of a native worker Machine.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MachineState {
    /// The OS thread was created and is acquiring its worker-local resources.
    Starting,
    /// The worker is parked and holds its worker-local resources.
    Idle,
    /// The worker is dispatching this routine.
    Running {
        /// Routine currently dispatched by this Machine.
        routine_id: RoutineId,
    },
    /// Shutdown was requested and the worker is stopping.
    Stopping,
    /// The worker exited and released its worker-local resources.
    Terminated,
    /// Startup or worker control failed.
    Failed {
        /// Failure information retained for diagnostics.
        message: String,
    },
}

/// Read-only lifecycle snapshot for a worker Machine.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MachineSnapshot {
    /// Stable manager-local Machine identifier.
    pub id: MachineId,
    /// Native thread identity once startup has completed.
    pub thread_id: Option<ThreadId>,
    /// Machine identity registered in this native thread's runtime TLS.
    pub tls_machine_id: Option<MachineId>,
    /// Current worker lifecycle state.
    pub state: MachineState,
    /// Number of transitions into the idle/parked state.
    pub park_transitions: u64,
    /// Number of commands that woke this worker into execution.
    pub wake_transitions: u64,
    /// Number of completed Routine dispatches.
    pub completed_dispatches: u64,
    /// Number of tasks removed by the owning worker from its local deque.
    pub local_queue_pops: u64,
    /// Number of successful batches moved from the external injector.
    pub injector_batches: u64,
    /// Number of attempts to steal from peer workers.
    pub steal_attempts: u64,
    /// Number of successful peer-steal operations; one operation may transfer a batch.
    pub steal_successes: u64,
    /// Number of unsuccessful peer-steal operations.
    pub steal_failures: u64,
    /// Number of individual work items transferred to this worker by peer steals.
    pub stolen_work_items: u64,
    /// Number of dispatches executed by this worker after publication to another worker.
    pub migrated_dispatches: u64,
    /// Total time spent executing routine slices on this worker, in nanoseconds.
    pub execution_time_ns: u64,
    /// Migrated continuations grouped by their immediately previous worker index.
    pub migrations_from_workers: Vec<u64>,
    /// Current number of items held by this worker's owner and stealable runqueues.
    pub runqueue_depth: usize,
    /// Maximum observed combined owner and stealable runqueue depth.
    pub runqueue_high_watermark: usize,
}
