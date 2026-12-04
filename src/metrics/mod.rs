//! Runtime and scheduler diagnostic snapshots.

mod scheduler_stats;

pub use scheduler_stats::{
    DispatchCounts, QueueDepths, QueueSourceCounts, SchedulerMetricsSnapshot, WorkerActivity,
};

pub(crate) use scheduler_stats::{QueueSource, SchedulerStats};
