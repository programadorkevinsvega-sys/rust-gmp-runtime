//! Logical P resources and their one-to-one binding to native workers.
mod error;
mod id;
#[path = "processor.rs"]
mod implementation;
mod processor_pool;

pub use error::ProcessorError;
pub use id::ProcessorId;
pub use implementation::{Processor, ProcessorBinding, ProcessorState};
pub use processor_pool::ProcessorPool;

#[cfg(test)]
mod tests;
