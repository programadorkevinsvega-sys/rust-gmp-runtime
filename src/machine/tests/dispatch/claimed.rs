use std::error::Error;
use std::sync::Arc;

use crate::machine::{MachineError, MachineId, RoutineJoinHandle};
use crate::processor::ProcessorPool;
use crate::routine::{Routine, RoutineCompletion};
use crate::runtime::MachineProcessorManager;
use crate::stack::{StackConfig, StackBackend};

use super::super::new_routine;

pub(super) fn dispatch_claimed<F>(
    machines: &MachineProcessorManager,
    machine_id: MachineId,
    routine: Routine,
    entry: F,
) -> Result<RoutineJoinHandle, MachineError>
where
    F: FnOnce() + Send + std::panic::UnwindSafe + 'static,
{
    routine.publish()?;
    let permit = routine.try_start()?;
    machines.dispatch_claimed_to(machine_id, routine, permit, entry)
}

#[test]
fn scheduler_claimed_routine_is_transferred_without_machine_reclaiming_it()
-> Result<(), Box<dyn Error>> {
    let stack_manager = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let processors = Arc::new(ProcessorPool::new(1)?);
    let mut machines = MachineProcessorManager::start(processors)?;
    let routine = new_routine(&stack_manager)?;
    routine.publish()?;
    let permit = routine.try_start()?;
    let machine_id = machines
        .machine_ids()
        .next()
        .ok_or(MachineError::EmptyWorkerSet)?;
    let observed = routine.clone();

    machines
        .dispatch_claimed_to(machine_id, routine.clone(), permit, move || {
            assert_eq!(
                observed.state().ok(),
                Some(crate::routine::RoutineState::Running)
            );
        })?
        .join()?;

    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    assert_eq!(routine.completion()?, Some(RoutineCompletion::Completed));
    machines.shutdown()?;
    Ok(())
}

#[test]
fn claimed_dispatch_rejects_a_permit_for_another_routine() -> Result<(), Box<dyn Error>> {
    let stack_manager = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let processors = Arc::new(ProcessorPool::new(1)?);
    let machines = MachineProcessorManager::start(processors)?;
    let target = new_routine(&stack_manager)?;
    let other = new_routine(&stack_manager)?;
    target.publish()?;
    other.publish()?;
    let permit = other.try_start()?;
    let machine_id = machines
        .machine_ids()
        .next()
        .ok_or(MachineError::EmptyWorkerSet)?;

    assert!(matches!(
        machines.dispatch_claimed_to(machine_id, target.clone(), permit, || {}),
        Err(MachineError::Routine(
            crate::routine::RoutineError::ExecutionPermitMismatch
        ))
    ));
    assert_eq!(target.state()?, crate::routine::RoutineState::Runnable);
    assert_eq!(other.state()?, crate::routine::RoutineState::Dead);
    assert_eq!(other.completion()?, Some(RoutineCompletion::Abandoned));
    target.discard()?;
    Ok(())
}

#[test]
fn claimed_dispatch_to_unknown_machine_abandons_the_claimed_routine() -> Result<(), Box<dyn Error>>
{
    let stack_manager = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let processors = Arc::new(ProcessorPool::new(1)?);
    let machines = MachineProcessorManager::start(processors)?;
    let routine = new_routine(&stack_manager)?;
    routine.publish()?;
    let permit = routine.try_start()?;
    let unknown = crate::machine::MachineId::new(usize::MAX);

    assert!(matches!(
        machines.dispatch_claimed_to(unknown, routine.clone(), permit, || {}),
        Err(MachineError::UnknownMachine { machine_id }) if machine_id == unknown
    ));
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    assert_eq!(routine.completion()?, Some(RoutineCompletion::Abandoned));
    Ok(())
}

#[test]
fn claimed_dispatch_to_stopped_worker_abandons_the_claimed_routine() -> Result<(), Box<dyn Error>> {
    let stack_manager = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let processors = Arc::new(ProcessorPool::new(1)?);
    let mut machines = MachineProcessorManager::start(processors)?;
    let machine_id = machines
        .machine_ids()
        .next()
        .ok_or(MachineError::EmptyWorkerSet)?;
    machines.shutdown()?;

    let routine = new_routine(&stack_manager)?;
    routine.publish()?;
    let permit = routine.try_start()?;
    assert!(matches!(
        machines.dispatch_claimed_to(machine_id, routine.clone(), permit, || {}),
        Err(MachineError::WorkerChannelClosed { .. })
    ));
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    assert_eq!(routine.completion()?, Some(RoutineCompletion::Abandoned));
    Ok(())
}

#[test]
fn unknown_machine_target_abandons_claimed_routine() -> Result<(), Box<dyn Error>> {
    let stack_manager = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let processors = Arc::new(ProcessorPool::new(1)?);
    let machines = MachineProcessorManager::start(processors)?;
    let routine = new_routine(&stack_manager)?;
    let unknown = MachineId::new(usize::MAX);

    assert!(matches!(
        dispatch_claimed(&machines, unknown, routine.clone(), || {}),
        Err(MachineError::UnknownMachine { machine_id }) if machine_id == unknown
    ));
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    assert_eq!(routine.completion()?, Some(RoutineCompletion::Abandoned));
    Ok(())
}
