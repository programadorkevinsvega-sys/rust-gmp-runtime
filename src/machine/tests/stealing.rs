use std::error::Error;
use std::io;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::{MachineManager, NoopBootstrap};
use crate::machine::MachineId;
use crate::routine::{Routine, RoutineMetadata};

#[test]
fn workers_steal_dispatches_from_a_loaded_peer_runqueue() -> Result<(), Box<dyn Error>> {
    const NESTED_TASKS: usize = 96;
    let manager = Arc::new(MachineManager::start(3, Arc::new(NoopBootstrap))?);
    let stacks = Arc::new(crate::stack::StackBackend::production(
        crate::stack::StackConfig::new(32 * 1024)?,
    )?);
    let nested_handles = Arc::new(std::sync::Mutex::new(Vec::with_capacity(NESTED_TASKS)));
    let nested_executed = Arc::new(AtomicUsize::new(0));
    let nested_result: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
    let (blocker_started_sender, blocker_started_receiver) = mpsc::channel();
    let (release_blocker_sender, release_blocker_receiver) = mpsc::channel();

    let outer = Routine::new_production(&stacks, RoutineMetadata::new())?;
    outer.publish()?;
    let outer_permit = outer.try_start()?;
    let worker_manager = std::panic::AssertUnwindSafe(Arc::clone(&manager));
    let worker_stacks = Arc::clone(&stacks);
    let worker_handles = Arc::clone(&nested_handles);
    let worker_executed = Arc::clone(&nested_executed);
    let worker_result = Arc::clone(&nested_result);
    let mut release_blocker_receiver = Some(release_blocker_receiver);
    let outer_handle =
        manager.dispatch_claimed_to(MachineId::new(0), outer, outer_permit, move || {
            let result = (|| -> Result<(), String> {
                for index in 0..NESTED_TASKS {
                    let routine =
                        Routine::new_production(&worker_stacks, RoutineMetadata::new())
                            .map_err(|error| format!("nested routine construction: {error}"))?;
                    routine
                        .publish()
                        .map_err(|error| format!("nested routine publication: {error}"))?;
                    let permit = routine
                        .try_start()
                        .map_err(|error| format!("nested routine claim: {error}"))?;
                    let executed = Arc::clone(&worker_executed);
                    let blocker_started = blocker_started_sender.clone();
                    let blocker_release = if index == 0 {
                        Some(release_blocker_receiver.take().ok_or_else(|| {
                            "blocking task release receiver was already consumed".to_owned()
                        })?)
                    } else {
                        None
                    };
                    let handle = worker_manager
                        .dispatch_claimed_to(MachineId::new(0), routine, permit, move || {
                            if let Some(release) = blocker_release {
                                assert!(
                                    blocker_started.send(()).is_ok(),
                                    "stealing test controller disconnected before blocker started"
                                );
                                assert!(
                                    release.recv().is_ok(),
                                    "stealing test controller dropped blocker release"
                                );
                            }
                            executed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        })
                        .map_err(|error| format!("nested worker dispatch: {error}"))?;
                    worker_handles
                        .lock()
                        .map_err(|error| format!("nested handle registry: {error}"))?
                        .push(handle);
                }
                Ok(())
            })();
            let mut slot = match worker_result.lock() {
                Ok(slot) => slot,
                Err(error) => error.into_inner(),
            };
            *slot = Some(result);
        })?;

    outer_handle.join()?;
    let mut blocker_start_error = None;
    match blocker_started_receiver.recv_timeout(Duration::from_secs(2)) {
        Ok(()) => {}
        Err(error) => blocker_start_error = Some(error.to_string()),
    }
    let mut steals_observed = false;
    let mut snapshot_error = None;
    if blocker_start_error.is_none() {
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match manager.machines() {
                Ok(snapshots) => {
                    steals_observed = snapshots
                        .iter()
                        .map(|snapshot| snapshot.steal_successes)
                        .sum::<u64>()
                        > 0;
                    if steals_observed {
                        break;
                    }
                }
                Err(error) => {
                    snapshot_error = Some(error.to_string());
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    release_blocker_sender
        .send(())
        .map_err(|error| io::Error::other(format!("release stealing test blocker: {error}")))?;
    let nested_result = nested_result
        .lock()
        .map_err(|error| io::Error::other(error.to_string()))?
        .take()
        .ok_or_else(|| io::Error::other("outer task did not report nested dispatch results"))?;
    let handles = {
        let mut handles = nested_handles
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        std::mem::take(&mut *handles)
    };
    let handles_count = handles.len();
    for handle in handles {
        handle.join()?;
    }
    nested_result.map_err(io::Error::other)?;
    if let Some(error) = blocker_start_error {
        return Err(
            io::Error::other(format!("blocking nested task did not start: {error}")).into(),
        );
    }
    if let Some(error) = snapshot_error {
        return Err(io::Error::other(format!("read stealing metrics: {error}")).into());
    }
    assert!(
        steals_observed,
        "workers did not steal while the owner was blocked"
    );
    assert_eq!(handles_count, NESTED_TASKS);
    let snapshots = manager.machines()?;
    let workers_served = snapshots
        .iter()
        .filter(|snapshot| snapshot.completed_dispatches > 0)
        .count();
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
    let completed_dispatches = snapshots
        .iter()
        .map(|snapshot| snapshot.completed_dispatches)
        .sum::<u64>();
    assert_eq!(
        nested_executed.load(std::sync::atomic::Ordering::Relaxed),
        NESTED_TASKS
    );
    assert!(workers_served >= 2);
    assert!(steal_attempts >= steals);
    assert!(
        steals > 0,
        "workers must execute tasks stolen from a peer runqueue"
    );
    assert!(local_pops > 0, "owner must pop tasks from its own runqueue");
    assert_eq!(completed_dispatches, (NESTED_TASKS + 1) as u64);
    Ok(())
}
