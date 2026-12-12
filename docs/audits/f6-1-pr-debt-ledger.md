# F6.1 — Consolidated PR debt ledger (PR #45)

**Status: tracking specification only. No implementation gate is closed by this document.**

This ledger transfers every explicitly outstanding implementation, verification, and evidence obligation identified in PRs #37, #40, #41, and #43 into one follow-up workstream. The source PRs remain open and unchanged. This PR must not be merged as a substitute for implementing or validating the listed work.

## 1. Governing rules (mandatory)

1. **Production backend:** Go-inspired is the only production backend. All runtime, scheduler, machine, processor, lifecycle, admission, stack, tests, stress tests, benchmarks, and CI gates in this workstream must exercise the Go-inspired production path (StackBackend::production, Routine::new_production, and the public Go-inspired integration/cache APIs where applicable).
2. **Fixed isolation:** Fixed Stack may remain only as explicitly isolated comparison/reference code. No Fixed variant, constructor, allocation/release path, compatibility fallback, test target, or benchmark target may enter production runtime or F6.1 acceptance gates. Do not restore Fixed tests to satisfy coverage.
3. **No duplicated allocator:** Scheduler/worker code must not reimplement Go-inspired allocation, cache, span/slot/pool, retention, refill, release, purge, or accounting policy. Use the Go-inspired backend's supported API. Prove integration by tests and instrumentation, not by a parallel allocator.
4. **No weakened gates:** Do not delete, skip, quarantine, loosen, reduce thresholds, lower cardinality, reduce repetitions, or replace a failing test/benchmark with a weaker check to obtain green CI. If a test is obsolete because it exclusively tested Fixed internals, document why and provide a Go-inspired contract test whenever the underlying production contract still applies.
5. **Real implementation before claims:** Documentation, declarations, compilation, or a green subset of CI do not close a gate. Every acceptance item requires implementation (where missing), execution on the exact final candidate SHA, raw artifacts, and inspection of those artifacts.
6. **No artificial scheduling evidence:** Never force worker alternation, destination selection, migration rates, affinity, or synthetic steals to satisfy a metric. Distinguish injector draining from actual runqueue stealing and actual continuation migration.
7. **No main changes or premature integration:** Work only on the follow-up branch until reviewed. Do not merge #45 or any source PR without explicit authorization and all gates satisfied. Keep #37/#40/#41/#43 open until their remaining work is either completed in this follow-up and its evidence accepted, or explicitly dispositioned with proof.
8. **Reproducibility:** Every benchmark artifact must identify commit SHA, backend, toolchain, kernel, CPU, memory, configuration, sample count, and command/environment. Keep raw samples, not only summaries. Re-run all affected checks after the final code change.

## 2. Debt transferred from PR #37 — resumable stackful lifecycle and ABI

Source: https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/37

PR #37 defines the lifecycle foundation: persistent stack/context, repeated Machine ↔ Routine transfers, typed yield/wait outcomes, exactly-once continuation publication, exclusive permit per resume, wake-before-registration reconciliation, migration without moving the stack, panic containment, and shutdown/cancellation resolution.

### Required implementation and verification

- Trace the complete production path for create → dispatch → yield → Waiting/Pending → wake → republish → claim → resume → completion/cancel/error. Demonstrate that each transition is connected to the actual worker-owned execution path and does not silently return to a central pump.
- Prove exactly-once publication and claim under concurrent wake, duplicate wake, wake-before-park, registration races, cancellation, shutdown, and competing workers. No lost wakeup, duplicate execution, double claim, stale permit, or stranded continuation.
- Prove stack address and ownership remain valid through repeated resume and cross-worker migration; validate pointer provenance, aliasing, lifetime, lease ownership, and exclusive execution permit.
- Complete the manual Linux x86_64/System V AMD64 ABI and unsafe audit against the final implementation, including callee-saved state, x87, MXCSR, Direction Flag, red-zone integrity, stack alignment, return path, panic/trampoline behavior, and validity across migration. Keep the audit tied to exact source locations and final SHA.
- Re-run stress for repeated yield/resume, waiting/wake, panic, cancellation, shutdown, and migration on the production backend. Include race-focused repetitions and evidence for each path.
- Reconfirm non-terminal resume allocation behavior with independent processes and per-stage/per-worker attribution. Any allocation must be explained and either eliminated or explicitly accepted with measured impact; do not infer zero allocations from an unrelated benchmark.
- Reconfirm shutdown memory behavior: active stacks, retained/free slots, virtual reservations, RSS/PSS and allocator heap/arena accounting. Distinguish runtime stack mappings from process allocator residuals; do not claim RSS is reclaimed merely because stack reservations reach zero.

### Required evidence

- ABI/unsafe audit report with exact source references and signed-off checklist.
- Tests and stress results from the final SHA.
- Allocation calls, bytes, reallocations and syscall evidence for non-terminal resumes; three independent process samples.
- p50/p95/p99 resume/yield latency and CPU cost.
- Memory-cycle raw data and post-shutdown accounting, including the effect of default trim, pressure trim and any explicit libc trim.
- Exact CI run and downloadable artifacts.

## 3. Debt transferred from PR #40 — memory, VMA, allocator and cardinality evidence

Source: https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/40

PR #40 adds large-scale memory/VMA inventories, stack-span classification, repeated one-million-routine lifecycle cycles, allocation attribution, migration/work-stealing measurements, and reclamation APIs. Its historical evidence is tied to the commits and artifacts stated in that PR body; it must not be presented as evidence for a later SHA.

### Required implementation and verification

- Re-run the three-cycle one-million-routine lifecycle/memory campaign on the final candidate SHA, preserving raw inventories at creation, suspension, resume, shutdown, default trim, pressure trim, and any separately measured libc trim.
- Preserve complete VMA inventories and classify Go-inspired stack-span guard/inaccessible reservations separately from usable/retained stack pages. Report added/removed/resized mappings and attribute virtual/RSS/PSS deltas.
- Report RSS, PSS, anonymous RSS, Pss_Anon/Pss_File/Pss_Shmem, private/shared clean/dirty, swap, VmSize, and glibc mallinfo2 arena/allocated/free/mmapped values at each phase. Keep runtime allocation counters distinct from libc accounting.
- Resolve remaining anonymous mapping attribution: instrument ownership or explicitly mark each unclassified category with a bounded explanation and acceptance decision. Never assign anonymous memory to a subsystem without evidence.
- Re-run suspended continuation cardinalities: 1k, 10k, 50k, 100k, 500k and 1M. Record successful Waiting state, resumed count, worker count, memory, VMA count, latency, failures, and shutdown reclamation.
- Re-run allocation attribution with setup excluded and snapshot self-counting suppressed. Per-stage/per-worker calls, bytes and reallocations must reconcile exactly with global allocator counters; fail on mismatch.
- Validate Go-inspired stack-size, retention, coordinated purge and reserved-span-range APIs, including reclamation regression tests and concurrency.
- Validate VMA admission budget dynamically: per-stack VMA cost, safety margin, refresh behavior, pending reservations during syscalls, snapshot concurrency, failed reads/retry, and simultaneous admission without over-reservation.
- Retain Go-inspired contract coverage for guard pages, alignment, usable/reserved size, invalid dimensions, foreign-cache release fallback, VMA rejection without leaked spans/leases/accounting, refill/reuse/flush/cache migration, failed span release and recovery, trim/retention, concurrent snapshots, and protection/cleanup failure injection (mprotect/munmap) where the current test seam supports it.

### Required evidence

- Three raw one-million-routine memory-cycle artifact sets.
- Raw VMA inventories and a machine-readable classification/delta report.
- Full cardinality matrix with raw samples and environment metadata.
- Allocation reconciliation report and failure-on-mismatch CI result.
- VMA/admission and allocator contract test results from the final SHA.
- Documented, evidence-based disposition for every remaining unclassified mapping or untested failure mode.

## 4. Debt transferred from PR #41 — wakeup, runqueue performance and stealing

Source: https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/41

PR #41 explicitly leaves open the transition from pump selection and mutex-backed queues to worker-owned runqueues, true worker-executed stealing, lock/notification attribution, and performance validation.

### Required implementation and verification

- Replace central pump selection with worker-owned runqueues and a genuine owner-local fast path. External publication must be separate from owner-local push/pop; the owner fast path must not acquire a global queue mutex.
- Implement work stealing performed by workers, with exclusive claim/transfer semantics. Instrument and distinguish successful steals, failed victim probes, injector drains, and ordinary local dispatch.
- Prove publication ordering and atomicity. Measure lock wait separately from push/pop/steal duration, wake notification-to-dispatch latency, park duration, and spin time.
- Validate the wake-before-park protocol using the same synchronization protocol for publication and final park. Stress duplicate notification, missed notification, contention, shutdown and worker exit.
- Compare spin budgets 0/32/128 (or the exact configured candidates retained by the implementation) in three independent samples. Report p50/p95/p99, throughput, CPU-seconds and spin-waste. Keep default spinning at zero unless evidence supports another default.
- Execute and audit ping-pong, balanced, skewed 90/10, burst 100/0 and migration workloads on the same final commit. Include queue depth time series and worker distribution.
- Re-run real Waiting cardinalities 1k/10k/50k/100k/500k/1M, non-terminal allocation calls/bytes/reallocations in three independent processes, and prove no mmap/mprotect during measured resume.
- Stress no loss, duplication, double claim, lost wakeup, races, starvation/fairness, context corruption, migration and shutdown.

### Required evidence

- Raw benchmark artifacts for each configuration and independent repetition.
- Per-worker dispatches, execution time, queue depth/high-water mark, park/spin counters, steal attempts/successes/failures and stolen item counts.
- Lock-wait vs queue operation timing and notification-to-dispatch latency.
- Fairness/starvation report, including periods where backlog is available and a worker is idle.
- CPU cost and latency comparison across spin configurations.

## 5. Debt transferred from PR #43 — worker-owned dispatch and complete pump removal

Source: https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/43

PR #43 moves publication into worker-partitioned injectors and removes Fixed from runtime types, but its own description lists outstanding work. The follow-up must complete the architecture, not merely preserve the current injector sharding.

### Required implementation and verification

- Complete worker-side source selection for every admission source. No central component may choose a destination or be required to drive dispatch.
- Replace Processor::queue / LocalQueue based on WorkQueue + Mutex with an owner-local runqueue fast path and a distinct external/injection path. Preserve cross-worker publication without reintroducing a global injector or global mutex.
- Move the complete Yielded/Waiting/wake/republication/claim/finalization lifecycle into worker execution. Prove all terminal and non-terminal outcomes are processed correctly.
- Remove run_until_idle, run_until_shutdown and take_next_work as execution engines. If any similarly named pump path remains for diagnostics or compatibility, it must not be reachable as a production dispatch driver; prove this with call-graph/code-path tests or equivalent static checks.
- Preserve the last executing Machine/worker as origin metadata independently from the next worker that claims the continuation. This is telemetry only, not a scheduling affinity constraint.
- Validate independent injector shards and cross-shard draining under worker contention. A failed notification may roll back only the WorkItem published to that shard; it must not clear or discard unrelated work.
- Demonstrate natural distribution, real stealing and actual continuation migration. Report per-worker dispatches and execution nanoseconds, origin→destination migration matrix, runqueue depth/high-water mark, steal attempts/success/failures and stolen item counts.
- Exercise balanced, 90/10 and 100/0 load patterns. Report distribution imbalance over time and fairness. No artificial alternation, forced destinations, minimum migration percentage, or manufactured steal success.
- Verify stack address, CPU context, continuation state, ownership/lease and exclusive permit after each real migration.
- Audit all tests and benchmarks removed or unregistered by #43. Restore every production-relevant contract as a Go-inspired test/benchmark. Keep only tests that exclusively exercised Fixed internals out of production gates, and document that exclusion. In particular, retain VMA parser/admission tests, Go-inspired allocator contract/recovery tests, and production backend integration coverage.
- Audit Cargo benchmark declarations and workflow references together: every registered target must exist, every required campaign must run, and no required campaign may silently disappear when a target is removed. The removal of nonexistent legacy benchmark targets is not evidence that their required production campaigns have been replaced.
- Validate the actual call graph and imports so production runtime, Routine, Scheduler, Machine and Processor cannot reach Fixed allocation or dispatch paths.

### Required evidence

- Architecture/call-graph audit proving the pump is no longer the execution engine.
- Tests proving worker-owned local dispatch, external injection, cross-worker stealing and continuation migration.
- Per-worker raw distribution, steal and migration artifacts for balanced/90/10/100/0 loads.
- Test/benchmark coverage migration matrix: each removed legacy target mapped to either (a) a Go-inspired replacement with test evidence, or (b) a justified Fixed-only exclusion.
- Final CI run and artifact audit on the exact candidate SHA.

## 6. CI and release-quality gates

- One canonical prepare-release per candidate SHA; all downstream consumers download and use its exact verified binaries. No redundant rebuild in consumer jobs.
- Build all required production configurations once; run independent test/benchmark matrices in parallel where safe.
- Concurrency cancellation may supersede only older runs for the same event/branch/SHA policy; do not create a state where a required PR run is pending with zero jobs or downstream consumers are skipped without a clear upstream failure.
- Validate workflow syntax with actionlint; formatting with cargo fmt --check; docs with cargo doc; lint with cargo clippy; tests with the full required feature/configuration matrix.
- Every consumer must prove it downloaded the artifact produced by prepare-release for the same SHA and executed the intended binary. Preserve job summaries and artifacts.
- CI success means only that executed jobs passed. It does not close unexecuted campaigns, missing artifacts, architectural call-graph requirements, or manual ABI audit.

## 7. Closure protocol and debt disposition

Maintain a checklist/status table in this PR and update it only with evidence:

| Source | Debt domain | Required proof | Closure status |
|---|---|---|---|
| #37 | Lifecycle, wake/resume, migration, panic/shutdown | Production-path stress and exact-once/race evidence | OPEN |
| #37 | ABI/unsafe/context integrity | Manual audit + ABI regression tests on final SHA | OPEN |
| #37 | Resume allocations and shutdown memory | Independent allocation samples + memory cycles | OPEN |
| #40 | VMA, RSS/PSS, cardinality, reclamation | Raw inventories, full matrix and audited artifacts | OPEN |
| #40 | Allocation attribution | Exact per-stage/per-worker reconciliation | OPEN |
| #41 | Owner runqueues, wake protocol, stealing | Worker-owned implementation and race/fairness tests | OPEN |
| #41 | Latency/CPU/spinning | Repeated comparable benchmarks and raw artifacts | OPEN |
| #43 | Pump disconnection and worker-owned lifecycle | Call-graph proof + end-to-end worker tests | OPEN |
| #43 | Natural distribution and migration | Per-worker time series, real steals and origin→destination matrix | OPEN |
| #43 | Removed coverage and benchmark campaigns | Complete replacement/exclusion matrix + CI artifacts | OPEN |
| CI | Single prepare-release and artifact reuse | Same-SHA producer/consumer evidence | OPEN |

A row may move from OPEN only when:
1. The implementation exists on the candidate branch.
2. The relevant test/benchmark is enabled in CI and actually ran.
3. The result is tied to the exact final candidate SHA.
4. Raw artifacts are retained and inspected.
5. Any failure is fixed without weakening the test or acceptance threshold.
6. The evidence and disposition are recorded in this PR.

**Final rule:** no source PR is considered complete merely because its remaining debt is listed here. No PR is merged and no F6.1 gate is declared closed until all applicable rows are implemented, independently verified, and explicitly accepted. F6.2/F6.3 work must not begin while F6.1 gates remain open.
