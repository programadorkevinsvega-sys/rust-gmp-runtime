use std::error::Error;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rust_gmp_runtime::scheduler::Scheduler;

pub(super) fn run_dispatch_with_watchdog(
    scheduler: &Scheduler,
    task_count: usize,
    stage: &'static str,
) -> Result<usize, Box<dyn Error>> {
    std::thread::scope(|scope| {
        let (stop_sender, stop_receiver) = mpsc::channel();
        let monitor = scope.spawn(move || {
            let started = Instant::now();
            loop {
                match stop_receiver.recv_timeout(Duration::from_secs(1)) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                match scheduler.worker_snapshots() {
                    Ok(workers) => eprintln!(
                        "memory_audit watchdog stage={stage} elapsed_ms={} workers={:?}",
                        started.elapsed().as_millis(),
                        workers
                            .iter()
                            .map(|worker| (
                                worker.id.index(),
                                &worker.state,
                                worker.runqueue_depth,
                                worker.completed_dispatches,
                                worker.steal_attempts,
                                worker.steal_successes,
                                worker.steal_failures
                            ))
                            .collect::<Vec<_>>()
                    ),
                    Err(error) => {
                        eprintln!("memory_audit watchdog stage={stage} snapshot_error={error}")
                    }
                }
            }
        });
        let result = scheduler.run_until_idle(task_count);
        drop(stop_sender);
        monitor.join().map_err(|error| {
            std::io::Error::other(format!("memory watchdog panicked: {error:?}"))
        })?;
        result.map_err(|error| Box::new(error) as Box<dyn Error>)
    })
}
