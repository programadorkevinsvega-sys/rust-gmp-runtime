use super::*;
use crate::machine::worker::control::WorkerControl;
use crate::machine::worker::{
    MachineWorkerWorkSource, WorkerInjector, WorkerQueueSource, WorkerRunQueue,
};
use crate::machine::{DispatchEvent, MachineId, RoutineJoinHandle, bounded_channel};
use crate::queue::{WorkEntry, WorkItem};
use crate::routine::{ExecutionPermit, Routine, RoutineMetadata, RoutineState};
use crate::stack::{StackBackend, StackConfig};
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, PoisonError};
use std::thread;

#[path = "tests/owner_progress.rs"]
mod owner_progress;
#[path = "tests/runqueue.rs"]
mod runqueue;
#[path = "tests/runqueue_capacity_stealing.rs"]
mod runqueue_capacity_stealing;
#[path = "tests/selection.rs"]
mod selection_tests;

struct TestWorkSource {
    items: Mutex<VecDeque<WorkItem>>,
    requested_by: Mutex<Vec<MachineId>>,
    completed: Mutex<Vec<(MachineId, crate::routine::RoutineId)>>,
    failures: Mutex<Vec<(MachineId, String)>>,
    work_checks: Mutex<Vec<MachineId>>,
}

impl MachineWorkerWorkSource for TestWorkSource {
    fn prepare_selection(
        &self,
        _machine_id: MachineId,
    ) -> Result<(), crate::machine::MachineError> {
        Ok(())
    }

    fn fill_runqueue(
        &self,
        machine_id: MachineId,
        _source: WorkerQueueSource,
        output: &mut VecDeque<WorkItem>,
        limit: usize,
    ) -> Result<usize, crate::machine::MachineError> {
        let mut requested_by = self
            .requested_by
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        requested_by.push(machine_id);
        drop(requested_by);
        let mut items = self.items.lock().unwrap_or_else(PoisonError::into_inner);
        let mut moved = 0;
        while moved < limit {
            match items.pop_front() {
                Some(item) => {
                    output.push_back(item);
                    moved += 1;
                }
                None => break,
            }
        }
        Ok(moved)
    }

    fn dispatch_completed(
        &self,
        machine_id: MachineId,
        routine_id: crate::routine::RoutineId,
    ) -> Result<(), crate::machine::MachineError> {
        self.completed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((machine_id, routine_id));
        Ok(())
    }

    fn record_failure(
        &self,
        machine_id: MachineId,
        message: String,
    ) -> Result<(), crate::machine::MachineError> {
        self.failures
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((machine_id, message));
        Ok(())
    }

    fn has_work(&self, machine_id: MachineId) -> Result<bool, crate::machine::MachineError> {
        self.work_checks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(machine_id);
        Ok(!self
            .items
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty())
    }
}

#[test]
fn worker_returns_a_yielded_continuation_without_completing_it()
-> Result<(), Box<dyn std::error::Error>> {
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let routine = Routine::new_production(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let permit = routine.try_start()?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let yield_failure = Arc::new(Mutex::new(None));
    let observed_yield_failure = Arc::clone(&yield_failure);
    let (task, join) = machine_work_item(
        MachineId::new(0),
        routine.clone(),
        permit,
        Some(Box::new(move || {
            observed.fetch_add(1, Ordering::SeqCst);
            if let Err(error) = ExecutionPermit::yield_current() {
                let mut failure = match observed_yield_failure.lock() {
                    Ok(failure) => failure,
                    Err(error) => error.into_inner(),
                };
                *failure = Some(error.to_string());
            }
            observed.fetch_add(1, Ordering::SeqCst);
        }) as WorkEntry),
    );
    let control = WorkerControl::new(MachineId::new(0));
    lifecycle::execute_task(
        task,
        MachineId::new(0),
        &control,
        thread::current().id(),
        Some(MachineId::new(0)),
    )?;
    let yield_failure = yield_failure
        .lock()
        .map_err(|error| io::Error::other(error.to_string()))?
        .take();
    if let Some(error) = yield_failure {
        return Err(io::Error::other(format!("cooperative yield failed: {error}")).into());
    }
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

fn machine_work_item(
    machine_id: MachineId,
    routine: Routine,
    permit: ExecutionPermit,
    entry: Option<WorkEntry>,
) -> (WorkItem, RoutineJoinHandle) {
    let routine_id = routine.id();
    let (sender, receiver) = bounded_channel(1);
    (
        WorkItem::for_machine_dispatch(machine_id, routine, entry, permit, sender),
        RoutineJoinHandle::new(machine_id, routine_id, receiver),
    )
}
