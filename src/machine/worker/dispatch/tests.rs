use std::error::Error;

use crate::machine::{MachineId, RoutineJoinError, RoutineJoinHandle, bounded_channel};
use crate::queue::{WorkEntry, WorkItem};
use crate::routine::{Routine, RoutineCompletion, RoutineMetadata, RoutineState};
use crate::stack::{StackConfig, StackManager};

#[test]
fn dropping_a_queued_task_discards_it_and_resolves_its_join_handle() -> Result<(), Box<dyn Error>> {
    let stack_manager = StackManager::new(StackConfig::new(8 * 1024)?)?;
    let routine = Routine::new(&stack_manager, RoutineMetadata::new())?;
    routine.publish()?;
    let permit = routine.try_start()?;
    let machine_id = MachineId::new(3);
    let routine_id = routine.id();
    let (sender, receiver) = bounded_channel(1);
    let task = WorkItem::for_machine_dispatch(
        machine_id,
        routine.clone(),
        Some(Box::new(|| {}) as WorkEntry),
        permit,
        sender,
    );
    let handle = RoutineJoinHandle::new(machine_id, routine_id, receiver);

    drop(task);

    assert!(matches!(
        handle.join(),
        Err(RoutineJoinError::WorkerFailed { .. })
    ));
    assert_eq!(routine.state()?, RoutineState::Dead);
    assert_eq!(routine.completion()?, Some(RoutineCompletion::Abandoned));
    Ok(())
}
