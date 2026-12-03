use std::fmt::Debug;

use super::MachineId;

/// Supplies worker-thread-local resources without coupling Machine to a resource domain.
///
/// Implementations run on the worker thread. The returned lease is created and
/// destroyed on that same thread and is held for the complete worker lifetime.
pub trait MachineWorkerBootstrap: Debug + Send + Sync + 'static {
    /// Acquires this worker's thread-bound resource lease.
    ///
    /// # Errors
    ///
    /// Returns a description of the resource acquisition failure.
    fn bind_current(
        &self,
        machine_id: MachineId,
    ) -> Result<Box<dyn MachineWorkerLease + '_>, String>;
}

/// Type-erased lifetime guard retained by a Machine worker.
///
/// This trait intentionally has no `Send` bound: thread-bound resources must
/// never move away from the worker thread that acquired them.
pub trait MachineWorkerLease {}
