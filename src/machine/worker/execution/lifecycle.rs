use crate::routine::{RoutineDispatchOutcome, RoutineRunError};

use super::super::control::WorkerControl;
use super::super::dispatch::DispatchTask;
use crate::machine::{MachineError, MachineId, RoutineJoinError};
use crate::queue::WorkItem;

pub(in crate::machine) fn execute_task(
    item: WorkItem,
    machine_id: MachineId,
    control: &WorkerControl,
    thread_id: std::thread::ThreadId,
    tls_machine_id: Option<MachineId>,
) -> Result<(), MachineError> {
    let mut task = DispatchTask::from_work_item(machine_id, item)?;
    if task.origin_machine_id() != machine_id {
        control.record_migration(task.origin_machine_id());
    }
    #[cfg(feature = "allocation-instrumentation")]
    let _dispatch_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
        machine_id.index(),
        crate::metrics::allocation_instrumentation::AllocationStage::WorkerDispatch,
    );
    let execution_started = std::time::Instant::now();
    let execution = execute_routine(&mut task, machine_id, control);
    let execution_time_ns = execution_started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    control.record_execution_time(execution_time_ns);
    control.mark_idle(thread_id, tls_machine_id)?;
    #[cfg(feature = "allocation-instrumentation")]
    let _outcome_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
        machine_id.index(),
        crate::metrics::allocation_instrumentation::AllocationStage::OutcomePublication,
    );
    match execution {
        Ok(Ok(RoutineDispatchOutcome::Completed)) => task.complete(Ok(())),
        Ok(Ok(RoutineDispatchOutcome::Yielded)) => task.yielded(),
        Ok(Ok(RoutineDispatchOutcome::Waiting)) => task.waiting(),
        Ok(Err(error)) => task.complete(Err(RoutineJoinError::Execution(error))),
        Err(error) => {
            task.fail(machine_id, error.to_string());
            return Err(error);
        }
    }
    Ok(())
}

fn execute_routine(
    task: &mut DispatchTask,
    machine_id: MachineId,
    control: &WorkerControl,
) -> Result<Result<RoutineDispatchOutcome, RoutineRunError>, MachineError> {
    let routine = task.routine().clone();
    let permit = task
        .take_permit()
        .ok_or_else(|| MachineError::WorkerFailed {
            machine_id,
            message: format!(
                "dispatch for routine {} arrived without an execution permit",
                routine.id().get()
            ),
        })?;
    control.mark_running(routine.id())?;
    let entry = task.take_entry();
    #[cfg(feature = "allocation-instrumentation")]
    let _execution_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
        machine_id.index(),
        if entry.is_some() {
            crate::metrics::allocation_instrumentation::AllocationStage::RoutineStart
        } else {
            crate::metrics::allocation_instrumentation::AllocationStage::RoutineResume
        },
    );
    match routine.run_once_with_permit(entry, permit) {
        Ok(outcome) => Ok(Ok(outcome)),
        Err(error) => Ok(Err(error)),
    }
}
