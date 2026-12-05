use std::panic::UnwindSafe;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};

use super::MachineWorkerBootstrap;
use super::error::MachineError;
use super::identity::MachineId;
use super::representation::MachineSnapshot;

#[path = "worker/control.rs"]
mod control;
#[path = "worker/dispatch.rs"]
mod dispatch;
#[path = "worker/execution.rs"]
mod execution;

pub(super) use control::WorkerControl;
use dispatch::{DispatchTask, WorkerCommand, command_channel};

#[derive(Debug)]
pub(super) struct Worker {
    pub(super) id: MachineId,
    control: Arc<WorkerControl>,
    commands: SyncSender<WorkerCommand>,
    command_gate: RwLock<()>,
    join: Option<JoinHandle<Result<(), MachineError>>>,
}

impl Worker {
    pub(super) fn spawn(
        id: MachineId,
        bootstrap: Arc<dyn MachineWorkerBootstrap>,
    ) -> Result<Self, MachineError> {
        let control = Arc::new(WorkerControl::new(id));
        let thread_control = Arc::clone(&control);
        let (commands, receiver) = command_channel();
        let join = thread::Builder::new()
            .name(format!("rust-gmp-machine-{}", id.index()))
            .spawn(move || {
                execution::run_worker(id, bootstrap, Arc::clone(&thread_control), receiver)
            })
            .map_err(|source| MachineError::ThreadSpawn {
                machine_id: id,
                source,
            })?;
        Ok(Self {
            id,
            control,
            commands,
            command_gate: RwLock::new(()),
            join: Some(join),
        })
    }

    pub(super) fn wait_started(&self) -> Result<(), MachineError> {
        self.control.wait_started()
    }

    pub(super) fn snapshot(&self) -> Result<MachineSnapshot, MachineError> {
        self.control.snapshot()
    }

    pub(super) fn request_stop(&self) -> Result<(), MachineError> {
        if self.join.is_none() || !self.control.request_stop()? {
            return Ok(());
        }
        let _gate = self
            .command_gate
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.commands
            .send(WorkerCommand::Stop)
            .map_err(|error| MachineError::WorkerChannelClosed {
                machine_id: self.id,
                message: error.to_string(),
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
        if self.control.is_stopping()? {
            return Err(MachineError::WorkerChannelClosed {
                machine_id: self.id,
                message: "worker is stopping".into(),
            });
        }
        let (task, handle) = DispatchTask::new(self.id, routine, permit, entry);
        self.commands
            .send(WorkerCommand::Run(task))
            .map_err(|error| {
                let message = match &error.0 {
                    WorkerCommand::Run(_) => "worker command channel is closed",
                    WorkerCommand::Stop => "worker returned an unexpected stop command",
                };
                drop(error);
                MachineError::WorkerChannelClosed {
                    machine_id: self.id,
                    message: message.into(),
                }
            })?;
        Ok(handle)
    }

    pub(super) fn dispatch_continuation(
        &self,
        routine: crate::routine::Routine,
        permit: crate::routine::ExecutionPermit,
        completion: std::sync::mpsc::SyncSender<super::join::DispatchEvent>,
    ) -> Result<(), MachineError> {
        let _gate = self
            .command_gate
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.control.is_stopping()? {
            return Err(MachineError::WorkerChannelClosed {
                machine_id: self.id,
                message: "worker is stopping".into(),
            });
        }
        let task = DispatchTask::new_continuation(self.id, routine, permit, completion);
        self.commands
            .send(WorkerCommand::Run(task))
            .map_err(|error| {
                let message = match &error.0 {
                    WorkerCommand::Run(_) => "worker command channel is closed",
                    WorkerCommand::Stop => "worker returned an unexpected stop command",
                };
                drop(error);
                MachineError::WorkerChannelClosed {
                    machine_id: self.id,
                    message: message.into(),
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
