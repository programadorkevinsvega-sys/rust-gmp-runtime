//! Rust GMP runtime building blocks.

mod platform;

mod context;
/// Native worker Machines and their Processor lifecycle.
pub mod machine;
/// Low-overhead runtime and scheduler diagnostic snapshots.
pub mod metrics;
/// Logical Processor capacities and their local runnable queues.
pub mod processor;
/// Bounded local, global, and injection queues carrying complete work items.
pub mod queue;
/// Lifecycle and identity types for stackful execution routines.
pub mod routine;
/// Runtime composition of Machines and Processors.
pub mod runtime;
/// Bounded work admission and one-shot Machine dispatch coordination.
pub mod scheduler;
/// Stable virtual-memory stacks with protected guard regions.
pub mod stack;
