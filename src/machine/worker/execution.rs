use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::machine::ReusableReceiver;

use super::WorkerInjector;
use super::dispatch::{WorkerCommand, WorkerWakeSignal};
use super::runqueue::StealableQueue;
use crate::machine::worker::MachineWorkerWorkSource;

#[path = "execution/prepare.rs"]
mod prepare;

#[path = "execution/lifecycle.rs"]
mod lifecycle;
#[path = "execution/selection.rs"]
mod selection;
#[path = "execution/wake.rs"]
mod wake;

#[path = "execution/identity.rs"]
mod identity;

const DISPATCH_QUANTUM: usize = 1;

pub(super) struct WorkerRunContext {
    pub(super) commands: ReusableReceiver<WorkerCommand>,
    pub(super) local: super::runqueue::WorkerRunQueue,
    pub(super) injector: WorkerInjector,
    pub(super) stealers: Vec<Arc<StealableQueue>>,
    pub(super) wake_pending: Arc<AtomicBool>,
    pub(super) self_wake: crate::machine::ReusableSender<WorkerCommand>,
    pub(super) wake_signals: Arc<Vec<WorkerWakeSignal>>,
    pub(super) work_source: Option<Arc<dyn MachineWorkerWorkSource>>,
}

#[path = "execution/worker_loop.rs"]
mod worker_loop;
pub(super) use worker_loop::run_worker;

#[cfg(test)]
#[path = "execution/tests.rs"]
mod tests;
