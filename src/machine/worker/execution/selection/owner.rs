use super::super::super::control::WorkerControl;
use super::super::super::dispatch::WorkerWakeSignal;
use super::super::super::runqueue::WorkerRunQueue;
use super::super::selection::{WorkerSelectionState, notify_peer_stealers};
use crate::machine::MachineError;
use crate::queue::WorkItem;

pub(super) fn pop_owner_and_offer(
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
