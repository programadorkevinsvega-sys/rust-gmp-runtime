//! Allocation attribution for the stackful dispatch benchmark.
//!
//! This optional instrumentation is enabled only by the
//! `allocation-instrumentation` Cargo feature. Its allocation callback uses
//! thread-local stage metadata and atomics; it does not allocate or lock.

use std::cell::Cell;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

const STAGE_COUNT: usize = 6;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum AllocationStage {
    /// Scheduler pump selection, admission handoff, and in-flight bookkeeping.
    SchedulerSelection = 0,
    /// Publication of a yielded continuation back into scheduler-owned queues.
    ContinuationPublication = 1,
    /// Worker dispatch setup before entering the routine context.
    WorkerDispatch = 2,
    /// First execution of a routine's one-shot entry closure.
    RoutineStart = 3,
    /// Execution after returning to a previously suspended stackful context.
    RoutineResume = 4,
    /// Publication of the yielded, waiting, or terminal worker outcome.
    OutcomePublication = 5,
}

impl AllocationStage {
    const fn index(self) -> usize {
        self as usize
    }

    /// Returns the stable machine-readable stage name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::SchedulerSelection => "scheduler_selection",
            Self::ContinuationPublication => "continuation_publication",
            Self::WorkerDispatch => "worker_dispatch",
            Self::RoutineStart => "routine_start",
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
    scheduler_stages: [StageCounters; STAGE_COUNT],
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
    /// Counters in stage-enum order; scheduler-only stages remain zero.
    pub stages: [StageSnapshot; STAGE_COUNT],
}

/// A point-in-time copy of the allocation counters.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AllocationSnapshot {
    /// Per-native-worker counters.
    pub workers: Vec<WorkerSnapshot>,
    /// Scheduler-pump thread counters, in stage-enum order.
    pub scheduler_stages: [StageSnapshot; STAGE_COUNT],
    /// Allocations made outside an instrumented scheduler or worker stage.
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
        scheduler_stages: std::array::from_fn(|_| StageCounters::default()),
        unclassified: StageCounters::default(),
    };
    if let Err(duplicate) = REGISTRY.set(registry) {
        drop(duplicate);
    }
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
        for stage in &registry.scheduler_stages {
            stage.reset();
        }
        registry.unclassified.reset();
    }
}

/// Marks the current native worker's dispatch stage until the returned guard
/// is dropped. Nested stages restore the previous stage on exit.
pub fn enter_worker_stage(worker_index: usize, stage: AllocationStage) -> StageGuard {
    let previous = CURRENT_STAGE.with(|current| current.replace(Some((worker_index, stage))));
    StageGuard {
        previous,
        _not_send: PhantomData,
    }
}

/// Marks a scheduler-pump stage on the calling thread.
pub fn enter_scheduler_stage(stage: AllocationStage) -> StageGuard {
    let previous = CURRENT_STAGE.with(|current| current.replace(Some((usize::MAX, stage))));
    StageGuard {
        previous,
        _not_send: PhantomData,
    }
}

/// RAII guard restoring the previous thread-local allocation stage.
pub struct StageGuard {
    previous: Option<(usize, AllocationStage)>,
    _not_send: PhantomData<Rc<()>>,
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
        Some((usize::MAX, stage)) => &registry.scheduler_stages[stage.index()],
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
        scheduler_stages: std::array::from_fn(|index| registry.scheduler_stages[index].snapshot()),
        unclassified: registry.unclassified.snapshot(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocation_stages_are_thread_local_and_worker_scoped()
    -> Result<(), Box<dyn std::error::Error>> {
        configure(2).map_err(std::io::Error::other)?;
        reset();

        let other_worker = std::thread::spawn(|| {
            let _stage = enter_worker_stage(1, AllocationStage::RoutineResume);
            record_allocation(48, false);
        });

        {
            let _stage = enter_worker_stage(0, AllocationStage::WorkerDispatch);
            record_allocation(32, true);
        }

        other_worker
            .join()
            .map_err(|_| std::io::Error::other("instrumentation worker panicked"))?;

        let observed = snapshot()
            .ok_or_else(|| std::io::Error::other("instrumentation registry unavailable"))?;
        assert_eq!(observed.workers[0].stages[2].calls, 1);
        assert_eq!(observed.workers[0].stages[2].bytes, 32);
        assert_eq!(observed.workers[0].stages[2].reallocations, 1);
        assert_eq!(observed.workers[1].stages[3].calls, 1);
        assert_eq!(observed.workers[1].stages[3].bytes, 48);
        assert_eq!(observed.workers[1].stages[3].reallocations, 0);
        assert_eq!(observed.unclassified.calls, 0);
        Ok(())
    }
}
