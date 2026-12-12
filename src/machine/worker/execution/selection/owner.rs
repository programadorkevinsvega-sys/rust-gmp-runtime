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
            if notified && (idle_peer || prefer_peer_steal) {
                // A wake notification is only an opportunity, not proof that a
                // peer claimed the batch. Keep the owner runnable for a bounded
                // number of rounds so a missed scheduling opportunity cannot
                // strand the batch forever.
                let retry_limit = wake_signals
                    .len()
                    .saturating_sub(1)
                    .max(1)
                    .saturating_mul(super::STEAL_RETRY_ROUNDS_PER_WORKER);
                if state.steal_retry_rounds < retry_limit {
                    state.retry_steal = true;
                    state.steal_retry_rounds += 1;
                    control.record_runqueue_depth(local.depth());
                    return Ok(None);
                }
                // Peers had their bounded opportunity. Reclaim any remaining
                // items and let the owner make progress rather than parking.
                local.reclaim_stealable();
                state.retry_steal = false;
                state.steal_retry_rounds = 0;
            } else if notified {
                // Peers are currently executing user work. Do not wait for them:
                // retain owner progress and offer the next batch on a later turn.
                local.reclaim_stealable();
                state.retry_steal = false;
                state.steal_retry_rounds = 0;
            } else {
                // Notification failed; preserve a retry so the worker loop can
                // schedule another selection attempt.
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
