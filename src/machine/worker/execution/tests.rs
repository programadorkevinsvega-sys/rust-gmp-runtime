use super::*;
use crate::machine::DispatchEvent;
use crate::machine::worker::control::WorkerControl;
use crate::machine::worker::{WorkerInjector, WorkerRunQueue};
use crate::routine::{ExecutionPermit, Routine, RoutineMetadata, RoutineState};
use crate::stack::{StackConfig, StackManager};
use std::io;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

#[test]
fn worker_runqueue_owner_pop_and_peer_steal_once() -> Result<(), Box<dyn std::error::Error>> {
    let stacks = StackManager::new(StackConfig::new(64 * 1024)?)?;
    let routine = Routine::new(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let permit = routine.try_start()?;
    let (task, _join) = DispatchTask::new(MachineId::new(0), routine.clone(), permit, || {});

    let mut owner = WorkerRunQueue::new();
    owner.push_owner(task);
    assert!(owner.pop_owner().is_some());
    assert!(owner.pop_owner().is_none());

    let routine = Routine::new(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let permit = routine.try_start()?;
    let (task, _join) = DispatchTask::new(MachineId::new(1), routine.clone(), permit, || {});
    let mut peer = WorkerRunQueue::new();
    peer.push_owner(task);
    let mut peer_cursor = 0;
    let stolen = selection::take_next_task(
        MachineId::new(1),
        &mut owner,
        &WorkerInjector::new(),
        &[],
        &mut peer_cursor,
        &WorkerControl::new(MachineId::new(1)),
        &[],
    );
    assert!(stolen.is_none());
    drop(peer);
    Ok(())
}

#[test]
fn worker_selection_steals_one_task_from_a_peer_runqueue() -> Result<(), Box<dyn std::error::Error>>
{
    let stacks = StackManager::new(StackConfig::new(64 * 1024)?)?;
    let routine = Routine::new(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let permit = routine.try_start()?;
    let (task, join) = DispatchTask::new(MachineId::new(0), routine.clone(), permit, || {});
    let mut peer = WorkerRunQueue::new();
    peer.push_owner(task);
    peer.offer_stealable();
    let stealers = vec![peer.stealer(), peer.stealer()];
    let mut peer_cursor = 0;
    let control = WorkerControl::new(MachineId::new(1));
    let mut local = WorkerRunQueue::new();
    let stolen = selection::take_next_task(
        MachineId::new(1),
        &mut local,
        &WorkerInjector::new(),
        &stealers,
        &mut peer_cursor,
        &control,
        &[],
    );
    assert!(stolen.is_some());
    assert_eq!(control.snapshot()?.steal_attempts, 1);
    assert_eq!(control.snapshot()?.steal_successes, 1);
    if let Some(task) = stolen {
        lifecycle::execute_task(
            task,
            MachineId::new(1),
            &control,
            thread::current().id(),
            Some(MachineId::new(1)),
        )?;
    }
    join.join()?;
    Ok(())
}

#[test]
fn worker_returns_a_yielded_continuation_without_completing_it()
-> Result<(), Box<dyn std::error::Error>> {
    let stacks = StackManager::new(StackConfig::new(64 * 1024)?)?;
    let routine = Routine::new(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let permit = routine.try_start()?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let yield_failure = Arc::new(Mutex::new(None));
    let observed_yield_failure = Arc::clone(&yield_failure);
    let (task, join) = DispatchTask::new(MachineId::new(0), routine.clone(), permit, move || {
        observed.fetch_add(1, Ordering::SeqCst);
        if let Err(error) = ExecutionPermit::yield_current() {
            let mut failure = match observed_yield_failure.lock() {
                Ok(failure) => failure,
                Err(error) => error.into_inner(),
            };
            *failure = Some(error.to_string());
        }
        observed.fetch_add(1, Ordering::SeqCst);
    });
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
