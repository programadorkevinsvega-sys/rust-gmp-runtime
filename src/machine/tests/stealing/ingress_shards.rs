use super::*;

#[test]
fn worker_pool_drains_a_published_peer_shard_without_machine_affinity() -> Result<(), Box<dyn Error>>
{
    const QUEUED_TASKS: usize = 32;
    let stacks = Arc::new(StackBackend::production(StackConfig::new(32 * 1024)?)?);
    let mut manager = MachineManager::start(2, Arc::new(NoopBootstrap))?;
    let target = MachineId::new(0);

    let blocker = Routine::new_production(&stacks, RoutineMetadata::new())?;
    blocker.publish()?;
    let blocker_id = blocker.id();
    let blocker_permit = blocker.try_start()?;
    let (started_sender, started_receiver) = mpsc::channel();
    let (release_sender, release_receiver) = mpsc::channel();
    let blocker_handle =
        manager.dispatch_claimed_to(target, blocker, blocker_permit, move || {
            assert!(
                started_sender.send(()).is_ok(),
                "blocker start receiver remains connected"
            );
            assert!(
                release_receiver
                    .recv_timeout(Duration::from_secs(5))
                    .is_ok(),
                "blocked worker is released before timeout"
            );
        })?;
    started_receiver.recv_timeout(Duration::from_secs(2))?;

    let blocked_worker = {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let snapshots = manager.machines()?;
            if let Some(snapshot) = snapshots.iter().find(|snapshot| {
                matches!(
                    &snapshot.state,
                    MachineState::Running { routine_id } if *routine_id == blocker_id
                )
            }) {
                break snapshot.id;
            }
            if Instant::now() >= deadline {
                return Err(
                    io::Error::other("blocker was not visible in a worker snapshot").into(),
                );
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    let peer_worker = manager
        .machine_ids()
        .find(|machine_id| *machine_id != blocked_worker)
        .ok_or_else(|| io::Error::other("worker pool did not expose a peer"))?;

    let mut handles = Vec::with_capacity(QUEUED_TASKS + 1);
    handles.push(blocker_handle);
    for _ in 0..QUEUED_TASKS {
        let routine = Routine::new_production(&stacks, RoutineMetadata::new())?;
        routine.publish()?;
        let permit = routine.try_start()?;
        handles.push(manager.dispatch_claimed_to(target, routine, permit, || {})?);
    }

    let deadline = Instant::now() + Duration::from_secs(2);
    let peer_executed = loop {
        let snapshots = manager.machines()?;
        if snapshots
            .iter()
            .any(|snapshot| snapshot.id == peer_worker && snapshot.completed_dispatches > 0)
        {
            break true;
        }
        if Instant::now() >= deadline {
            break false;
        }
        std::thread::sleep(Duration::from_millis(1));
    };

    release_sender
        .send(())
        .map_err(|error| io::Error::other(format!("release blocked worker: {error}")))?;
    for handle in handles {
        handle.join()?;
    }
    manager.shutdown()?;

    assert!(
        peer_executed,
        "a worker other than the blocked executor must drain the target worker's ingress shard"
    );
    Ok(())
}
