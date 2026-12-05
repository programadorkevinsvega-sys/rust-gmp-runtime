//! Regression coverage for rotating all four scheduler work sources.

use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

use super::super::published;

#[test]
fn source_rotation_services_local_injection_global_and_stealing() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(2, 4, 4, 4)?;
    let processors = scheduler.processor_ids().collect::<Vec<_>>();
    let owner = *processors.first().ok_or("owner processor missing")?;

    let counts = (0..4)
        .map(|_| Arc::new(AtomicUsize::new(0)))
        .collect::<Vec<_>>();
    let mut completions = Vec::new();

    // The first local item is consumed on selection 0; the second remains
    // available on P0 so selection 3 must reach the stealing source from P1.
    for source in [0, 3] {
        let observed = Arc::clone(&counts[source]);
        let mut item = WorkItem::new(published(&stacks)?, move || {
            observed.fetch_add(1, Ordering::SeqCst);
        });
        completions.push(item.take_completion_handle().ok_or("completion missing")?);
        scheduler.enqueue_local(owner, item)?;
    }

    for (source, publish) in [
        (1, SchedulerPublish::Injection),
        (2, SchedulerPublish::Global),
    ] {
        let observed = Arc::clone(&counts[source]);
        let mut item = WorkItem::new(published(&stacks)?, move || {
            observed.fetch_add(1, Ordering::SeqCst);
        });
        completions.push(item.take_completion_handle().ok_or("completion missing")?);
        match publish {
            SchedulerPublish::Injection => scheduler.submit(item)?,
            SchedulerPublish::Global => scheduler.publish(item)?,
        }
    }

    // Each call advances the first-choice source: local, injection, global,
    // then stealing. The selected path must execute its own queued item.
    for _ in 0..4 {
        assert!(scheduler.dispatch_one()?);
    }

    for completion in completions {
        assert!(completion.join().is_ok());
    }
    for count in counts {
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
    assert_eq!(scheduler.queued_len()?, 0);
    Ok(())
}

enum SchedulerPublish {
    Injection,
    Global,
}
