use crate::routine::{RoutineDispatchOutcome, RoutineRunError};
use std::cell::Cell;
use std::sync::Arc;

use crate::machine::ReusableReceiver;
use std::thread::{self, ThreadId};

use super::control::WorkerControl;
use super::dispatch::{DispatchTask, WorkerCommand};
use crate::machine::{MachineError, MachineId, MachineWorkerBootstrap, RoutineJoinError};

thread_local! {
    static CURRENT_MACHINE_ID: Cell<Option<MachineId>> = const { Cell::new(None) };
}

pub(super) fn run_worker(
    id: MachineId,
    bootstrap: Arc<dyn MachineWorkerBootstrap>,
    control: Arc<WorkerControl>,
    commands: ReusableReceiver<WorkerCommand>,
) -> Result<(), MachineError> {
    let result = worker_loop(id, bootstrap.as_ref(), &control, commands);
    if let Err(error) = &result {
        control.mark_failed(error.to_string())?;
    }
    result
}

fn worker_loop(
    id: MachineId,
    bootstrap: &dyn MachineWorkerBootstrap,
    control: &WorkerControl,
    commands: ReusableReceiver<WorkerCommand>,
) -> Result<(), MachineError> {
    register_current_machine(id)?;
    // The lease is acquired and dropped on this native thread. It is not
    // Send, so a thread-bound resource cannot escape to another worker.
    let binding = match bootstrap.bind_current(id) {
        Ok(binding) => binding,
        Err(message) => {
            control.mark_failed(format!("worker bootstrap failed: {message}"))?;
            return Ok(());
        }
    };
    let thread_id = thread::current().id();
    let machine_tls_id = current_machine_id();
    control.mark_idle(thread_id, machine_tls_id)?;
    // Default to no spinning until a benchmark explicitly opts in. The value
    // is read once per worker, never on the hot receive path.
    let spin_iterations = std::env::var("RUST_GMP_WORKER_SPIN_ITERATIONS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    while let Ok(command) = commands.recv_with_spin(spin_iterations) {
        match command {
            WorkerCommand::Run(task) => {
                execute_task(task, id, control, thread_id, machine_tls_id)?;
            }
            WorkerCommand::Stop => break,
        }
    }
    let receive_metrics = commands.metrics_snapshot();
    eprintln!(
        "worker_receive_metrics machine={} spin_iterations_configured={} spin_attempts={} spin_hits={} park_calls={} park_wait_ns={} wake_notifications={}",
        id.index(),
        spin_iterations,
        receive_metrics.spin_attempts,
        receive_metrics.spin_hits,
        receive_metrics.park_calls,
        receive_metrics.park_wait_ns,
        receive_metrics.wake_notifications,
    );
    drop(binding);
    control.mark_terminated()?;
    Ok(())
}

fn execute_task(
    mut task: DispatchTask,
    machine_id: MachineId,
    control: &WorkerControl,
    thread_id: ThreadId,
    tls_machine_id: Option<MachineId>,
) -> Result<(), MachineError> {
    #[cfg(feature = "allocation-instrumentation")]
    let _dispatch_stage = crate::metrics::allocation_instrumentation::enter_worker_stage(
        machine_id.index(),
        crate::metrics::allocation_instrumentation::AllocationStage::WorkerDispatch,
    );
    let execution = execute_routine(&mut task, machine_id, control);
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

fn register_current_machine(id: MachineId) -> Result<(), MachineError> {
    CURRENT_MACHINE_ID.with(|current| match current.get() {
        Some(previous) => Err(MachineError::WorkerFailed {
            machine_id: id,
            message: format!(
                "worker thread already registered as Machine {}",
                previous.index()
            ),
        }),
        None => {
            current.set(Some(id));
            Ok(())
        }
    })
}

fn current_machine_id() -> Option<MachineId> {
    CURRENT_MACHINE_ID.with(Cell::get)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::DispatchEvent;
    use crate::machine::worker::control::WorkerControl;
    use crate::routine::{ExecutionPermit, Routine, RoutineMetadata, RoutineState};
    use crate::stack::{StackConfig, StackManager};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn worker_returns_a_yielded_continuation_without_completing_it()
    -> Result<(), Box<dyn std::error::Error>> {
        let stacks = StackManager::new(StackConfig::new(64 * 1024)?)?;
        let routine = Routine::new(&stacks, RoutineMetadata::new())?;
        routine.publish()?;
        let permit = routine.try_start()?;
        let executions = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&executions);
        let (task, join) =
            DispatchTask::new(MachineId::new(0), routine.clone(), permit, move || {
                observed.fetch_add(1, Ordering::SeqCst);
                ExecutionPermit::yield_current().expect("cooperative yield");
                observed.fetch_add(1, Ordering::SeqCst);
            });
        let control = WorkerControl::new(MachineId::new(0));
        execute_task(
            task,
            MachineId::new(0),
            &control,
            thread::current().id(),
            Some(MachineId::new(0)),
        )?;
        match join.recv_event()? {
            DispatchEvent::Yielded(suspended, _sender) => assert_eq!(suspended.id(), routine.id()),
            DispatchEvent::Waiting(_, _) => return Err("yield was reported as waiting".into()),
            DispatchEvent::Completed(_) => {
                return Err("yield was reported as terminal completion".into());
            }
        }
        assert_eq!(executions.load(Ordering::SeqCst), 1);
        assert_eq!(routine.state()?, RoutineState::Runnable);
        Ok(())
    }
}
