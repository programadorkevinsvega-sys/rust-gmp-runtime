# F6.1 — worker-owned dispatch and pump decoupling review

**Target branch:** `chore/f6-1-pr-debt-consolidation`  
**Audited candidate at recording time:** `369e51e19062755a887af6eeaed483ad7f1edd8f`  
**Status:** implementation changes recorded; verification remains open.

## Scope

This audit records the current source-level changes for:
- removal of the duplicate Processor-local runnable queue;
- worker-pool autonomous dispatch independent of a caller-side pump;
- test and benchmark changes so execution is driven by worker notifications and completion handles;
- remaining verification required before C-01/C-02 can be accepted.

It does not assert that the code compiles or that tests/benchmarks pass. CI remediation remains intentionally deferred until the implementation and review work on #46 is complete.

## 1. Processor is a binding resource, not a second scheduler

The production Processor abstraction is now limited to one-to-one worker binding:
- `src/processor/processor.rs`: Processor state is the current native-thread owner; the lease is thread-bound and non-Send.
- `src/processor/processor_pool.rs`: pool creates one binding resource per worker; no local queue capacity.
- `src/processor/mod.rs`: Processor-local queue modules are no longer part of the production module tree.
- Deleted `src/processor/local_queue.rs` and `src/processor/processor/queue_ops.rs`.
- `src/scheduler/construction.rs`: uses `ProcessorPool::new(worker_count)`; capacity is assigned to continuation queue and worker ingress instead.

Replacement tests in Processor modules cover empty pool, host parallelism, stable IDs, exclusive thread binding, release, and cross-thread binding.

Metrics retain the old `local_queue_locks` field empty for compatibility. No production queue is owned or measured by Processor.

## 2. Worker dispatch is enabled without run_until_idle

The prior RunState default prevented workers from selecting work until a caller opened a run window. The current source changes:
- `src/scheduler/scheduler.rs`: RunState defaults to active with an unbounded dispatch budget when Scheduler is constructed.
- `src/scheduler/worker_source.rs`: reservations account for in-flight slots rather than one batch reservation call; unused slots return to the budget while an observation window is active.
- `src/scheduler/admission.rs`: accepted global submissions notify and wake the worker pool directly.
- `src/scheduler/scheduler.rs`: direct `wake_workers()` no longer checks a pump-controlled active bit; `dispatch_one()` is deprecated as a compatibility helper.
- `src/scheduler/pump.rs`: bounded observation restores the autonomous budget and wakes remaining queued work. The pump API is not the mechanism that starts production execution.

The APIs `run_until_idle` and `run_until_shutdown` remain for bounded observation/lifecycle compatibility. Their presence is not evidence that workers depend on them to execute work. The one remaining `run_until_shutdown` test is specifically a shutdown-observer compatibility test, not a dispatcher startup test.

## 3. Tests migrated to the real worker path

The affected tests now publish items and wait on completion handles or explicit state transitions rather than calling `dispatch_one`/`run_until_idle` to initiate execution:
- `src/scheduler/tests.rs`: one-shot execution, yield/resume, and global admission.
- `src/scheduler/tests/waiting.rs` and its stress, migration, shutdown, and panic submodules.
- F5.2 fairness, concurrent publication, duplicate Routine claim, ingress overflow, and shutdown cancellation.
- F5.3 notification/wake, concurrent producer stress, metrics snapshots, and parked-worker behavior.
- F5.4 seeded sequential admission model.

Where queue depth or overflow must be deterministic, the tests hold the worker(s) in-flight with barriers while publishing. They then release workers and join every completion. The exact-once, duplicate-claim, waiting, cancellation, migration, and queue-depth assertions remain; they are not skipped or relaxed.

## 4. Benchmarks migrated off the manual pump

The following benchmark paths were changed to measure the actual worker-run execution:
- `benches/stackful_migration.rs`: worker IDs, migration transitions, per-resume latency, and allocation deltas are captured around real `yield_current()` returns.
- `benches/stackful_ping_pong.rs`: handoff latency is measured around each yield/resume; completion handles synchronize both routines.
- `benches/stackful_suspend_wake.rs`: suspend-to-Waiting, wake-publication time, and wake-to-completion are measured separately.
- `benches/stackful_yield_resume.rs` plus `benches/support/resume_metrics_dispatch.rs` and `resume_metrics/measure.rs`: actual continuation latency is recorded in the routine context; completion handles synchronize samples.
- Per-yield allocator attribution is only made for the single-routine serial gate. Concurrent mode uses process-global allocation counters that overlap across routines, so it explicitly reports them as unattributed rather than manufacturing per-routine values.

These benchmark source edits have not yet been executed on the final candidate SHA.

## 5. Known unresolved risks and acceptance gates

### C-01 — Processor admission and worker-owned runqueues
The duplicate Processor queue is removed and worker ingress remains the admission path. Still required:
- inspect every admission source and producer, including external injection, global queue, continuation re-publication, cancellation, and shutdown drain;
- prove no dormant Processor queue or alternate work store remains in the production call graph;
- validate bounded reservation accounting under concurrent workers, especially at a bounded observation window ending while batches are in flight;
- execute exact-once and queue conservation stress on the final candidate.

### C-02 — pump disconnection
Workers are enabled at construction and direct publication wakes them. Still required:
- prove by call graph and runtime tests that the worker loop is the only production execution engine;
- show `run_until_idle` is merely an optional observer and cannot select/claim/execute work on behalf of workers;
- show yield/wait/wake/continuation publication all progress without pump participation;
- audit shutdown so it stops and joins native workers without relying on a pump thread.

### C-03 — real work stealing and migration
Still OPEN. Do not count Injector-shard draining as a steal. Required evidence separately reports local owner pops, Injector batches/drains, true steal attempts/successes/failures, origin-to-destination continuation migration, runqueue depth time series, fairness, and starvation. Earlier source CI reported zero migration-matrix entries/zero steals in some workloads; this must be resolved with natural contention, never forced alternation or fabricated metrics.

### Remaining gates
- C-04: lock wait, publish/push/pop/steal, wake-to-dispatch causal metrics.
- C-05: lost wakeups, double publish/claim, panic, shutdown, cancellation, race and migration stress.
- C-06: Go-inspired-only runtime isolation and replacement coverage for retired Fixed tests.
- C-07: ABI/unsafe/stack/allocator scale evidence, p50/p95/p99, syscalls and memory accounting.
- C-08: final same-SHA CI and artifacts, after source changes are complete.
- C-09: history reconciliation is integrated; functional review of all restored source paths remains open.

## 6. Final CI ordering

The repository owner explicitly requires fixing CI failures at the end in PR #46. Existing workflow runs may start automatically after branch updates, but they are not being used to close gates or to make piecemeal changes to the CI configuration now. At the final stage:
1. review every current failure and its logs;
2. fix the actual implementation/configuration cause;
3. retain all Go-inspired tests, benchmarks, cardinalities, repetitions, assertions and thresholds;
4. run the complete matrix on one final SHA and inspect all artifacts.

**No F6.1 acceptance gate is closed by this audit.**
