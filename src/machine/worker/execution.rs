use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::machine::ReusableReceiver;
use crate::queue::WorkItem;

use super::WorkerInjector;
use super::control::WorkerControl;
use super::dispatch::{WorkerCommand, WorkerWakeSignal};
use super::runqueue::StealableQueue;
use crate::machine::worker::MachineWorkerWorkSource;
use crate::machine::{MachineError, MachineId, MachineWorkerBootstrap};

#[path = "execution/lifecycle.rs"]
mod lifecycle;
#[path = "execution/selection.rs"]
mod selection;
#[path = "execution/wake.rs"]
mod wake;

thread_local! {
    static CURRENT_MACHINE_ID: Cell<Option<MachineId>> = const { Cell::new(None) };
}

const DISPATCH_QUANTUM: usize = 1;

pub(super) struct WorkerRunContext {
    pub(super) commands: ReusableReceiver<WorkerCommand>,
    pub(super) local: super::runqueue::WorkerRunQueue,
    pub(super) injector: WorkerInjector,
    pub(super) stealers: Vec<Arc<StealableQueue>>,
    pub(super) wake_pending: Arc<AtomicBool>,
    pub(super) self_wake: crate::machine::ReusableSender<WorkerCommand>,
    pub(super) wake_signals: Arc<Vec<WorkerWakeSignal>>,
    pub(super) work_source: Option<Arc<dyn MachineWorkerWorkSource>>,
}

pub(super) fn run_worker(
    id: MachineId,
    bootstrap: Arc<dyn MachineWorkerBootstrap>,
    control: Arc<WorkerControl>,
    mut context: WorkerRunContext,
) -> Result<(), MachineError> {
    let result = worker_loop(id, bootstrap.as_ref(), &control, &mut context);
    if let Err(error) = &result {
        control.mark_failed(error.to_string())?;
    }
    result
}

fn worker_loop(
    id: MachineId,
    bootstrap: &dyn MachineWorkerBootstrap,
    control: &WorkerControl,
    context: &mut WorkerRunContext,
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
    let mut selection_state = selection::WorkerSelectionState::new(id, context.stealers.len());

    while let Ok(command) = context.commands.recv_with_spin(spin_iterations) {
        match command {
            WorkerCommand::Wake => {
                selection_state.set_stopping(false);
                context.wake_pending.store(false, Ordering::Release);
                let mut dispatched = 0usize;
                while dispatched < DISPATCH_QUANTUM {
                    let Some(task) = selection::take_next_task(
                        &mut selection_state,
                        &mut context.local,
                        &context.injector,
                        context.work_source.as_deref(),
                        &context.stealers,
                        control,
                        &context.wake_signals,
                    )?
                    else {
                        break;
                    };
                    let Some(task) =
                        prepare_selected_task(id, context.work_source.as_deref(), task)?
                    else {
                        dispatched += 1;
                        continue;
                    };
                    let routine_id = task.routine_id();
                    let execution =
                        lifecycle::execute_task(task, id, control, thread_id, machine_tls_id);
                    if let Err(error) = execution {
                        if let Some(source) = context.work_source.as_ref() {
                            source.record_failure(id, error.to_string())?;
                        }
                    }
                    let completion = match context.work_source.as_ref() {
                        Some(source) => source.dispatch_completed(id, routine_id),
                        None => Ok(()),
                    };
                    completion?;
                    dispatched += 1;
                }
                let source_has_work = match context.work_source.as_ref() {
                    Some(source) => source.has_work(id)?,
                    None => false,
                };
                if source_has_work {
                    selection::notify_peer_stealers(&mut selection_state, &context.wake_signals)?;
                }
                // When shared admission work remains, peer workers have already
                // received wake notifications above. Do not immediately wake the
                // current owner as well: that lets a fast producer repeatedly
                // reclaim its own continuations before peers get scheduled.
                let work_pending = (!context.local.is_owner_empty()
                    && context.local.is_stealable_empty())
                    || !context.injector.is_empty()
                    || (source_has_work && context.wake_signals.len() <= 1)
                    || selection_state.retry_steal;
                wake::schedule_self_wake(id, context, control, work_pending)?;
            }
            WorkerCommand::Stop => {
                selection_state.set_stopping(true);
                loop {
                    let Some(task) = selection::take_next_task(
                        &mut selection_state,
                        &mut context.local,
                        &context.injector,
                        context.work_source.as_deref(),
                        &context.stealers,
                        control,
                        &context.wake_signals,
                    )?
                    else {
                        break;
                    };
                    let Some(task) =
                        prepare_selected_task(id, context.work_source.as_deref(), task)?
                    else {
                        continue;
                    };
                    let routine_id = task.routine_id();
                    let execution =
                        lifecycle::execute_task(task, id, control, thread_id, machine_tls_id);
                    if let Err(error) = execution {
                        if let Some(source) = context.work_source.as_ref() {
                            source.record_failure(id, error.to_string())?;
                        }
                    }
                    let completion = match context.work_source.as_ref() {
                        Some(source) => source.dispatch_completed(id, routine_id),
                        None => Ok(()),
                    };
                    completion?;
                }
                break;
            }
        }
    }

    let receive_metrics = context.commands.metrics_snapshot();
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


/// Claims a Scheduler-admitted WorkItem only after this worker has removed it
/// from its owner deque or stolen it from a peer. Scheduler then performs only
/// completion-channel bookkeeping; it never obtains the ExecutionPermit.
fn prepare_selected_task(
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
                format!("worker received malformed WorkItem for routine {}", routine_id.get()),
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
                format!("routine {} could not be claimed by worker: {error}", routine_id.get()),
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
