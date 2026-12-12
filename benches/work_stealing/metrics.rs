use rust_gmp_runtime::metrics::SchedulerMetricsSnapshot;
use rust_gmp_runtime::queue::QueueLockMetrics;

pub(super) fn print_queue_metrics(
    scenario: &str,
    sample: usize,
    after: &SchedulerMetricsSnapshot,
    before: &SchedulerMetricsSnapshot,
) {
    for (processor_index, (after_lock, before_lock)) in after
        .local_queue_locks
        .iter()
        .zip(before.local_queue_locks.iter())
        .enumerate()
    {
        print_local(scenario, sample, processor_index, *after_lock, *before_lock);
    }
    print_shared(
        scenario,
        sample,
        "global",
        after.global_queue_locks,
        before.global_queue_locks,
    );
    print_shared(
        scenario,
        sample,
        "injection",
        after.injection_queue_locks,
        before.injection_queue_locks,
    );
}

fn print_local(
    scenario: &str,
    sample: usize,
    processor: usize,
    after: QueueLockMetrics,
    before: QueueLockMetrics,
) {
    println!(
        "work_stealing_queue_metrics scenario={scenario} sample={sample} processor={processor} lock_acquisitions={} lock_contended={} lock_wait_ns={} lock_wait_max_ns={} push_ops={} push_critical_ns={} push_critical_max_ns={} pop_ops={} pop_critical_ns={} pop_critical_max_ns={} steal_ops={} steal_critical_ns={} steal_critical_max_ns={}",
        after.acquisitions.saturating_sub(before.acquisitions),
        after
            .contended_acquisitions
            .saturating_sub(before.contended_acquisitions),
        after.wait_ns_total.saturating_sub(before.wait_ns_total),
        after.wait_ns_max,
        after.push_operations.saturating_sub(before.push_operations),
        after.push_ns_total.saturating_sub(before.push_ns_total),
        after.push_ns_max,
        after.pop_operations.saturating_sub(before.pop_operations),
        after.pop_ns_total.saturating_sub(before.pop_ns_total),
        after.pop_ns_max,
        after
            .steal_operations
            .saturating_sub(before.steal_operations),
        after.steal_ns_total.saturating_sub(before.steal_ns_total),
        after.steal_ns_max,
    );
}

fn print_shared(
    scenario: &str,
    sample: usize,
    queue: &str,
    after: QueueLockMetrics,
    before: QueueLockMetrics,
) {
    println!(
        "work_stealing_shared_queue_metrics scenario={scenario} sample={sample} queue={queue} lock_acquisitions={} lock_contended={} lock_wait_ns={} lock_wait_max_ns={} push_ops={} push_critical_ns={} push_critical_max_ns={} pop_ops={} pop_critical_ns={} pop_critical_max_ns={}",
        after.acquisitions.saturating_sub(before.acquisitions),
        after
            .contended_acquisitions
            .saturating_sub(before.contended_acquisitions),
        after.wait_ns_total.saturating_sub(before.wait_ns_total),
        after.wait_ns_max,
        after.push_operations.saturating_sub(before.push_operations),
        after.push_ns_total.saturating_sub(before.push_ns_total),
        after.push_ns_max,
        after.pop_operations.saturating_sub(before.pop_operations),
        after.pop_ns_total.saturating_sub(before.pop_ns_total),
        after.pop_ns_max,
    );
}
