use crate::machine::ReusableSender;
use crate::queue::WorkItem;
use std::collections::VecDeque;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};

use super::MachineWorkerBootstrap;
use super::error::MachineError;
use super::identity::MachineId;
use super::representation::MachineSnapshot;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WorkerQueueSource {
    ProcessorLocal,
    Injection,
    Global,
    Continuation,
}

impl WorkerQueueSource {
    pub(crate) const ALL: [Self; 4] = [
        Self::ProcessorLocal,
        Self::Injection,
        Self::Global,
        Self::Continuation,
    ];
}

pub(crate) trait MachineWorkerWorkSource: Send + Sync + 'static {
    fn prepare_selection(&self, machine_id: MachineId) -> Result<(), MachineError>;

    fn fill_runqueue(
        &self,
        machine_id: MachineId,
        source: WorkerQueueSource,
        output: &mut VecDeque<WorkItem>,
        limit: usize,
    ) -> Result<usize, MachineError>;

    fn dispatch_completed(
        &self,
        machine_id: MachineId,
        routine_id: crate::routine::RoutineId,
    ) -> Result<(), MachineError>;

    fn record_failure(&self, machine_id: MachineId, message: String) -> Result<(), MachineError>;

    fn has_work(&self, machine_id: MachineId) -> Result<bool, MachineError>;
}

#[path = "worker/control.rs"]
mod control;
#[path = "worker/debug.rs"]
mod debug;
#[path = "worker/dispatch.rs"]
mod dispatch;
#[path = "worker/dispatch_api.rs"]
mod dispatch_api;
#[path = "worker/execution.rs"]
mod execution;
#[path = "worker/factory.rs"]
mod factory;
#[path = "worker/injector.rs"]
mod injector;
#[path = "worker/notifications.rs"]
mod notifications;
#[path = "worker/runqueue.rs"]
mod runqueue;

pub(super) use control::WorkerControl;
use dispatch::WorkerCommand;
pub(super) use dispatch::{WorkerWakeChannel, WorkerWakeSignal};
pub(super) use injector::WorkerInjector;
pub(super) use runqueue::{WorkerRunQueue, WorkerTopology};

pub(super) struct Worker {
    pub(super) id: MachineId,
    control: Arc<WorkerControl>,
    commands: ReusableSender<WorkerCommand>,
    command_gate: RwLock<()>,
    injector: WorkerInjector,
    wake_signals: Arc<Vec<WorkerWakeSignal>>,
    next_waker: AtomicUsize,
    join: Option<JoinHandle<Result<(), MachineError>>>,
}

pub(super) struct WorkerSpawn {
    pub(super) control: Arc<WorkerControl>,
    pub(super) queue: WorkerRunQueue,
    pub(super) topology: WorkerTopology,
    pub(super) injector: WorkerInjector,
    pub(super) channel: WorkerWakeChannel,
    pub(super) wake_signals: Arc<Vec<WorkerWakeSignal>>,
    pub(super) work_source: Option<Arc<dyn MachineWorkerWorkSource>>,
}

impl Worker {
    pub(super) fn spawn(
        id: MachineId,
        bootstrap: Arc<dyn MachineWorkerBootstrap>,
        spawn: WorkerSpawn,
    ) -> Result<Self, MachineError> {
        let WorkerSpawn {
            control,
            queue,
            topology,
            injector,
            channel,
            wake_signals,
            work_source,
        } = spawn;
        let thread_control = Arc::clone(&control);
        let stealers = topology.stealers;
        let thread_injector = injector.clone();
        let self_wake = channel.sender.clone();
        let thread_wake_signals = Arc::clone(&wake_signals);
        let thread_work_source = work_source;
        let join = thread::Builder::new()
            .name(format!("rust-gmp-machine-{}", id.index()))
            .spawn(move || {
                execution::run_worker(
                    id,
                    bootstrap,
                    Arc::clone(&thread_control),
                    execution::WorkerRunContext {
                        commands: channel.receiver,
                        local: queue,
                        injector: thread_injector,
                        stealers,
                        wake_pending: channel.pending,
                        self_wake,
                        wake_signals: thread_wake_signals,
                        work_source: thread_work_source,
                    },
                )
            })
            .map_err(|source| MachineError::ThreadSpawn {
                machine_id: id,
                source,
            })?;
        Ok(Self {
            id,
            control,
            commands: channel.sender,
            command_gate: RwLock::new(()),
            injector,
            wake_signals,
            next_waker: AtomicUsize::new(0),
            join: Some(join),
        })
    }

    pub(super) fn wait_started(&self) -> Result<(), MachineError> {
        self.control.wait_started()
    }

    pub(super) fn snapshot(&self) -> Result<MachineSnapshot, MachineError> {
        self.control.snapshot()
    }

    pub(super) fn is_accepting(&self) -> Result<bool, MachineError> {
        Ok(!self.control.is_stopping()?)
    }

    pub(super) fn request_stop(&self) -> Result<(), MachineError> {
        if self.join.is_none() || !self.control.request_stop()? {
            return Ok(());
        }
        let _gate = self
            .command_gate
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.commands.send(WorkerCommand::Stop).map_err(|error| {
            let message = match error.0 {
                WorkerCommand::Wake => "unexpected wake command returned",
                WorkerCommand::Stop => "unexpected stop command returned",
            };
            MachineError::WorkerChannelClosed {
                machine_id: self.id,
                message: format!("worker stop notification failed: {message}"),
            }
        })
    }

    pub(super) fn join(&mut self) -> Result<(), MachineError> {
        let Some(join) = self.join.take() else {
            return Ok(());
        };
        match join.join() {
            Ok(result) => result,
            Err(payload) => {
                drop(payload);
                Err(MachineError::WorkerPanicked {
                    machine_id: self.id,
                })
            }
        }
    }
    pub(super) fn is_joinable(&self) -> bool {
        self.join.is_some()
    }
}
