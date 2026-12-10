use std::collections::HashSet;
use std::error::Error;
use std::sync::Arc;

use crate::machine::{
    MachineError, MachineId, MachineManager, MachineState, MachineWorkerBootstrap,
    MachineWorkerLease,
};
use crate::processor::{ProcessorPool, ProcessorState};
use crate::routine::{Routine, RoutineMetadata};
use crate::runtime::MachineProcessorManager;
use crate::stack::StackManager;

#[path = "tests/dispatch.rs"]
mod dispatch;

pub(super) fn new_routine(manager: &StackManager) -> Result<Routine, Box<dyn Error>> {
    Ok(Routine::new(manager, RoutineMetadata::new())?)
}

#[test]
fn workers_bind_distinct_processors_and_register_machine_identity_in_thread_tls()
-> Result<(), Box<dyn Error>> {
    let processors = Arc::new(ProcessorPool::new(3)?);
    let manager = MachineProcessorManager::start(Arc::clone(&processors))?;
    let snapshots = manager.machines()?;

    assert_eq!(snapshots.len(), 3);
    assert!(
        snapshots
            .iter()
            .all(|machine| machine.state == MachineState::Idle)
    );
    assert!(snapshots.iter().all(|machine| {
        machine.thread_id.is_some() && machine.tls_machine_id == Some(machine.id)
    }));
    let threads = snapshots
        .iter()
        .filter_map(|machine| machine.thread_id)
        .collect::<HashSet<_>>();
    assert_eq!(threads.len(), 3);

    for machine in &snapshots {
        let processor = processors
            .get(machine.processor_id)
            .ok_or_else(|| std::io::Error::other("assigned Processor missing"))?;
        assert_eq!(
            processor.state()?,
            ProcessorState::Owned {
                thread_id: machine
                    .thread_id
                    .ok_or_else(|| std::io::Error::other("worker thread id missing"))?
            }
        );
    }

    drop(manager);
    for processor in processors.iter() {
        assert_eq!(processor.state()?, ProcessorState::Unowned);
    }
    Ok(())
}

#[test]
fn shutdown_wakes_and_joins_every_worker() -> Result<(), Box<dyn Error>> {
    let processors = Arc::new(ProcessorPool::new(2)?);
    let mut manager = MachineProcessorManager::start(Arc::clone(&processors))?;
    manager.shutdown()?;
    manager.shutdown()?;

    assert!(
        manager
            .machines()?
            .iter()
            .all(|machine| machine.state == MachineState::Terminated)
    );
    for processor in processors.iter() {
        assert_eq!(processor.state()?, ProcessorState::Unowned);
    }
    Ok(())
}

#[test]
fn startup_failure_rolls_back_workers_and_preserves_existing_binding() -> Result<(), Box<dyn Error>>
{
    let processors = Arc::new(ProcessorPool::new(2)?);
    let mut pool_processors = processors.iter();
    let first = pool_processors
        .next()
        .ok_or_else(|| std::io::Error::other("first Processor missing"))?;
    let second = pool_processors
        .next()
        .ok_or_else(|| std::io::Error::other("second Processor missing"))?;
    let binding = second.bind_current()?;

    assert!(matches!(
        MachineProcessorManager::start(Arc::clone(&processors)),
        Err(MachineError::WorkerFailed { .. })
    ));
    assert_eq!(first.state()?, ProcessorState::Unowned);
    assert!(matches!(second.state()?, ProcessorState::Owned { .. }));
    drop(binding);
    assert_eq!(second.state()?, ProcessorState::Unowned);
    Ok(())
}

#[derive(Debug)]
struct NoopBootstrap;

struct NoopLease;

impl MachineWorkerLease for NoopLease {}

impl MachineWorkerBootstrap for NoopBootstrap {
    fn bind_current(
        &self,
        _machine_id: MachineId,
    ) -> Result<Box<dyn MachineWorkerLease + '_>, String> {
        Ok(Box::new(NoopLease))
    }
}

#[test]
fn machine_manager_runs_without_processor_domain() -> Result<(), Box<dyn Error>> {
    let mut machines = MachineManager::start(2, Arc::new(NoopBootstrap))?;
    assert_eq!(machines.machine_ids().count(), 2);
    assert_eq!(machines.machines()?.len(), 2);

    let stack_manager = StackManager::new(crate::stack::StackConfig::new(32 * 1024)?)?;
    let routine = new_routine(&stack_manager)?;
    let target = machines
        .machine_ids()
        .next()
        .ok_or(MachineError::EmptyWorkerSet)?;
    routine.publish()?;
    let permit = routine.try_start()?;
    machines
        .dispatch_claimed_to(target, routine.clone(), permit, || {})?
        .join()?;
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);

    machines.shutdown()?;
    assert!(
        machines
            .machines()?
            .iter()
            .all(|machine| machine.state == MachineState::Terminated)
    );
    Ok(())
}



#[test]
fn workers_steal_dispatches_from_a_loaded_peer_runqueue() -> Result<(), Box<dyn Error>> {
    const NESTED_TASKS: usize = 96;
    let manager = Arc::new(MachineManager::start(3, Arc::new(NoopBootstrap))?);
    let stacks = Arc::new(crate::stack::StackBackend::production(
        crate::stack::StackConfig::new(32 * 1024)?,
    )?);
    let nested_handles = Arc::new(std::sync::Mutex::new(Vec::with_capacity(NESTED_TASKS)));
    let nested_executed = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let outer = Routine::new_production(&stacks, RoutineMetadata::new())?;
    outer.publish()?;
    let outer_permit = outer.try_start()?;
    let worker_manager = std::panic::AssertUnwindSafe(Arc::clone(&manager));
    let worker_stacks = Arc::clone(&stacks);
    let worker_handles = Arc::clone(&nested_handles);
    let worker_executed = Arc::clone(&nested_executed);
    let outer_handle = manager.dispatch_claimed_to(
        MachineId::new(0),
        outer,
        outer_permit,
        move || {
            for _ in 0..NESTED_TASKS {
                let routine = Routine::new_production(&worker_stacks, RoutineMetadata::new())
                    .expect("nested routine construction");
                routine.publish().expect("nested routine publication");
                let permit = routine.try_start().expect("nested routine claim");
                let executed = Arc::clone(&worker_executed);
                let handle = worker_manager
                    .dispatch_claimed_to(
                        MachineId::new(0),
                        routine,
                        permit,
                        move || {
                            executed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        },
                    )
                    .expect("nested worker dispatch");
                worker_handles
                    .lock()
                    .expect("nested handle registry")
                    .push(handle);
            }
        },
    )?;

    outer_handle.join()?;
    let handles = {
        let mut handles = nested_handles
            .lock()
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        std::mem::take(&mut *handles)
    };
    assert_eq!(handles.len(), NESTED_TASKS);
    for handle in handles {
        handle.join()?;
    }

    let snapshots = manager.machines()?;
    let steal_attempts = snapshots
        .iter()
        .map(|snapshot| snapshot.steal_attempts)
        .sum::<u64>();
    let steals = snapshots
        .iter()
        .map(|snapshot| snapshot.steal_successes)
        .sum::<u64>();
    let local_pops = snapshots
        .iter()
        .map(|snapshot| snapshot.local_queue_pops)
        .sum::<u64>();
    let workers_served = snapshots
        .iter()
        .filter(|snapshot| snapshot.completed_dispatches > 0)
        .count();

    assert_eq!(
        nested_executed.load(std::sync::atomic::Ordering::Relaxed),
        NESTED_TASKS
    );
    assert!(workers_served >= 2, "uneven peer load must be shared by multiple workers");
    assert!(steal_attempts >= steals);
    assert!(
        steals > 0,
        "workers must execute tasks stolen from a peer runqueue"
    );
    assert!(local_pops > 0, "owner must pop tasks from its own runqueue");
    assert_eq!(
        snapshots
            .iter()
            .map(|snapshot| snapshot.completed_dispatches)
            .sum::<u64>(),
        (NESTED_TASKS + 1) as u64,
    );
    Ok(())
}
