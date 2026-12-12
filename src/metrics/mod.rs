//! Runtime and scheduler diagnostic snapshots.

mod scheduler_stats;

#[cfg(feature = "allocation-instrumentation")]
pub mod allocation_instrumentation;

pub use scheduler_stats::{
    DispatchCounts, QueueDepths, QueueSourceCounts, SchedulerMetricsSnapshot, StealCounts,
    WorkerActivity,
};

pub(crate) use scheduler_stats::{QueueSource, SchedulerStats};
