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
    prefer_peer_steal: bool,
) -> Result<Option<WorkItem>, MachineError> {
    if allow_steal_offer && wake_signals.len() > 1 {
        let offered = local.offer_stealable_with_minimum(prefer_peer_steal);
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
            if notified {
                // A notification is an opportunity, not proof that a peer
                // claimed the batch. Keep it visible for bounded retry rounds.
                let retry_limit = wake_signals
                    .len()
                    .saturating_sub(1)
                    .max(1)
                    .saturating_mul(super::STEAL_RETRY_ROUNDS_PER_WORKER);
                if state.steal_retry_rounds < retry_limit {
                    state.retry_steal = true;
                    state.steal_retry_rounds += 1;
                    if idle_peer || prefer_peer_steal {
                        control.record_runqueue_depth(local.depth());
                        return Ok(None);
                    }
                    // A busy peer cannot steal yet. Keep the shared batch
                    // published while the owner continues with its local work.
                } else {
                    // Peers had their bounded opportunity. Reclaim any
                    // remaining items so the owner can make progress.
                    local.reclaim_stealable();
                    state.retry_steal = false;
                    state.steal_retry_rounds = 0;
                }
            } else {
                // Notification failed; preserve a retry and keep owner progress.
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
