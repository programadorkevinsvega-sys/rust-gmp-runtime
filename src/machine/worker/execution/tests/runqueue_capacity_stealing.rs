use super::*;
use crate::machine::worker::runqueue::SOURCE_BATCH_SIZE;

#[test]
fn worker_runqueues_reserve_one_selection_batch_before_dispatch()
-> Result<(), Box<dyn std::error::Error>> {
    let owner = WorkerRunQueue::new();
    assert!(
        owner.local.capacity() >= SOURCE_BATCH_SIZE,
        "owner queue must reserve a selection batch before dispatch"
    );
    let stealable_capacity = owner
        .stealer()
        .lock()
        .map_err(|error| io::Error::other(error.to_string()))?
        .capacity();
    assert!(
        stealable_capacity >= SOURCE_BATCH_SIZE,
        "stealable queue must reserve a selection batch before dispatch"
    );
    Ok(())
}

#[test]
fn worker_stealable_queue_keeps_backlog_within_reserved_capacity()
-> Result<(), Box<dyn std::error::Error>> {
    let stacks = StackManager::new(StackConfig::new(64 * 1024)?)?;
    let mut owner = WorkerRunQueue::new();
    for _ in 0..(SOURCE_BATCH_SIZE * 2) {
        let routine = Routine::new(&stacks, RoutineMetadata::new())?;
        routine.publish()?;
        owner.push_owner(WorkItem::without_payload(routine));
    }

    assert_eq!(owner.offer_stealable(), SOURCE_BATCH_SIZE);
    assert_eq!(owner.offer_stealable(), 0);
    let stealable_len = owner
        .stealer()
        .lock()
        .map_err(|error| io::Error::other(error.to_string()))?
        .len();
    assert_eq!(stealable_len, SOURCE_BATCH_SIZE);
    assert_eq!(owner.local.len(), SOURCE_BATCH_SIZE);
    Ok(())
}

#[test]
fn worker_steal_transfers_a_batch_to_the_thief_runqueue() -> Result<(), Box<dyn std::error::Error>>
{
    let stacks = StackManager::new(StackConfig::new(64 * 1024)?)?;
    let mut peer = WorkerRunQueue::new();
    let mut expected = Vec::new();
    for _ in 0..SOURCE_BATCH_SIZE {
        let routine = Routine::new(&stacks, RoutineMetadata::new())?;
        routine.publish()?;
        expected.push(routine.id());
        peer.push_owner(WorkItem::without_payload(routine));
    }
    let offered_count = SOURCE_BATCH_SIZE / 2;
    assert_eq!(peer.offer_stealable(), offered_count);
    let stealers = vec![peer.stealer(), peer.stealer()];
    let mut local = WorkerRunQueue::new();
    let mut selection_state =
        selection::WorkerSelectionState::new(MachineId::new(1), stealers.len());
    let control = WorkerControl::new(MachineId::new(1));
    let stolen = selection::take_next_task(
        &mut selection_state,
        &mut local,
        &WorkerInjector::new(),
        None,
        &stealers,
        &control,
        &[],
    )?
    .ok_or_else(|| io::Error::other("worker failed to steal a peer batch"))?;

    assert_eq!(stolen.routine_id(), expected[offered_count]);
    assert_eq!(
        local
            .pop_owner()
            .ok_or_else(|| io::Error::other("thief did not retain the rest of the batch"))?
            .routine_id(),
        expected[offered_count + 1]
    );
    for routine_id in expected.iter().take(offered_count) {
        assert_eq!(
            peer.pop_owner()
                .ok_or_else(|| io::Error::other("peer lost its unoffered owner tasks"))?
                .routine_id(),
            *routine_id
        );
    }
    assert!(selection_state.retry_steal);
    assert_eq!(control.snapshot()?.steal_attempts, 1);
    assert_eq!(control.snapshot()?.steal_successes, 1);
    assert_eq!(control.snapshot()?.steal_failures, 0);
    assert_eq!(control.snapshot()?.stolen_work_items, offered_count as u64);
    drop(stolen);
    Ok(())
}
#[test]
fn worker_offers_a_single_pending_item_for_peer_stealing() -> Result<(), Box<dyn std::error::Error>>
{
    let stacks = StackManager::new(StackConfig::new(64 * 1024)?)?;
    let routine = Routine::new(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let routine_id = routine.id();
    let mut owner = WorkerRunQueue::new();
    owner.push_owner(WorkItem::without_payload(routine));

    assert_eq!(owner.offer_stealable(), 1);
    assert!(owner.is_owner_empty());

    let mut thief = WorkerRunQueue::new();
    let (stolen, has_more, stolen_items) = thief
        .steal_batch(&owner.stealer())
        .ok_or_else(|| io::Error::other("peer could not steal the single pending item"))?;
    assert_eq!(stolen.routine_id(), routine_id);
    assert!(!has_more);
    assert_eq!(stolen_items, 1);
    assert!(owner.is_owner_empty());
    assert!(thief.is_owner_empty());
    Ok(())
}
