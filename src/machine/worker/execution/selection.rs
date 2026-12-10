use crossbeam_deque::{Injector, Steal, Stealer, Worker as LocalDeque};
use std::sync::atomic::Ordering;

use super::super::control::WorkerControl;
use super::super::dispatch::{WorkerCommand, WorkerWakeSignal};
use super::DispatchTask;
use crate::machine::identity::MachineId;

pub(super) fn take_next_task(
    id: MachineId,
    local: &mut LocalDeque<DispatchTask>,
    injector: &Injector<DispatchTask>,
    stealers: &[Stealer<DispatchTask>],
    steal_cursor: &mut usize,
    control: &WorkerControl,
    wake_signals: &[WorkerWakeSignal],
) -> Option<DispatchTask> {
    if let Some(task) = local.pop() {
        control.record_local_pop();
        return Some(task);
    }
    match injector.steal_batch_and_pop(local) {
        Steal::Success(task) => {
            control.record_injector_batch();
            notify_peer_stealers(id, wake_signals);
            return Some(task);
        }
        Steal::Retry | Steal::Empty => {}
    }
    if let Some(task) = local.pop() {
        control.record_local_pop();
        return Some(task);
    }
    let count = stealers.len();
    for offset in 0..count {
        let victim = (*steal_cursor + offset) % count;
        if victim == id.index() {
            continue;
        }
        for _ in 0..3 {
            control.record_steal_attempt();
            match stealers[victim].steal_batch_and_pop(local) {
                Steal::Success(task) => {
                    control.record_steal_success();
                    *steal_cursor = (victim + 1) % count;
                    return Some(task);
                }
                Steal::Retry => continue,
                Steal::Empty => break,
            }
        }
    }
    *steal_cursor = (*steal_cursor + 1) % count;
    None
}

pub(super) fn notify_peer_stealers(id: MachineId, signals: &[WorkerWakeSignal]) {
    for (index, signal) in signals.iter().enumerate() {
        if index == id.index() {
            continue;
        }
        if signal.control.is_stopping().unwrap_or(true) {
            signal.pending.store(false, Ordering::Release);
            continue;
        }
        if signal.pending.swap(true, Ordering::AcqRel) {
            continue;
        }
        if signal.sender.send(WorkerCommand::Wake).is_err() {
            signal.pending.store(false, Ordering::Release);
        }
    }
}
