//! Bounded scheduling queues and ownership-carrying work items.
mod global;
mod injection;
mod local;
mod overflow;
#[allow(clippy::module_inception)]
mod queue;
mod work_item;
pub use global::GlobalQueue;
pub use injection::InjectionQueue;
pub use local::LocalWorkQueue;
pub use overflow::{QueueError, RejectedWorkItem};
pub use queue::WorkQueue;
pub use work_item::WorkItem;
#[cfg(test)]
mod tests;
