use super::*;

#[test]
fn owner_executes_single_ingress_item_when_peer_has_no_work()
-> Result<(), Box<dyn std::error::Error>> {
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let controls = crate::machine::worker::Worker::create_controls(2);
    let (channels, signals) = crate::machine::worker::Worker::create_wake_channels(&controls);
    let injectors = WorkerInjector::for_workers(2);
    let routine = Routine::new_production(&stacks, RoutineMetadata::new())?;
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
    drop(task);
    drop(channels);
    Ok(())
}

struct SingleContinuationSource {
    item: Mutex<Option<WorkItem>>,
}

impl MachineWorkerWorkSource for SingleContinuationSource {
    fn prepare_selection(
        &self,
        _machine_id: MachineId,
    ) -> Result<(), crate::machine::MachineError> {
        Ok(())
    }

    fn fill_runqueue(
        &self,
        _machine_id: MachineId,
        source: WorkerQueueSource,
        output: &mut VecDeque<WorkItem>,
        limit: usize,
    ) -> Result<usize, crate::machine::MachineError> {
        if source != WorkerQueueSource::Continuation || limit == 0 {
            return Ok(0);
        }
        let item = self
            .item
            .lock()
            .map_err(|error| crate::machine::MachineError::WorkerFailed {
                machine_id: MachineId::new(0),
                message: error.to_string(),
            })?
            .take();
        if let Some(item) = item {
            output.push_back(item);
            Ok(1)
        } else {
            Ok(0)
        }
    }

    fn dispatch_completed(
        &self,
        _machine_id: MachineId,
        _routine_id: crate::routine::RoutineId,
    ) -> Result<(), crate::machine::MachineError> {
        Ok(())
    }

    fn record_failure(
        &self,
        _machine_id: MachineId,
        _message: String,
    ) -> Result<(), crate::machine::MachineError> {
        Ok(())
    }

    fn has_work(&self, _machine_id: MachineId) -> Result<bool, crate::machine::MachineError> {
        Ok(self
            .item
            .lock()
            .map_err(|error| crate::machine::MachineError::WorkerFailed {
                machine_id: MachineId::new(0),
                message: error.to_string(),
            })?
            .is_some())
    }
}

#[test]
fn owner_keeps_a_continuation_visible_across_peer_steal_rounds()
-> Result<(), Box<dyn std::error::Error>> {
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let routine = Routine::new_production(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let routine_id = routine.id();
    let source = SingleContinuationSource {
        item: Mutex::new(Some(WorkItem::without_payload(routine))),
    };
    let controls = crate::machine::worker::Worker::create_controls(2);
    let (channels, signals) = crate::machine::worker::Worker::create_wake_channels(&controls);
    let mut owner = WorkerRunQueue::new();
    let peer = WorkerRunQueue::new();
    let stealers = vec![peer.stealer(), owner.stealer()];
    let mut state = selection::WorkerSelectionState::new(MachineId::new(1), 2);
    let injector = WorkerInjector::new();

    let first = selection::take_next_task(
        &mut state,
        &mut owner,
        &injector,
        Some(&source),
        &stealers,
        &controls[1],
        &signals,
    )?;
    assert!(
        first.is_none(),
        "continuation must be offered before owner fallback"
    );
    assert!(state.retry_steal);
    let stealable_len = owner.stealer().len();
    assert_eq!(stealable_len, 1);

    for _ in 1..4 {
        let deferred = selection::take_next_task(
            &mut state,
            &mut owner,
            &injector,
            Some(&source),
            &stealers,
            &controls[1],
            &signals,
        )?;
        assert!(
            deferred.is_none(),
            "owner reclaimed work before peers received repeated steal opportunities"
        );
    }
    let second = selection::take_next_task(
        &mut state,
        &mut owner,
        &injector,
        Some(&source),
        &stealers,
        &controls[1],
        &signals,
    )?
    .ok_or_else(|| {
        io::Error::other("owner did not reclaim its continuation after bounded retries")
    })?;
    assert_eq!(second.routine_id(), routine_id);
    assert!(!state.retry_steal);
    drop(second);
    drop(channels);
    Ok(())
}
