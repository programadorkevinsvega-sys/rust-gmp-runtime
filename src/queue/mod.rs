//! Bounded scheduling queues and ownership-carrying work items.
mod completion;
mod global;
mod injection;
mod local;
mod metrics;
mod overflow;
#[path = "queue.rs"]
mod storage;
mod work_item;

pub use completion::{
    WorkCompletionSender, WorkItemCompletionHandle, WorkItemError, WorkItemResult,
};
pub use global::GlobalQueue;
pub use injection::InjectionQueue;
pub use local::LocalWorkQueue;
pub use metrics::QueueLockMetrics;
pub use overflow::{QueueError, RejectedWorkItem};
pub use storage::WorkQueue;
pub(crate) use work_item::MachineDispatchParts;
pub use work_item::{WorkEntry, WorkItem};

#[cfg(test)]
mod tests;
