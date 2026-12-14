use super::*;
use crate::stack::{
    GoInspiredOptions, GoInspiredStack, GoInspiredStackManager, StackConfig, StackError,
    VmaSnapshot,
};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn concurrent_go_inspired_snapshots_share_one_inflight_procfs_read()
-> Result<(), Box<dyn std::error::Error>> {
    const WAITERS: usize = 4;
    let admission = Arc::new(Admission::new(Some(0)));
    let reads = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();

    let leader_admission = Arc::clone(&admission);
    let leader_reads = Arc::clone(&reads);
    let leader = thread::spawn(move || {
        leader_admission.snapshot_using(|| {
            leader_reads.fetch_add(1, Ordering::SeqCst);
            started_tx.send(()).map_err(channel_error)?;
            release_rx
                .recv_timeout(Duration::from_secs(5))
                .map_err(channel_error)?;
            VmaSnapshot::from_counts(100, 10)
        })
    });
    started_rx.recv_timeout(Duration::from_secs(5))?;

    let mut waiters = Vec::new();
    for _ in 0..WAITERS {
        let admission = Arc::clone(&admission);
        let reads = Arc::clone(&reads);
        waiters.push(thread::spawn(move || {
            admission.snapshot_using(|| {
                reads.fetch_add(1, Ordering::SeqCst);
                VmaSnapshot::from_counts(100, 10)
            })
        }));
    }

    wait_for_waiters(&admission, WAITERS)?;
    release_tx.send(())?;
    let leader_snapshot = leader
        .join()
        .map_err(|panic| format!("snapshot leader panicked: {panic:?}"))??;
    for waiter in waiters {
        assert_eq!(
            waiter
                .join()
                .map_err(|panic| format!("snapshot waiter panicked: {panic:?}"))??,
            leader_snapshot
        );
    }

    assert_eq!(reads.load(Ordering::SeqCst), 1);
    assert_eq!(admission.refresh_waiters_for_test(), 0);
    Ok(())
}

#[test]
fn failed_go_inspired_snapshot_refresh_wakes_waiters_and_allows_retry()
-> Result<(), Box<dyn std::error::Error>> {
    let admission = Arc::new(Admission::new(Some(0)));
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();

    let leader_admission = Arc::clone(&admission);
    let leader = thread::spawn(move || {
        leader_admission.snapshot_using(|| {
            started_tx.send(()).map_err(channel_error)?;
            release_rx
                .recv_timeout(Duration::from_secs(5))
                .map_err(channel_error)?;
            Err(StackError::MalformedVmaMaps { line: 0 })
        })
    });
    started_rx.recv_timeout(Duration::from_secs(5))?;

    let waiter_admission = Arc::clone(&admission);
    let waiter = thread::spawn(move || {
        waiter_admission.snapshot_using(|| VmaSnapshot::from_counts(200, 20))
    });
    wait_for_waiters(&admission, 1)?;
    release_tx.send(())?;

    assert!(matches!(
        leader
            .join()
            .map_err(|panic| format!("snapshot leader panicked: {panic:?}"))?,
        Err(StackError::MalformedVmaMaps { line: 0 })
    ));
    let recovered = waiter
        .join()
        .map_err(|panic| format!("snapshot waiter panicked: {panic:?}"))??;
    assert_eq!(recovered.limit, 200);
    assert_eq!(recovered.current, 20);
    assert_eq!(admission.refresh_waiters_for_test(), 0);
    Ok(())
}

fn wait_for_waiters(
    admission: &Admission,
    expected: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while admission.refresh_waiters_for_test() != expected {
        if Instant::now() >= deadline {
            return Err(
                format!("timed out waiting for {expected} Go-inspired admission waiters").into(),
            );
        }
        thread::yield_now();
    }
    Ok(())
}

fn channel_error(error: impl std::fmt::Display) -> StackError {
    StackError::VmaProcfs {
        path: "Go-inspired admission test synchronization channel",
        source: std::io::Error::other(error.to_string()),
    }
}