use super::*;
use crate::machine::worker::{WorkerInjector, WorkerRunQueue};

#[test]
fn worker_owner_pops_a_work_item_from_its_local_queue() -> Result<(), Box<dyn std::error::Error>> {
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let routine = Routine::new_production(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let routine_id = routine.id();
    let mut owner = WorkerRunQueue::new();

    owner.push_owner(WorkItem::without_payload(routine));

    let item = owner
        .pop_owner()
        .ok_or_else(|| io::Error::other("owner queue did not return its WorkItem"))?;
    assert_eq!(item.routine_id(), routine_id);
    assert!(owner.pop_owner().is_none());
    Ok(())
}

#[test]
fn worker_injector_transfers_work_items_to_the_owner_queue()
-> Result<(), Box<dyn std::error::Error>> {
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let routine = Routine::new_production(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let routine_id = routine.id();
    let mut owner = WorkerRunQueue::new();
    let injector = WorkerInjector::new();

    injector.push(WorkItem::without_payload(routine));

    assert_eq!(injector.drain(&mut owner, 8), 1);
    let item = owner
        .pop_owner()
        .ok_or_else(|| io::Error::other("owner queue did not receive the injected WorkItem"))?;
    assert_eq!(item.routine_id(), routine_id);
    assert!(owner.pop_owner().is_none());
    Ok(())
}

#[test]
fn worker_can_consume_a_single_item_from_the_injector() -> Result<(), Box<dyn std::error::Error>> {
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let routine = Routine::new_production(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let routine_id = routine.id();
    let injector = WorkerInjector::new();
    injector.push(WorkItem::without_payload(routine));
    let owner = WorkerRunQueue::new();
    let stealers = vec![owner.stealer()];
    let mut local = owner;
    let mut selection_state = selection::WorkerSelectionState::new(MachineId::new(0), 1);

    let item = selection::take_next_task(
        &mut selection_state,
        &mut local,
        &injector,
        None,
        &stealers,
        &WorkerControl::new(MachineId::new(0)),
        &[],
    )?;

    assert_eq!(
        item.map(|item| item.routine_id()),
        Some(routine_id),
        "the only worker must be able to consume the item it drained"
    );
    Ok(())
}

#[test]
fn owner_reclaims_unstolen_work_before_parking() -> Result<(), Box<dyn std::error::Error>> {
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let mut local = WorkerRunQueue::new();
    let mut expected = Vec::new();
    for _ in 0..2 {
        let routine = Routine::new_production(&stacks, RoutineMetadata::new())?;
        routine.publish()?;
        expected.push(routine.id());
        local.push_owner(WorkItem::without_payload(routine));
    }
    assert_eq!(local.offer_stealable(), 1);
    let stealers = vec![local.stealer()];
    let mut state = selection::WorkerSelectionState::new(MachineId::new(0), 1);
    let control = WorkerControl::new(MachineId::new(0));
    let injector = WorkerInjector::new();

    let first = selection::take_next_task(
        &mut state,
        &mut local,
        &injector,
        None,
        &stealers,
        &control,
        &[],
    )?
    .ok_or_else(|| io::Error::other("owner did not pop its local item"))?;
    let second = selection::take_next_task(
        &mut state,
        &mut local,
        &injector,
        None,
        &stealers,
        &control,
        &[],
    )?
    .ok_or_else(|| io::Error::other("owner stranded its unclaimed stealable item"))?;

    assert_eq!(first.routine_id(), expected[0]);
    assert_eq!(second.routine_id(), expected[1]);
    Ok(())
}

#[test]
fn worker_injector_accepts_concurrent_work_item_producers() -> Result<(), Box<dyn std::error::Error>>
{
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let injector = WorkerInjector::new();
    let barrier = Arc::new(Barrier::new(5));
    let mut items = Vec::new();
    let mut expected = Vec::new();
    for _ in 0..4 {
        let routine = Routine::new_production(&stacks, RoutineMetadata::new())?;
        routine.publish()?;
        expected.push(routine.id());
        items.push(WorkItem::without_payload(routine));
    }

    let mut producers = Vec::new();
    for item in items {
        let injector = injector.clone();
        let barrier = Arc::clone(&barrier);
        producers.push(thread::spawn(move || {
            barrier.wait();
            injector.push(item);
        }));
    }
    barrier.wait();
    for producer in producers {
        match producer.join() {
            Ok(()) => {}
            Err(payload) => {
                drop(payload);
                return Err(io::Error::other("work-item producer panicked").into());
            }
        }
    }

    let mut owner = WorkerRunQueue::new();
    assert_eq!(injector.drain(&mut owner, expected.len()), expected.len());
    let mut seen = Vec::new();
    while let Some(item) = owner.pop_owner() {
        seen.push(item.routine_id());
    }
    assert_eq!(seen.len(), expected.len());
    for routine_id in expected {
        assert!(seen.contains(&routine_id));
    }
    Ok(())
}

#[test]
fn worker_injectors_use_independent_shards_and_allow_peer_drain()
-> Result<(), Box<dyn std::error::Error>> {
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let injectors = WorkerInjector::for_workers(2);
    assert_eq!(injectors.len(), 2);

    let first = Routine::new_production(&stacks, RoutineMetadata::new())?;
    first.publish()?;
    let first_id = first.id();
    let second = Routine::new_production(&stacks, RoutineMetadata::new())?;
    second.publish()?;
    let second_id = second.id();

    injectors[0].push(WorkItem::without_payload(first));
    injectors[1].push(WorkItem::without_payload(second));
    assert!(!injectors[0].is_empty());

    let mut thief_queue = WorkerRunQueue::new();
    // Worker 1 probes its own shard first, then rotates to worker 0's shard.
    assert_eq!(injectors[1].drain(&mut thief_queue, 1), 1);
    assert_eq!(
        thief_queue.pop_owner().map(|item| item.routine_id()),
        Some(second_id),
        "the first item must come from worker 1's independent shard"
    );
    assert_eq!(injectors[1].drain(&mut thief_queue, 1), 1);
    assert_eq!(
        thief_queue.pop_owner().map(|item| item.routine_id()),
        Some(first_id),
        "worker 1 must be able to drain worker 0's shard without affinity"
    );
    assert!(injectors[0].is_empty());
    Ok(())
}
