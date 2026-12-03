//! Rust GMP runtime building blocks.

mod platform;

mod context;
/// Native worker Machines and their Processor lifecycle.
pub mod machine;
/// Logical Processor capacities and their local runnable queues.
pub mod processor;
/// Bounded local, global, and injection queues carrying complete work items.
pub mod queue;
/// Lifecycle and identity types for stackful execution routines.
pub mod routine;
/// Runtime composition of Machines and Processors.
pub mod runtime;
/// Scheduler-owned work admission policy (F5.1; no dispatch loop yet).
pub mod scheduler;
/// Stable virtual-memory stacks with protected guard regions.
pub mod stack;
