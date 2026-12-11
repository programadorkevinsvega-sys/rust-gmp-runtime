use std::sync::Arc;

use super::super::WorkerInjector;
use super::super::control::WorkerControl;
use super::super::dispatch::WorkerWakeSignal;
use super::super::runqueue::{SOURCE_BATCH_SIZE, StealableQueue, WorkerRunQueue};
use super::MachineWorkerWorkSource;
use crate::machine::identity::MachineId;
use crate::machine::{MachineError, WorkerQueueSource};
use crate::queue::WorkItem;

#[path = "selection/notifications.rs"]
mod notifications;

pub(in crate::machine) use notifications::notify_peer_stealers;

const STEAL_RETRY_ROUNDS_PER_WORKER: usize = 2;

pub(super) struct WorkerSelectionState {
    worker_id: MachineId,
    steal_cursor: usize,
    notification_cursor: usize,
    source_cursor: usize,
    stopping: bool,
    pub(super) retry_steal: bool,
    steal_retry_rounds: usize,
}

impl WorkerSelectionState {
    pub(super) fn new(worker_id: MachineId, worker_count: usize) -> Self {
        Self {
            worker_id,
            steal_cursor: (worker_id.index() + 1) % worker_count.max(1),
            notification_cursor: 0,
            source_cursor: 0,
            stopping: false,
            retry_steal: false,
            steal_retry_rounds: 0,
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
    stealers: &[Arc<StealableQueue>],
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
    if !state.stopping && !local.is_stealable_empty() {
        return Ok(None);
    }
    let injector_quota = if state.stopping {
        SOURCE_BATCH_SIZE
    } else if let Some(source) = work_source {
        source.reserve_worker_batch(state.worker_id, SOURCE_BATCH_SIZE)?
    } else {
        SOURCE_BATCH_SIZE
    };
    if injector_quota > 0 {
        let drained = injector.drain(local, injector_quota);
        if let Some(source) = work_source.filter(|_| !state.stopping) {
            source.finish_worker_batch(
                state.worker_id,
                injector_quota,
                drained,
                drained,
            )?;
        }
        if drained > 0 {
            control.record_injector_batch();
            control.record_runqueue_depth(local.depth());
            if let Some(task) =
                pop_owner_and_offer(state, local, control, wake_signals, !state.stopping)?
            {
                return Ok(Some(task));
            }
            if !state.stopping && !local.is_stealable_empty() {
                return Ok(None);
            }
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
                if let Some(task) =
                    pop_owner_and_offer(state, local, control, wake_signals, !state.stopping)?
                {
                    return Ok(Some(task));
                }
                if !state.stopping && !local.is_stealable_empty() {
                    return Ok(None);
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
            if !has_more {
                // Wake the owner when its published batch has been fully
                // claimed so it can expose the next local batch to peers.
                notifications::notify_worker(victim, wake_signals)?;
            }
            state.steal_retry_rounds = 0;
            return Ok(Some(task));
        }
        control.record_steal_failure();
    }
    state.steal_cursor = (state.steal_cursor + 1) % count;
    if !local.is_stealable_empty()
        && state.retry_steal
        && state.steal_retry_rounds < stealers.len().saturating_mul(STEAL_RETRY_ROUNDS_PER_WORKER)
    {
        // Keep the batch visible across several self-wake cycles. Peer workers
        // are notified before this point; one failed probe is not evidence that
        // they had a scheduling opportunity to claim the published work.
        state.steal_retry_rounds += 1;
        return Ok(None);
    }
    state.retry_steal = false;
    state.steal_retry_rounds = 0;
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
    if allow_steal_offer && wake_signals.len() > 1 {
        let offered = local.offer_stealable();
        if offered > 0 || !local.is_stealable_empty() {
            let notified = notify_peer_stealers(state, wake_signals)?;
            let mut idle_peer = false;
            if notified {
                for (index, signal) in wake_signals.iter().enumerate() {
                    if index != state.worker_id.index() && signal.control.is_idle()? {
                        idle_peer = true;
                        break;
                    }
                }
            }
            if notified && idle_peer {
                // Yield the batch only when at least one peer can currently
                // claim it. If every peer is executing a routine, keep making
                // owner progress instead of waiting on workers blocked in user
                // code (for example, a barrier).
                state.retry_steal = false;
                state.steal_retry_rounds = 0;
                control.record_runqueue_depth(local.depth());
                return Ok(None);
            }
            if notified {
                // No peer is currently able to steal. Reclaim the shared batch
                // so the owner keeps progressing until a peer becomes idle.
                local.reclaim_stealable();
                state.retry_steal = false;
            } else {
                state.retry_steal = true;
            }
        }
    }
    let Some(task) = local.pop_owner() else {
        return Ok(None);
    };
    control.record_local_pop();
    control.record_runqueue_depth(local.depth());
    Ok(Some(task))
}
