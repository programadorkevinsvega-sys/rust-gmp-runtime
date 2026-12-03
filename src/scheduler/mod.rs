//! Task scheduling and policy coordination.
//!
//! F5 establishes the following ownership boundary:
//! - Scheduler chooses runnable routines and target Processors/Machines.
//! - Routine alone validates lifecycle transitions and issues exclusive
//!   [`crate::routine::ExecutionPermit`] capabilities.
//! - Processor owns queue storage and binding, but queue membership is not an
//!   execution capability.
//! - Machine accepts an already-claimed routine through
//!   [`crate::machine::MachineManager::dispatch_claimed_to`] and performs only
//!   transport and one-shot execution.
//!
//! This module intentionally contains no scheduling loop, global/injection
//! queues, work stealing, or parking implementation yet. Those are subsequent
//! F5 deliveries. Yield, Waiting, wake-up, suspension/resumption, and
//! preemption remain outside this module's F5 scope (F6).
