use super::*;

#[test]
fn allocation_stages_are_thread_local_and_worker_scoped()
-> Result<(), Box<dyn std::error::Error>> {
    configure(2).map_err(std::io::Error::other)?;
    reset();

    let other_worker = std::thread::spawn(|| {
        let _stage = enter_worker_stage(1, AllocationStage::RoutineResume);
        record_allocation(48, false);
    });

    {
        let _stage = enter_worker_stage(0, AllocationStage::WorkerDispatch);
        record_allocation(32, true);
    }

    if let Err(payload) = other_worker.join() {
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string panic payload");
        return Err(std::io::Error::other(format!(
            "instrumentation worker panicked: {message}"
        ))
        .into());
    }

    let observed = snapshot()
        .ok_or_else(|| std::io::Error::other("instrumentation registry unavailable"))?;
    assert_eq!(observed.workers[0].stages[2].calls, 1);
    assert_eq!(observed.workers[0].stages[2].bytes, 32);
    assert_eq!(observed.workers[0].stages[2].reallocations, 1);
    assert_eq!(observed.workers[1].stages[4].calls, 1);
    assert_eq!(observed.workers[1].stages[4].bytes, 48);
    assert_eq!(observed.workers[1].stages[4].reallocations, 0);
    assert_eq!(observed.unclassified.calls, 0);
    Ok(())
}
