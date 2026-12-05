use std::cell::Cell;
use std::sync::Arc;
use std::thread::{self, ThreadId};

use crate::routine::{RoutineDispatchOutcome, RoutineRunError};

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
    commands: std::sync::mpsc::Receiver<WorkerCommand>,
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
    commands: std::sync::mpsc::Receiver<WorkerCommand>,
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
    for command in commands {
        match command {
            WorkerCommand::Run(task) => {
                execute_task(task, id, control, thread_id, machine_tls_id)?;
            }
            WorkerCommand::Stop => break,
        }
    }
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
    let execution = execute_routine(&mut task, machine_id, control);
    control.mark_idle(thread_id, tls_machine_id)?;
    match execution {
        Ok(Ok(())) => task.complete(Ok(())),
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
) -> Result<Result<(), RoutineRunError>, MachineError> {
    let routine = task.routine.clone();
    let mut permit = task
        .take_permit()
        .ok_or_else(|| MachineError::WorkerFailed {
            machine_id,
            message: format!(
                "dispatch for routine {} arrived without an execution permit",
                routine.id().get()
            ),
        })?;
    control.mark_running(routine.id())?;
    let mut entry = task.take_entry();
    loop {
        match routine.run_once_with_permit(entry.take(), permit) {
            Ok(RoutineDispatchOutcome::Completed) => return Ok(Ok(())),
            Ok(RoutineDispatchOutcome::Yielded) => {
                // The stack and consumed FnOnce live in Routine's pinned context.
                // Each resume must acquire a new exclusive execution capability.
                permit = routine.try_start().map_err(|error| MachineError::WorkerFailed {
                    machine_id,
                    message: format!("routine {} could not reacquire permit after yield: {error}", routine.id().get()),
                })?;
            }
            Err(error) => return Ok(Err(error)),
        }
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
