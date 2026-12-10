use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use super::super::control::WorkerControl;
use super::super::dispatch::{WorkerCommand, WorkerWakeSignal};
use super::super::runqueue::{WorkerInjector, WorkerRunQueue};
use crate::machine::identity::MachineId;
use crate::queue::WorkItem;

pub(super) fn take_next_task(
    id: MachineId,
    local: &mut WorkerRunQueue,
    injector: &WorkerInjector,
    stealers: &[Arc<Mutex<VecDeque<WorkItem>>>],
    steal_cursor: &mut usize,
    control: &WorkerControl,
    wake_signals: &[WorkerWakeSignal],
) -> Option<WorkItem> {
    if let Some(task) = pop_owner_and_offer(id, local, control, wake_signals) {
        return Some(task);
    }
    if injector.drain(local) > 0 {
        control.record_injector_batch();
        if local.offer_stealable() > 0 {
            notify_peer_stealers(id, wake_signals);
        }
        if let Some(task) = pop_owner_and_offer(id, local, control, wake_signals) {
            return Some(task);
        }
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
        if let Some(task) = local.steal_batch(&stealers[victim]) {
            control.record_steal_success();
            *steal_cursor = (victim + 1) % count;
            return Some(task);
        }
        control.record_steal_failure();
    }
    *steal_cursor = (*steal_cursor + 1) % count;
    None
}

fn pop_owner_and_offer(
    id: MachineId,
    local: &mut WorkerRunQueue,
    control: &WorkerControl,
    wake_signals: &[WorkerWakeSignal],
) -> Option<WorkItem> {
    let task = local.pop_owner()?;
    control.record_local_pop();
    if local.offer_stealable() > 0 {
        notify_peer_stealers(id, wake_signals);
    }
    Some(task)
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
