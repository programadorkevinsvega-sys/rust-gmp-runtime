use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::machine::ReusableReceiver;

use super::control::WorkerControl;
use super::dispatch::{DispatchTask, WorkerCommand, WorkerWakeSignal};
use super::runqueue::WorkerInjector;
use crate::machine::{MachineError, MachineId, MachineWorkerBootstrap};

#[path = "execution/lifecycle.rs"]
mod lifecycle;
#[path = "execution/selection.rs"]
mod selection;

thread_local! {
    static CURRENT_MACHINE_ID: Cell<Option<MachineId>> = const { Cell::new(None) };
}

const DISPATCH_QUANTUM: usize = 1;

pub(super) struct WorkerRunContext {
    pub(super) commands: ReusableReceiver<WorkerCommand>,
    pub(super) local: super::runqueue::WorkerRunQueue,
    pub(super) injector: WorkerInjector,
    pub(super) stealers: Vec<Arc<Mutex<VecDeque<DispatchTask>>>>,
    pub(super) wake_pending: Arc<AtomicBool>,
    pub(super) self_wake: crate::machine::ReusableSender<WorkerCommand>,
    pub(super) wake_signals: Arc<Vec<WorkerWakeSignal>>,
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
    let mut steal_cursor = (id.index() + 1) % context.stealers.len().max(1);

    while let Ok(command) = context.commands.recv_with_spin(spin_iterations) {
        match command {
            WorkerCommand::Wake => {
                context.wake_pending.store(false, Ordering::Release);
                let mut dispatched = 0usize;
                while dispatched < DISPATCH_QUANTUM {
                    let Some(task) = selection::take_next_task(
                        id,
                        &mut context.local,
                        &context.injector,
                        &context.stealers,
                        &mut steal_cursor,
                        control,
                        &context.wake_signals,
                    ) else {
                        break;
                    };
                    lifecycle::execute_task(task, id, control, thread_id, machine_tls_id)?;
                    dispatched += 1;
                }
                if dispatched == DISPATCH_QUANTUM && !context.local.is_owner_empty() {
                    selection::notify_peer_stealers(id, &context.wake_signals);
                }
                if dispatched == DISPATCH_QUANTUM
                    && (!context.local.is_owner_empty() || !context.injector.is_empty())
                    && !context.wake_pending.swap(true, Ordering::AcqRel)
                    && context.self_wake.send(WorkerCommand::Wake).is_err()
                {
                    context.wake_pending.store(false, Ordering::Release);
                }
            }
            WorkerCommand::Stop => {
                loop {
                    let Some(task) = selection::take_next_task(
                        id,
                        &mut context.local,
                        &context.injector,
                        &context.stealers,
                        &mut steal_cursor,
                        control,
                        &context.wake_signals,
                    ) else {
                        break;
                    };
                    lifecycle::execute_task(task, id, control, thread_id, machine_tls_id)?;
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
