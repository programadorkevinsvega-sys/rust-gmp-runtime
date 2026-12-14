use std::collections::VecDeque;
use std::error::Error;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use super::NoopBootstrap;
use crate::machine::{
    MachineId, MachineManager, MachineState, MachineWorkerWorkSource, RoutineJoinHandle,
    bounded_channel,
};
use crate::queue::{WorkEntry, WorkItem};
use crate::routine::{Routine, RoutineMetadata};
use crate::stack::{StackBackend, StackConfig};

#[path = "stealing/ingress_shards.rs"]
mod ingress_shards;
#[path = "stealing/work_source.rs"]
mod work_source;

use work_source::StealingWorkSource;

#[test]
fn workers_steal_dispatches_from_a_loaded_peer_runqueue() -> Result<(), Box<dyn Error>> {
    const NESTED_TASKS: usize = 96;
    let owner = MachineId::new(0);
    let stacks = Arc::new(StackBackend::production(StackConfig::new(32 * 1024)?)?);
    let (blocker_started_sender, blocker_started_receiver) = mpsc::channel();
    let (release_blocker_sender, release_blocker_receiver) = mpsc::channel();
    let mut release_blocker_receiver = Some(release_blocker_receiver);
    let executed = Arc::new(AtomicUsize::new(0));
    let mut items = VecDeque::with_capacity(NESTED_TASKS);
    let mut handles = Vec::with_capacity(NESTED_TASKS);

    for index in 0..NESTED_TASKS {
        let routine = Routine::new_production(&stacks, RoutineMetadata::new())?;
        routine.publish()?;
        let permit = routine.try_start()?;
        let routine_id = routine.id();
        let task_executed = Arc::clone(&executed);
        let task_started_sender = blocker_started_sender.clone();
        let blocker_release = if index == 0 {
            Some(release_blocker_receiver.take().ok_or_else(|| {
                io::Error::other("stealing test release receiver already consumed")
            })?)
        } else {
            None
        };
        let entry: WorkEntry = Box::new(move || {
            if let Some(release) = blocker_release {
                assert!(
                    task_started_sender.send(()).is_ok(),
                    "stealing test receiver remains connected"
                );
                assert!(release.recv().is_ok(), "stealing test blocker is released");
            }
            task_executed.fetch_add(1, Ordering::Relaxed);
        });
        let (completion, receiver) = bounded_channel(1);
        items.push_back(WorkItem::for_machine_dispatch(
            owner,
            routine,
            Some(entry),
            permit,
            completion,
        ));
        handles.push(RoutineJoinHandle::new(owner, routine_id, receiver));
    }

    let source = Arc::new(StealingWorkSource::new(owner, items));
    let work_source: Arc<dyn MachineWorkerWorkSource> = source.clone();
    let manager = MachineManager::start_with_work_source(3, Arc::new(NoopBootstrap), work_source)?;
    manager.wake_workers()?;

    let blocker_start_error = blocker_started_receiver
        .recv_timeout(Duration::from_secs(2))
        .err();
    let mut steals = 0u64;
    if blocker_start_error.is_none() {
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            steals = manager
                .machines()?
                .iter()
                .map(|snapshot| snapshot.steal_successes)
                .sum();
            if steals > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    release_blocker_sender
        .send(())
        .map_err(|error| io::Error::other(format!("release stealing test blocker: {error}")))?;
    if let Some(error) = blocker_start_error {
        return Err(io::Error::other(format!("blocking task did not start: {error}")).into());
    }
    if steals == 0 {
        return Err(io::Error::other("workers did not steal from the loaded owner queue").into());
    }

    let completion_deadline = Instant::now() + Duration::from_secs(2);
    while source.completed_count()? < NESTED_TASKS && Instant::now() < completion_deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    let completed = source.completed_count()?;
    let failures = source.failures()?;
    if completed != NESTED_TASKS || !failures.is_empty() {
        return Err(io::Error::other(format!(
            "completed {completed}/{NESTED_TASKS} dispatched routines; failures={failures:?}"
        ))
        .into());
    }
    for handle in handles {
        handle.join()?;
    }

    let snapshots = manager.machines()?;
    let workers_served = snapshots
        .iter()
        .filter(|snapshot| snapshot.completed_dispatches > 0)
        .count();
    let steal_attempts = snapshots
        .iter()
        .map(|snapshot| snapshot.steal_attempts)
        .sum::<u64>();
    let total_steals = snapshots
        .iter()
        .map(|snapshot| snapshot.steal_successes)
        .sum::<u64>();
    let local_pops = snapshots
        .iter()
        .map(|snapshot| snapshot.local_queue_pops)
        .sum::<u64>();
    let completed_dispatches = snapshots
        .iter()
        .map(|snapshot| snapshot.completed_dispatches)
        .sum::<u64>();
    let selection_requests = source.selection_requests()?;

    assert_eq!(executed.load(Ordering::Relaxed), NESTED_TASKS);
    assert!(selection_requests.contains(&owner));
    assert!(workers_served >= 2);
    assert!(steal_attempts >= total_steals);
    assert!(total_steals > 0);
    assert!(local_pops > 0);
    assert_eq!(completed_dispatches, NESTED_TASKS as u64);
    Ok(())
}
