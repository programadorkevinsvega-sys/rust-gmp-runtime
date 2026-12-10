use std::collections::VecDeque;
use std::sync::PoisonError;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use super::super::control::WorkerControl;
use super::super::dispatch::{DispatchTask, WorkerCommand, WorkerWakeSignal};
use super::super::runqueue::{WorkerInjector, WorkerRunQueue};
use crate::machine::identity::MachineId;

pub(super) fn take_next_task(
    id: MachineId,
    local: &mut WorkerRunQueue,
    injector: &WorkerInjector,
    stealers: &[Arc<Mutex<VecDeque<DispatchTask>>>],
    steal_cursor: &mut usize,
    control: &WorkerControl,
    wake_signals: &[WorkerWakeSignal],
) -> Option<DispatchTask> {
    if let Some(task) = local.pop_owner() {
        control.record_local_pop();
        return Some(task);
    }
    if injector.drain(local) > 0 {
        control.record_injector_batch();
        notify_peer_stealers(id, wake_signals);
        local.offer_stealable();
        if let Some(task) = local.pop_owner() {
            control.record_local_pop();
            return Some(task);
        }
    }
    if let Some(task) = local.pop_owner() {
        control.record_local_pop();
        return Some(task);
    }
    let count = stealers.len();
    if count == 0 {
        return None;
    }
    for offset in 0..count {
        let victim = (*steal_cursor + offset) % count;
        if victim == id.index() {
            continue;
        }
        control.record_steal_attempt();
        let mut guard = stealers[victim]
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(task) = guard.pop_front() {
            control.record_steal_success();
            *steal_cursor = (victim + 1) % count;
            return Some(task);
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
