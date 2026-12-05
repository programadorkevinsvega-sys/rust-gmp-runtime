//! Bounded scheduling queues and ownership-carrying work items.
mod global;
mod injection;
mod local;
mod overflow;
mod completion;
mod metrics;
#[path = "queue.rs"]
mod storage;
mod work_item;
pub use global::GlobalQueue;
pub use injection::InjectionQueue;
pub use local::LocalWorkQueue;
pub use overflow::{QueueError, RejectedWorkItem};
pub use storage::WorkQueue;
pub use completion::{WorkCompletionSender, WorkItemCompletionHandle, WorkItemError, WorkItemResult};
pub use metrics::QueueLockMetrics;
pub use work_item::{WorkEntry, WorkItem};
#[cfg(test)]
mod tests;
