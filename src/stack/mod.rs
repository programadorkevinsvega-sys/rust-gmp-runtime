//! Stable, guard-protected stack reservations for runtime routines.
#![allow(unsafe_code)]

mod admission;
mod admission_refresh;
mod allocator;
mod backend;
#[cfg(feature = "allocator-benchmark")]
mod benchmark_metrics;
#[cfg(feature = "allocator-benchmark")]
mod block_experimental;
mod config;
mod diagnostics;
mod error;
mod go_inspired;
mod mapping;
mod metrics;
mod process_metrics;
mod protection;
mod size;
mod vma;

pub use allocator::StackManager;
pub use backend::StackBackend;
pub(crate) use backend::StackLease;
#[cfg(feature = "allocator-benchmark")]
pub use benchmark_metrics::{StackBenchmarkMetrics, StackBenchmarkSnapshot};
#[cfg(feature = "allocator-benchmark")]
pub use block_experimental::{
    BlockStack, BlockStackManager, BlockStackMetrics, BlockStackTimingHandle,
    BlockStackTimingSnapshot,
};
pub use config::{DEFAULT_VMA_SAFETY_MARGIN, StackConfig, VmaPreflightConfig};
pub use error::StackError;
pub use go_inspired::{
    GoInspiredOptions, GoInspiredStack, GoInspiredStackManager, GoInspiredStackMetrics,
    GoInspiredTimingSnapshot, ProcessorStackCache,
};
pub use mapping::{Stack, StackBounds};
pub use metrics::StackMetrics;
pub use vma::VmaSnapshot;


#[cfg(test)]
#[path = "backend_tests.rs"]
mod backend_tests;
