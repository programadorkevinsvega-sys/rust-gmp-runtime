use std::error::Error;
use std::time::{Duration, Instant};

use rust_gmp_runtime::stack::GoInspiredStackManager;

pub fn wait_for_no_active_stacks(
    manager: &GoInspiredStackManager,
    context: &str,
) -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    while manager.metrics()?.active_stacks != 0 {
        if started.elapsed() > Duration::from_secs(10) {
            return Err(
                format!("{context}: completed routines retained active stack leases").into(),
            );
        }
        std::thread::yield_now();
    }
    Ok(())
}
