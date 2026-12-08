//! Allocation attribution for the stackful dispatch benchmark.
//!
//! This optional instrumentation is enabled only by the
//! `allocation-instrumentation` Cargo feature. Its allocation callback uses
//! thread-local stage metadata and atomics; it does not allocate or lock.

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

const STAGE_COUNT: usize = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum AllocationStage {
    /// Worker dispatch setup before entering the routine context.
    WorkerDispatch = 0,
    /// Actual stackful routine execution, including a resumed context.
    RoutineResume = 1,
    /// Publication of the yielded, waiting, or terminal outcome.
    OutcomePublication = 2,
}

impl AllocationStage {
    const fn index(self) -> usize {
        self as usize
    }

    /// Returns the stable machine-readable stage name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::WorkerDispatch => "worker_dispatch",
            Self::RoutineResume => "routine_resume",
            Self::OutcomePublication => "outcome_publication",
        }
    }
}

#[derive(Default)]
struct StageCounters {
    calls: AtomicUsize,
    bytes: AtomicUsize,
    reallocations: AtomicUsize,
}

impl StageCounters {
    fn reset(&self) {
        self.calls.store(0, Ordering::Relaxed);
        self.bytes.store(0, Ordering::Relaxed);
        self.reallocations.store(0, Ordering::Relaxed);
    }

    fn snapshot(&self) -> StageSnapshot {
        StageSnapshot {
            calls: self.calls.load(Ordering::Relaxed),
            bytes: self.bytes.load(Ordering::Relaxed),
            reallocations: self.reallocations.load(Ordering::Relaxed),
        }
    }
}

struct WorkerCounters {
    stages: [StageCounters; STAGE_COUNT],
}

impl WorkerCounters {
    fn new() -> Self {
        Self {
            stages: std::array::from_fn(|_| StageCounters::default()),
        }
    }
}

struct Registry {
    workers: Box<[WorkerCounters]>,
    unclassified: StageCounters,
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

thread_local! {
    static CURRENT_STAGE: Cell<Option<(usize, AllocationStage)>> = const { Cell::new(None) };
}

/// A snapshot of allocations observed in one worker and dispatch stage.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StageSnapshot {
    /// Successful allocation and reallocation calls.
    pub calls: usize,
    /// Total requested bytes across those calls.
    pub bytes: usize,
    /// Successful reallocations included in `calls`.
    pub reallocations: usize,
}

/// Per-worker allocation data. The worker index identifies its native worker
/// thread because each Machine is permanently bound to one OS thread.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerSnapshot {
    /// Zero-based Machine/worker index.
    pub worker_index: usize,
    /// Counters in WorkerDispatch, RoutineResume, OutcomePublication order.
    pub stages: [StageSnapshot; STAGE_COUNT],
}

/// A point-in-time copy of the allocation counters.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AllocationSnapshot {
    /// Per-native-worker counters.
    pub workers: Vec<WorkerSnapshot>,
    /// Allocations made outside an instrumented worker dispatch stage.
    pub unclassified: StageSnapshot,
}

/// Initializes the fixed-size counter registry before workers start.
///
/// The registry is allocated once and reused for every benchmark sample.
/// Calling this again with the same worker count is harmless.
///
/// # Errors
/// Returns an error if `worker_count` is zero or conflicts with an existing
/// registry initialized for a different number of workers.
pub fn configure(worker_count: usize) -> Result<(), &'static str> {
    if worker_count == 0 {
        return Err("allocation instrumentation requires at least one worker");
    }
    if let Some(registry) = REGISTRY.get() {
        return if registry.workers.len() == worker_count {
            Ok(())
        } else {
            Err("allocation instrumentation already has a different worker count")
        };
    }
    let registry = Registry {
        workers: (0..worker_count)
            .map(|_| WorkerCounters::new())
            .collect::<Vec<_>>()
            .into_boxed_slice(),
        unclassified: StageCounters::default(),
    };
    let _ = REGISTRY.set(registry);
    match REGISTRY.get() {
        Some(registry) if registry.workers.len() == worker_count => Ok(()),
        Some(_) => Err("allocation instrumentation already has a different worker count"),
        None => Err("allocation instrumentation registry initialization failed"),
    }
}

/// Resets all counters without reallocating the registry.
pub fn reset() {
    if let Some(registry) = REGISTRY.get() {
        for worker in registry.workers.iter() {
            for stage in &worker.stages {
                stage.reset();
            }
        }
        registry.unclassified.reset();
    }
}

/// Marks the current native worker's dispatch stage until the returned guard
/// is dropped. Nested stages restore the previous stage on exit.
pub fn enter_worker_stage(worker_index: usize, stage: AllocationStage) -> StageGuard {
    let previous = CURRENT_STAGE.with(|current| current.replace(Some((worker_index, stage))));
    StageGuard { previous }
}

/// RAII guard restoring the previous thread-local allocation stage.
pub struct StageGuard {
    previous: Option<(usize, AllocationStage)>,
}

impl Drop for StageGuard {
    fn drop(&mut self) {
        CURRENT_STAGE.with(|current| current.set(self.previous));
    }
}

/// Records one successful allocation or reallocation.
///
/// This function is intended for a benchmark's global allocator callback.
/// It performs only TLS lookup and atomic increments; it does not allocate,
/// format, lock, or unwind.
pub fn record_allocation(bytes: usize, reallocation: bool) {
    let Some(registry) = REGISTRY.get() else {
        return;
    };
    let counters = CURRENT_STAGE.with(|current| match current.get() {
        Some((worker, stage)) => registry
            .workers
            .get(worker)
            .map(|entry| &entry.stages[stage.index()])
            .unwrap_or(&registry.unclassified),
        None => &registry.unclassified,
    });
    counters.calls.fetch_add(1, Ordering::Relaxed);
    counters.bytes.fetch_add(bytes, Ordering::Relaxed);
    if reallocation {
        counters.reallocations.fetch_add(1, Ordering::Relaxed);
    }
}

/// Returns the current worker/stage attribution, if any.
pub fn current_context() -> Option<(usize, AllocationStage)> {
    CURRENT_STAGE.with(Cell::get)
}

/// Copies all counters. Call outside the measured interval.
pub fn snapshot() -> Option<AllocationSnapshot> {
    let registry = REGISTRY.get()?;
    let workers = registry
        .workers
        .iter()
        .enumerate()
        .map(|(worker_index, worker)| WorkerSnapshot {
            worker_index,
            stages: std::array::from_fn(|index| worker.stages[index].snapshot()),
        })
        .collect();
    Some(AllocationSnapshot {
        workers,
        unclassified: registry.unclassified.snapshot(),
    })
}
