use crate::machine::worker::MachineWorkerWorkSource;
use crate::machine::{MachineError, MachineId};
use crate::queue::WorkItem;

/// Claims a Scheduler-admitted WorkItem only after this worker has removed it
/// from its owner deque or stolen it from a peer. Scheduler then performs only
/// completion-channel bookkeeping; it never obtains the ExecutionPermit.
pub(super) fn prepare_selected_task(
    machine_id: MachineId,
    source: Option<&dyn MachineWorkerWorkSource>,
    item: WorkItem,
) -> Result<Option<WorkItem>, MachineError> {
    if item.is_machine_dispatch() {
        return Ok(Some(item));
    }
    let Some(source) = source else {
        return Err(MachineError::WorkerFailed {
            machine_id,
            message: "unclaimed WorkItem reached a worker without a scheduler work source".into(),
        });
    };
    let origin_machine_id = item.dispatch_origin_machine().unwrap_or(machine_id);
    let (routine, entry, completion) = match item.into_dispatch_parts() {
        Ok(parts) => parts,
        Err(item) => {
            let routine_id = item.routine_id();
            drop(item);
            source.record_failure(
                machine_id,
                format!(
                    "worker received malformed WorkItem for routine {}",
                    routine_id.get()
                ),
            )?;
            source.dispatch_completed(machine_id, routine_id)?;
            return Ok(None);
        }
    };
    let routine_id = routine.id();
    let is_continuation = entry.is_none();
    let permit = match routine.try_start() {
        Ok(permit) => permit,
        Err(error) => {
            source.dispatch_claim_failed(
                machine_id,
                routine_id,
                is_continuation,
                completion,
                format!(
                    "routine {} could not be claimed by worker: {error}",
                    routine_id.get()
                ),
            )?;
            return Ok(None);
        }
    };
    source.prepare_dispatch(
        machine_id,
        routine,
        entry,
        completion,
        permit,
        origin_machine_id,
    )
}
