use std::sync::atomic::Ordering;

use super::super::control::WorkerControl;
use super::{WorkerCommand, WorkerRunContext};
use crate::machine::{MachineError, MachineId, TrySendError};

pub(super) fn schedule_self_wake(
    id: MachineId,
    context: &WorkerRunContext,
    control: &WorkerControl,
    work_pending: bool,
) -> Result<(), MachineError> {
    if !work_pending || control.is_stopping()? || context.wake_pending.swap(true, Ordering::AcqRel)
    {
        return Ok(());
    }

    match context.self_wake.try_send(WorkerCommand::Wake) {
        Ok(()) | Err(TrySendError::Full(WorkerCommand::Wake)) => Ok(()),
        Err(TrySendError::Closed(WorkerCommand::Wake)) => {
            context.wake_pending.store(false, Ordering::Release);
            Ok(())
        }
        Err(TrySendError::Full(WorkerCommand::Stop))
        | Err(TrySendError::Closed(WorkerCommand::Stop)) => Err(MachineError::WorkerFailed {
            machine_id: id,
            message: "worker self-wake attempted to send a stop command".into(),
        }),
    }
}
