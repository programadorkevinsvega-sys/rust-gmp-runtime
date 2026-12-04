//! Bounded scheduling queues and ownership-carrying work items.
mod global;
mod injection;
mod local;
mod overflow;
#[path = "queue.rs"]
mod storage;
mod work_item;
pub use global::GlobalQueue;
pub use injection::InjectionQueue;
pub use local::LocalWorkQueue;
pub use overflow::{QueueError, RejectedWorkItem};
pub use storage::{QueueLockMetrics, WorkQueue};
pub use work_item::{
    WorkCompletionSender, WorkEntry, WorkItem, WorkItemCompletionHandle, WorkItemError,
    WorkItemResult,
};
#[cfg(test)]
mod tests;
