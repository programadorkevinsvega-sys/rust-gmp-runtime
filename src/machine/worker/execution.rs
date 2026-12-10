use crate::routine::{RoutineDispatchOutcome, RoutineRunError};
use crossbeam_deque::{Injector, Steal, Stealer, Worker as LocalDeque};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::machine::ReusableReceiver;

use super::control::WorkerControl;
use super::dispatch::{DispatchTask, WorkerCommand, WorkerWakeSignal};
use crate::machine::{MachineError, MachineId, MachineWorkerBootstrap, RoutineJoinError};

thread_local! {
    static CURRENT_MACHINE_ID: Cell<Option<MachineId>> = const { Cell::new(None) };
}

const DISPATCH_QUANTUM: usize = 64;

#[allow(clippy::too_many_arguments)]
pub(super) fn run_worker(
    id: MachineId,
    bootstrap: Arc<dyn MachineWorkerBootstrap>,
    control: Arc<WorkerControl>,
    commands: ReusableReceiver<WorkerCommand>,
    mut local: LocalDeque<DispatchTask>,
    injector: Arc<Injector<DispatchTask>>,
    stealers: Vec<Stealer<DispatchTask>>,
    wake_pending: Arc<AtomicBool>,
    self_wake: crate::machine::ReusableSender<WorkerCommand>,
    wake_signals: Arc<Vec<WorkerWakeSignal>>,
) -> Result<(), MachineError> {
    let result = worker_loop(
        id,
        bootstrap.as_ref(),
        &control,
        commands,
        &mut local,
        &injector,
        &stealers,
        &wake_pending,
        &self_wake,
        &wake_signals,
    );
    if let Err(error) = &result {
        control.mark_failed(error.to_string())?;
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn worker_loop(
    id: MachineId,
    bootstrap: &dyn MachineWorkerBootstrap,
    control: &WorkerControl,
    commands: ReusableReceiver<WorkerCommand>,
    local: &mut LocalDeque<DispatchTask>,
    injector: &Injector<DispatchTask>,
    stealers: &[Stealer<DispatchTask>],
    wake_pending: &AtomicBool,
    self_wake: &crate::machine::ReusableSender<WorkerCommand>,
    wake_signals: &[WorkerWakeSignal],
) -> Result<(), MachineError> {
    register_current_machine(id)?;
    let binding = match bootstrap.bind_current(id) {
        Ok(binding) => binding,
        Err(message) => {
            control.mark_failed(format!("worker bootstrap failed: {message}"))?;
            return Ok(());
        }
    };
    let thread_id = std::thread::current().id();
    let machine_tls_id = current_machine_id();
    control.mark_idle(thread_id, machine_tls_id)?;
    let spin_iterations = std::env::var("RUST_GMP_WORKER_SPIN_ITERATIONS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let mut steal_cursor = (id.index() + 1) % stealers.len().max(1);

    while let Ok(command) = commands.recv_with_spin(spin_iterations) {
        match command {
            WorkerCommand::Wake => {
                wake_pending.store(false, Ordering::Release);
                let mut dispatched = 0usize;
                while dispatched < DISPATCH_QUANTUM {
                    let Some(task) = take_next_task(
                        id,
                        local,
                        injector,
                        stealers,
                        &mut steal_cursor,
                        control,
                        wake_signals,
                    ) else {
                        break;
                    };
                    execute_task(task, id, control, thread_id, machine_tls_id)?;
                    dispatched += 1;
                }
                if dispatched == DISPATCH_QUANTUM && !local.is_empty() {
                    notify_peer_stealers(id, wake_signals);
                }
                if dispatched == DISPATCH_QUANTUM
                    && (!local.is_empty() || !injector.is_empty())
                    && !wake_pending.swap(true, Ordering::AcqRel)
                    && self_wake.send(WorkerCommand::Wake).is_err()
                {
                    wake_pending.store(false, Ordering::Release);
                }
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

fn take_next_task(
    id: MachineId,
    local: &mut LocalDeque<DispatchTask>,
    injector: &Injector<DispatchTask>,
    stealers: &[Stealer<DispatchTask>],
    steal_cursor: &mut usize,
    control: &WorkerControl,
    wake_signals: &[WorkerWakeSignal],
) -> Option<DispatchTask> {
    if let Some(task) = local.pop() {
        control.record_local_pop();
        return Some(task);
    }
    match injector.steal_batch_and_pop(local) {
        Steal::Success(task) => {
            control.record_injector_batch();
            notify_peer_stealers(id, wake_signals);
            return Some(task);
        }
        Steal::Retry | Steal::Empty => {}
    }
    if let Some(task) = local.pop() {
        control.record_local_pop();
        return Some(task);
    }
    let count = stealers.len();
    for offset in 0..count {
        let victim = (*steal_cursor + offset) % count;
        if victim == id.index() {
            continue;
        }
        for _ in 0..3 {
            control.record_steal_attempt();
            match stealers[victim].steal_batch_and_pop(local) {
                Steal::Success(task) => {
                    control.record_steal_success();
                    *steal_cursor = (victim + 1) % count;
                    return Some(task);
                }
                Steal::Retry => continue,
                Steal::Empty => break,
            }
        }
    }
    *steal_cursor = (*steal_cursor + 1) % count;
    None
}

fn notify_peer_stealers(id: MachineId, signals: &[WorkerWakeSignal]) {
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

fn execute_task(
    mut task: DispatchTask,
    machine_id: MachineId,
    control: &WorkerControl,
    thread_id: std::thread::ThreadId,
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
#[path = "execution/tests.rs"]
mod tests;
