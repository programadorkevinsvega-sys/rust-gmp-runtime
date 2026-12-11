use super::*;

#[test]
fn worker_selection_steals_one_task_from_a_peer_runqueue() -> Result<(), Box<dyn std::error::Error>>
{
    let stacks = StackManager::new(StackConfig::new(64 * 1024)?)?;
    let routine = Routine::new(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let permit = routine.try_start()?;
    let unrelated = Routine::new(&stacks, RoutineMetadata::new())?;
    unrelated.publish()?;
    let mut peer = WorkerRunQueue::new();
    peer.push_owner(WorkItem::without_payload(unrelated));
    let (task, join) = machine_work_item(
        MachineId::new(0),
        routine.clone(),
        permit,
        Some(Box::new(|| {}) as WorkEntry),
    );
    peer.push_owner(task);
    assert_eq!(peer.offer_stealable(), 1);
    let stealers = vec![peer.stealer(), peer.stealer()];
    let mut selection_state =
        selection::WorkerSelectionState::new(MachineId::new(1), stealers.len());
    let control = WorkerControl::new(MachineId::new(1));
    let mut local = WorkerRunQueue::new();
    let stolen = selection::take_next_task(
        &mut selection_state,
        &mut local,
        &WorkerInjector::new(),
        None,
        &stealers,
        &control,
        &[],
    )?;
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
    assert_eq!(control.snapshot()?.migrated_dispatches, 1);
    join.join()?;
    Ok(())
}

#[test]
fn worker_reschedules_when_its_stealable_batch_remains() -> Result<(), Box<dyn std::error::Error>> {
    let stacks = StackManager::new(StackConfig::new(64 * 1024)?)?;
    let controls = crate::machine::worker::Worker::create_controls(2);
    let (wake_channels, wake_signals) =
        crate::machine::worker::Worker::create_wake_channels(&controls);
    let mut local = WorkerRunQueue::new();
    for _ in 0..3 {
        local.push_owner(WorkItem::without_payload(Routine::new(
            &stacks,
            RoutineMetadata::new(),
        )?));
    }
    let mut peer = WorkerRunQueue::new();
    for _ in 0..2 {
        peer.push_owner(WorkItem::without_payload(Routine::new(
            &stacks,
            RoutineMetadata::new(),
        )?));
    }
    assert_eq!(peer.offer_stealable(), 1);
    let stealers = vec![local.stealer(), peer.stealer()];
    let injector = WorkerInjector::new();
    let mut state = selection::WorkerSelectionState::new(MachineId::new(0), stealers.len());
    let first = selection::take_next_task(
        &mut state,
        &mut local,
        &injector,
        None,
        &stealers,
        &controls[0],
        &wake_signals,
    )?;
    assert!(first.is_some());
    let second = selection::take_next_task(
        &mut state,
        &mut local,
        &injector,
        None,
        &stealers,
        &controls[0],
        &wake_signals,
    )?;
    assert!(second.is_some());
    let third = selection::take_next_task(
        &mut state,
        &mut local,
        &injector,
        None,
        &stealers,
        &controls[0],
        &wake_signals,
    )?;
    assert!(third.is_some());
    assert!(local.is_owner_empty());
    assert_eq!(
        local
            .stealer()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len(),
        1
    );
    assert!(
        state.retry_steal,
        "stealing from a peer must preserve the owner's pending retry"
    );
    drop(wake_channels);
    Ok(())
}

#[test]
fn worker_selects_scheduler_work_source_before_stealing() -> Result<(), Box<dyn std::error::Error>>
{
    let stacks = StackManager::new(StackConfig::new(64 * 1024)?)?;
    let routine = Routine::new(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let permit = routine.try_start()?;
    let (task, join) = machine_work_item(
        MachineId::new(0),
        routine.clone(),
        permit,
        Some(Box::new(|| {}) as WorkEntry),
    );
    let source = TestWorkSource {
        items: Mutex::new(VecDeque::from([task])),
        requested_by: Mutex::new(Vec::new()),
        completed: Mutex::new(Vec::new()),
        failures: Mutex::new(Vec::new()),
        work_checks: Mutex::new(Vec::new()),
    };
    let control = WorkerControl::new(MachineId::new(0));
    let mut local = WorkerRunQueue::new();
    let mut selection_state = selection::WorkerSelectionState::new(MachineId::new(0), 0);
    let selected = selection::take_next_task(
        &mut selection_state,
        &mut local,
        &WorkerInjector::new(),
        Some(&source),
        &[],
        &control,
        &[],
    )?
    .ok_or("worker did not select scheduler-provided work")?;
    assert_eq!(
        source
            .requested_by
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .as_slice(),
        &[MachineId::new(0)]
    );
    assert_eq!(selected.routine_id(), routine.id());
    lifecycle::execute_task(
        selected,
        MachineId::new(0),
        &control,
        thread::current().id(),
        Some(MachineId::new(0)),
    )?;
    source.dispatch_completed(MachineId::new(0), routine.id())?;
    assert_eq!(
        source
            .completed
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .as_slice(),
        &[(MachineId::new(0), routine.id())]
    );
    assert!(!source.has_work(MachineId::new(0))?);
    assert_eq!(
        source
            .work_checks
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .as_slice(),
        &[MachineId::new(0)]
    );
    join.join()?;
    Ok(())
}
