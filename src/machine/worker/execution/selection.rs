use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use super::super::WorkerInjector;
use super::super::control::WorkerControl;
use super::super::dispatch::{WorkerCommand, WorkerWakeSignal};
use super::super::runqueue::{SOURCE_BATCH_SIZE, WorkerRunQueue};
use super::MachineWorkerWorkSource;
use crate::machine::identity::MachineId;
use crate::machine::{MachineError, WorkerQueueSource};
use crate::queue::WorkItem;

pub(super) struct WorkerSelectionState {
    worker_id: MachineId,
    steal_cursor: usize,
    source_cursor: usize,
    stopping: bool,
    pub(super) retry_steal: bool,
    owner_retry_deferred: bool,
}

impl WorkerSelectionState {
    pub(super) fn new(worker_id: MachineId, worker_count: usize) -> Self {
        Self {
            worker_id,
            steal_cursor: (worker_id.index() + 1) % worker_count.max(1),
            source_cursor: 0,
            stopping: false,
            retry_steal: false,
            owner_retry_deferred: false,
        }
    }

    pub(super) fn set_stopping(&mut self, stopping: bool) {
        self.stopping = stopping;
    }
}

pub(super) fn take_next_task(
    state: &mut WorkerSelectionState,
    local: &mut WorkerRunQueue,
    injector: &WorkerInjector,
    work_source: Option<&dyn MachineWorkerWorkSource>,
    stealers: &[Arc<Mutex<VecDeque<WorkItem>>>],
    control: &WorkerControl,
    wake_signals: &[WorkerWakeSignal],
) -> Result<Option<WorkItem>, MachineError> {
    if state.stopping {
        local.reclaim_stealable();
        control.record_runqueue_depth(local.depth());
    }
    if let Some(task) = pop_owner_and_offer(state, local, control, wake_signals, !state.stopping)? {
        return Ok(Some(task));
    }
    if injector.drain(local, SOURCE_BATCH_SIZE) > 0 {
        control.record_injector_batch();
        control.record_runqueue_depth(local.depth());
        if let Some(task) =
            pop_owner_and_offer(state, local, control, wake_signals, !state.stopping)?
        {
            return Ok(Some(task));
        }
    }
    if let Some(source) = work_source {
        source.prepare_selection(state.worker_id)?;
        let source_count = WorkerQueueSource::ALL.len();
        let source_start = state.source_cursor % source_count;
        for offset in 0..source_count {
            let source_index = (source_start + offset) % source_count;
            let queue_source = WorkerQueueSource::ALL[source_index];
            state.source_cursor = (source_index + 1) % source_count;
            let filled = source.fill_runqueue(
                state.worker_id,
                queue_source,
                &mut local.local,
                SOURCE_BATCH_SIZE,
            )?;
            if filled > 0 {
                control.record_runqueue_depth(local.depth());
                if queue_source == WorkerQueueSource::Continuation
                    && !state.stopping
                    && wake_signals.len() > 1
                {
                    let offered = local.offer_stealable();
                    if offered > 0 {
                        notify_peer_stealers(state.worker_id, wake_signals)?;
                        state.retry_steal = true;
                        state.owner_retry_deferred = false;
                    }
                }
                if let Some(task) =
                    pop_owner_and_offer(state, local, control, wake_signals, !state.stopping)?
                {
                    return Ok(Some(task));
                }
            }
        }
    }
    let count = stealers.len();
    if count == 0 {
        return Ok(None);
    }
    for offset in 0..count {
        let victim = (state.steal_cursor + offset) % count;
        if victim == state.worker_id.index() {
            continue;
        }
        control.record_steal_attempt();
        if let Some((task, has_more, stolen_items)) = local.steal_batch(&stealers[victim]) {
            control.record_steal_success();
            control.record_stolen_work_items(stolen_items as u64);
            control.record_runqueue_depth(local.depth());
            state.steal_cursor = (victim + 1) % count;
            state.retry_steal |= has_more;
            return Ok(Some(task));
        }
        control.record_steal_failure();
    }
    state.steal_cursor = (state.steal_cursor + 1) % count;
    if !local.is_stealable_empty() && state.retry_steal && !state.owner_retry_deferred {
        // Give awakened peers one worker cycle to claim a continuation. A self-wake
        // below provides one bounded retry before the owner reclaims its item.
        state.owner_retry_deferred = true;
        return Ok(None);
    }
    state.retry_steal = false;
    state.owner_retry_deferred = false;
    local.reclaim_stealable();
    control.record_runqueue_depth(local.depth());
    if let Some(task) = pop_owner_and_offer(state, local, control, wake_signals, !state.stopping)? {
        return Ok(Some(task));
    }
    Ok(None)
}

fn pop_owner_and_offer(
    state: &mut WorkerSelectionState,
    local: &mut WorkerRunQueue,
    control: &WorkerControl,
    wake_signals: &[WorkerWakeSignal],
    allow_steal_offer: bool,
) -> Result<Option<WorkItem>, MachineError> {
    let Some(task) = local.pop_owner() else {
        return Ok(None);
    };
    control.record_local_pop();
    if allow_steal_offer && wake_signals.len() > 1 {
        let offered = local.offer_stealable();
        if offered > 0 {
            let notified = notify_peer_stealers(state.worker_id, wake_signals)?;
            state.retry_steal |= offered > 0 || !notified;
        }
    }
    control.record_runqueue_depth(local.depth());
    Ok(Some(task))
}

pub(super) fn notify_peer_stealers(
    id: MachineId,
    signals: &[WorkerWakeSignal],
) -> Result<bool, MachineError> {
    let mut notified = false;
    let worker_count = signals.len();
    for offset in 1..worker_count {
        let index = (id.index() + offset) % worker_count;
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
