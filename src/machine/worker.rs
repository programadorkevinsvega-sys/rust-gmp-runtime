use crate::machine::ReusableSender;
use crossbeam_deque::Injector;
use std::panic::UnwindSafe;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};

use super::MachineWorkerBootstrap;
use super::error::MachineError;
use super::identity::MachineId;
use super::representation::MachineSnapshot;

#[path = "worker/control.rs"]
mod control;
#[path = "worker/debug.rs"]
mod debug;
#[path = "worker/dispatch.rs"]
mod dispatch;
#[path = "worker/execution.rs"]
mod execution;
#[path = "worker/factory.rs"]
mod factory;
#[path = "worker/notifications.rs"]
mod notifications;

pub(super) use control::WorkerControl;
use dispatch::{DispatchTask, WorkerCommand};
pub(super) use dispatch::{
    WorkerInjector, WorkerRunQueue, WorkerTopology, WorkerWakeChannel, WorkerWakeSignal,
};

pub(super) struct Worker {
    pub(super) id: MachineId,
    control: Arc<WorkerControl>,
    commands: ReusableSender<WorkerCommand>,
    command_gate: RwLock<()>,
    injector: Arc<Injector<DispatchTask>>,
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
        } = spawn;
        let thread_control = Arc::clone(&control);
        let stealers = topology.stealers;
        let injector = injector.0;
        let thread_injector = Arc::clone(&injector);
        let self_wake = channel.sender.clone();
        let thread_wake_signals = Arc::clone(&wake_signals);
        let join = thread::Builder::new()
            .name(format!("rust-gmp-machine-{}", id.index()))
            .spawn(move || {
                execution::run_worker(
                    id,
                    bootstrap,
                    Arc::clone(&thread_control),
                    execution::WorkerRunContext {
                        commands: channel.receiver,
                        local: queue.local,
                        injector: thread_injector,
                        stealers,
                        wake_pending: channel.pending,
                        self_wake,
                        wake_signals: thread_wake_signals,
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

    pub(super) fn dispatch<F>(
        &self,
        routine: crate::routine::Routine,
        permit: crate::routine::ExecutionPermit,
        entry: F,
    ) -> Result<crate::machine::RoutineJoinHandle, MachineError>
    where
        F: FnOnce() + Send + UnwindSafe + 'static,
    {
        let _gate = self
            .command_gate
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (task, handle) = DispatchTask::new(self.id, routine, permit, entry);
        self.injector.push(task);
        if let Err(error) = self.notify_target_and_peer() {
            self.discard_injected_work();
            drop(handle);
            return Err(error);
        }
        Ok(handle)
    }

    pub(super) fn dispatch_continuation(
        &self,
        routine: crate::routine::Routine,
        permit: crate::routine::ExecutionPermit,
        completion: ReusableSender<crate::machine::DispatchEvent>,
    ) -> Result<(), MachineError> {
        let _gate = self
            .command_gate
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.injector.push(DispatchTask::new_continuation(
            self.id, routine, permit, completion,
        ));
        if let Err(error) = self.notify_target_and_peer() {
            self.discard_injected_work();
            return Err(error);
        }
        Ok(())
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
