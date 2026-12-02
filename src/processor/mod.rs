//! Processor resources and their local runnable queues.
//!
//! Processor owns queue storage and its local invariants. Scheduling policy
//! belongs to the Scheduler and must not be imported by this module.
//! Processor is independent of Machine; ownership is represented by ThreadId.

mod error;
mod id;
#[path = "processor.rs"]
mod implementation;
mod local_queue;
mod processor_pool;

pub use error::ProcessorError;
pub use id::ProcessorId;
pub use implementation::{Processor, ProcessorBinding, ProcessorState};
pub use processor_pool::ProcessorPool;

#[cfg(test)]
mod tests;
