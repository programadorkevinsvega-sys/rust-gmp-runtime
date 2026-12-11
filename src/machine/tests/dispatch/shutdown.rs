use std::error::Error;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use crate::processor::ProcessorPool;
use crate::runtime::MachineProcessorManager;
use crate::stack::{StackConfig, StackManager};

use super::super::new_routine;
use super::claimed::dispatch_claimed;

#[test]
fn shutdown_during_dispatch_does_not_deadlock_a_full_command_queue() -> Result<(), Box<dyn Error>> {
    let stack_manager = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let processors = Arc::new(ProcessorPool::new(1)?);
    let mut machines = MachineProcessorManager::start(processors)?;
    let machine_id = machines
        .machine_ids()
        .next()
        .ok_or(crate::machine::MachineError::EmptyWorkerSet)?;
    let (first_started_tx, first_started_rx) = mpsc::channel();
    let (release_first_tx, release_first_rx) = mpsc::channel();
    let (second_started_tx, second_started_rx) = mpsc::channel();
    let (release_second_tx, release_second_rx) = mpsc::channel();
    let executed = Arc::new(AtomicUsize::new(0));

    let first = new_routine(&stack_manager)?;
    let first_executed = Arc::clone(&executed);
    let first_handle = dispatch_claimed(&machines, machine_id, first, move || {
        first_started_tx
            .send(())
            .expect("first start receiver remains connected");
        release_first_rx.recv().expect("first release arrives");
        first_executed.fetch_add(1, Ordering::SeqCst);
    })?;
    first_started_rx.recv_timeout(Duration::from_secs(2))?;

    let second = new_routine(&stack_manager)?;
    let second_executed = Arc::clone(&executed);
    let second_handle = dispatch_claimed(&machines, machine_id, second, move || {
        second_started_tx
            .send(())
            .expect("second start receiver remains connected");
        release_second_rx.recv().expect("second release arrives");
        second_executed.fetch_add(1, Ordering::SeqCst);
    })?;
    let mut handles = vec![first_handle, second_handle];

    for _ in 0..8 {
        let routine = new_routine(&stack_manager)?;
        let task_executed = Arc::clone(&executed);
        handles.push(dispatch_claimed(
            &machines,
            machine_id,
            routine,
            move || {
                task_executed.fetch_add(1, Ordering::SeqCst);
            },
        )?);
    }

    let release_thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(10));
        release_first_tx
            .send(())
            .expect("first task release receiver remains connected");
        second_started_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("second task starts before the shutdown deadline");
        std::thread::sleep(Duration::from_millis(10));
        release_second_tx
            .send(())
            .expect("second task release receiver remains connected");
    });

    machines.shutdown()?;
    release_thread.join().map_err(|payload| {
        std::io::Error::other(format!("release thread panicked: {payload:?}"))
    })?;
    for handle in handles {
        handle.join()?;
    }
    assert_eq!(executed.load(Ordering::SeqCst), 10);
    Ok(())
}
