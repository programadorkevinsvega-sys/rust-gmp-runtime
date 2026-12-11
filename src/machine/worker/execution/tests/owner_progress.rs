use super::*;

#[test]
fn owner_executes_single_ingress_item_when_peer_has_no_work()
-> Result<(), Box<dyn std::error::Error>> {
    let stacks = StackManager::new(StackConfig::new(64 * 1024)?)?;
    let controls = crate::machine::worker::Worker::create_controls(2);
    let (channels, signals) =
        crate::machine::worker::Worker::create_wake_channels(&controls);
    let injectors = WorkerInjector::for_workers(2);
    let routine = Routine::new(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let routine_id = routine.id();
    injectors[1].push(WorkItem::without_payload(routine));

    let mut local = WorkerRunQueue::new();
    let peer = WorkerRunQueue::new();
    let stealers = vec![peer.stealer(), local.stealer()];
    let mut state = selection::WorkerSelectionState::new(MachineId::new(1), 2);
    let task = selection::take_next_task(
        &mut state,
        &mut local,
        &injectors[1],
        None,
        &stealers,
        &controls[1],
        &signals,
    )?
    .ok_or_else(|| io::Error::other("owner deferred its only item to an idle peer"))?;

    assert_eq!(task.routine_id(), routine_id);
    assert!(local.is_owner_empty());
    assert!(local.is_stealable_empty());
    drop(task);
    drop(channels);
    Ok(())
}
