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
}
