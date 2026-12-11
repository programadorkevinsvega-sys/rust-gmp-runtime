//! Native worker threads and their Machine lifecycle.

mod bootstrap;
mod channel;
mod error;
mod identity;
mod join;
#[path = "machine.rs"]
mod representation;
mod thread_manager;
mod worker;

pub use bootstrap::{MachineWorkerBootstrap, MachineWorkerLease};
pub(crate) use channel::{ReusableReceiver, ReusableSender, TrySendError, bounded_channel};
pub use error::MachineError;
pub use identity::MachineId;
pub(crate) use join::DispatchEvent;
pub use join::{RoutineJoinError, RoutineJoinHandle};
pub use representation::{MachineSnapshot, MachineState};
pub use thread_manager::MachineManager;
pub(crate) use worker::{MachineWorkerWorkSource, WorkerQueueSource};

#[cfg(test)]
mod tests;
