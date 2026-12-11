use std::sync::atomic::Ordering;

use super::super::super::dispatch::{WorkerCommand, WorkerWakeSignal};
use super::WorkerSelectionState;
use crate::machine::{MachineError, identity::MachineId};

pub(in crate::machine) fn notify_peer_stealers(
    state: &mut WorkerSelectionState,
    signals: &[WorkerWakeSignal],
) -> Result<bool, MachineError> {
    let worker_count = signals.len();
    if worker_count <= 1 {
        return Ok(false);
    }

    // Rotate notification priority so the first peer after the producer does
    // not receive the first scheduling opportunity on every publication.
    let peer_count = worker_count - 1;
    let start = state.notification_cursor % peer_count;
    state.notification_cursor = (state.notification_cursor + 1) % peer_count;

    let mut notified = false;
    for step in 0..peer_count {
        let peer_offset = 1 + ((start + step) % peer_count);
        let index = (state.worker_id.index() + peer_offset) % worker_count;
        let signal = &signals[index];
        if signal.control.is_stopping()? {
            signal.pending.store(false, Ordering::Release);
            continue;
        }
        if signal.pending.swap(true, Ordering::AcqRel) {
            notified = true;
            continue;
        }
        match signal.sender.send(WorkerCommand::Wake) {
            Ok(()) => notified = true,
            Err(error) => {
                signal.pending.store(false, Ordering::Release);
                if !signal.control.is_stopping()? {
                    return Err(MachineError::WorkerChannelClosed {
                        machine_id: MachineId::new(index),
                        message: error.to_string(),
                    });
                }
            }
        }
    }
    Ok(notified)
}
