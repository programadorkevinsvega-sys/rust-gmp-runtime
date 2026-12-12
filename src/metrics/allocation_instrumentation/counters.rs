use super::StageSnapshot;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
pub(super) struct StageCounters {
    pub(super) calls: AtomicUsize,
    pub(super) bytes: AtomicUsize,
    pub(super) reallocations: AtomicUsize,
}

impl StageCounters {
    pub(super) fn reset(&self) {
        self.calls.store(0, Ordering::Relaxed);
        self.bytes.store(0, Ordering::Relaxed);
        self.reallocations.store(0, Ordering::Relaxed);
    }

    pub(super) fn snapshot(&self) -> StageSnapshot {
        StageSnapshot {
            calls: self.calls.load(Ordering::Relaxed),
            bytes: self.bytes.load(Ordering::Relaxed),
            reallocations: self.reallocations.load(Ordering::Relaxed),
        }
    }
}

pub(super) struct WorkerCounters {
    pub(super) stages: [StageCounters; super::STAGE_COUNT],
}

impl WorkerCounters {
    pub(super) fn new() -> Self {
        Self {
            stages: std::array::from_fn(|_| StageCounters::default()),
        }
    }
}
