use std::any::Any;
use std::panic::UnwindSafe;
use std::sync::Arc;
use std::sync::mpsc::Sender;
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
    commands: Sender<WorkerCommand>,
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

    pub(super) fn join(&mut self) -> Result<(), MachineError> {
        let Some(join) = self.join.take() else {
            return Ok(());
        };
        match join.join() {
            Ok(result) => result,
            Err(payload) => Err(worker_panic_error(self.id, payload.as_ref())),
        }
    }

    pub(super) fn is_joinable(&self) -> bool {
        self.join.is_some()
    }
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.clone();
    }
    if let Some(message) = payload.downcast_ref::<&'static str>() {
        return (*message).to_owned();
    }
    "worker panicked with a non-string payload".into()
}

fn worker_panic_error(machine_id: MachineId, payload: &(dyn Any + Send)) -> MachineError {
    MachineError::WorkerFailed {
        machine_id,
        message: format!("worker panicked: {}", panic_message(payload)),
    }
}

#[cfg(test)]
mod tests {
    use super::{MachineError, MachineId, panic_message, worker_panic_error};
    use std::any::Any;
    use std::error::Error;

    #[test]
    fn panic_message_preserves_string_payload() {
        let payload: Box<dyn Any + Send> = Box::new(String::from("worker failure"));
        assert_eq!(panic_message(payload.as_ref()), "worker failure");
    }

    #[test]
    fn panic_message_reports_non_string_payload() {
        let payload: Box<dyn Any + Send> = Box::new(42_u8);
        assert_eq!(
            panic_message(payload.as_ref()),
            "worker panicked with a non-string payload"
        );
    }

    #[test]
    fn worker_panic_uses_legacy_failure_variant_with_context() -> Result<(), Box<dyn Error>> {
        let payload: Box<dyn Any + Send> = Box::new(String::from("worker failure"));
        let error = worker_panic_error(MachineId::new(3), payload.as_ref());
        match error {
            MachineError::WorkerFailed {
                machine_id,
                message,
            } => {
                assert_eq!(machine_id.index(), 3);
                assert!(message.contains("worker failure"));
                Ok(())
            }
            other @ (MachineError::EmptyWorkerSet
            | MachineError::UnknownMachine { .. }
            | MachineError::Routine(_)
            | MachineError::WorkerChannelClosed { .. }
            | MachineError::DispatchRejected { .. }
            | MachineError::ThreadSpawn { .. }
            | MachineError::StartupCleanup { .. }
            | MachineError::ControlPoisoned { .. }
            | MachineError::WorkerPanicked { .. }) => Err(other.into()),
        }
    }
}
