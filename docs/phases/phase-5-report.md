# PHASE REPORT

**Estado:** aprobado explícitamente por el usuario el 2026-12-10. Los gates y la evidencia de esta entrega están en verde.

APROBADO FASE 5: Scheduler one-shot, 2026-12-10 (aprobación explícita en conversación).

1. **Phase:** F5 — Scheduler one-shot.

2. **Objectives:** Corregir los bloqueos del CI de F5 preservando las formas públicas de error; ejecutar los gates completos y benchmarks en GitHub Actions; conservar evidencia verificable. PR #43 continúa siendo de F6.1 y queda fuera de este alcance.

3. **Architecture:** Se conserva el Scheduler existente: selección rotativa de fuentes local, injection, global y stealing; dispatch one-shot a Machine; y políticas independientes del allocator Go-inspired. El hook local ejecuta checks rápidos; `scripts/check.sh`, la suite completa y los benchmarks se ejecutan en CI.

4. **Files created:**
   - `docs/phases/phase-5-report.md`
   - `docs/benchmarks/results/2026-12-10-9cca99d.md`

5. **Files modified:**
   - `.githooks/pre-commit`
   - `.github/workflows/ci.yml`
   - `benches/block_stack_compare/workers.rs`
   - `benches/heap_allocations.rs`
   - `benches/heap_allocations/allocator.rs`
   - `benches/machine_dispatch.rs`
   - `src/machine/join.rs`
   - `src/machine/worker.rs`
   - `src/platform/memory.rs`
   - `src/processor/tests/admission.rs`
   - `src/processor/tests/binding.rs`
   - `src/queue/tests.rs`
   - `src/scheduler/tests.rs`
   - `src/scheduler/tests/f5_2.rs`
   - `src/scheduler/tests/f5_2/publication.rs`
   - `src/scheduler/tests/f5_3/notifications.rs`
   - `src/scheduler/tests/f5_3/stress.rs`
   - `src/scheduler/tests/f5_4.rs`
   - `src/stack/go_inspired/tests/cache_tests.rs`

6. **Features implemented:**
   - Panic and completion-channel failures retain contextual messages through existing `WorkerFailed` variants without changing the public layouts of `MachineError::WorkerPanicked` or `RoutineJoinError::CompletionLost`.
   - The pre-commit hook runs formatting, forbidden-pattern and architecture checks, library Clippy, and focused Machine tests only.
   - A formal GitHub Actions job runs `bash scripts/check.sh`; existing test, benchmark, and artifact jobs remain enabled.

7. **Tests executed:**
   - Local hook, on each of commits `42186f5` and `9cca99d`: `cargo fmt --all -- --check`; `scripts/check-forbidden.sh`; `bash scripts/check-architecture-boundaries.sh`; `cargo clippy --lib --all-features -- -D warnings`; `cargo test --lib --all-features machine::`.
   - GitHub Actions run [48497977454](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/48497977454), SHA `9cca99db4102e6170247ebaf20ef97bbe37043da`: `bash scripts/check.sh`, `cargo test --all-features`, formatting, Clippy, documentation, benchmark builds and executions, and VMA measurements.
   - GitHub Actions run [48498679348](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/48498679348), SHA `b7b78e8b9d95454a7e52e7e3f060ddf19a4fd814`: report commit validation; all 13 jobs passed.
   - Scheduler benchmark: `cargo bench --bench scheduler --no-run` and `cargo bench --bench scheduler`.
   - Stack backend benchmark: `cargo bench --bench stack_backend_integration --no-run` and `cargo bench --bench stack_backend_integration`.
   - Allocator/VMA checks: `cargo bench --bench allocator_tournament --features allocator-benchmark --no-run`; `cargo bench --bench vma_fragmentation --features allocator-benchmark --no-run`; `cargo clippy --bench vma_fragmentation --features allocator-benchmark -- -D warnings`; `cargo bench --bench vma_fragmentation --features allocator-benchmark`.

8. **Test results:** Both local hook invocations passed, with 19 focused Machine tests each. GitHub Actions completed successfully: 13/13 jobs passed, including the formal project gate and complete all-features test suite. Scheduler fairness/source-rotation, stealing, publication and concurrency tests ran as part of the CI suite. No full suite or benchmark was run locally.

9. **Memory considerations:** No Go-inspired allocator internals or allocator policy were changed. The VMA artifact records three repeats at 1,000, 10,000 and 100,000 stacks with 16, 64 and 256 slots per span. At 100,000 stacks, observed VMA deltas were 199,998–200,000 (about two per stack); cleanup returned the mappings to the pre-run baseline.

10. **Performance considerations:** The reproducible scheduler benchmark uses 10 samples per condition, 16 warm-up tasks, 1/2/4 workers and 32/128/512 tasks. Its median throughput, per-sample task-latency percentiles, lock metrics, source counts, CPU and RSS are recorded in [the benchmark result](../benchmarks/results/2026-12-10-9cca99d.md). These are descriptive measurements; no general performance improvement is claimed. The run's raw scheduler, stack-backend and VMA artifacts are preserved with the GitHub Actions run.

11. **Safety review:** Public error variant shapes remain source-compatible; panic and channel-disconnection details use existing error variants. No new `unsafe` code was introduced, and PR #43's checkout and F6.1 implementation were not modified. No PR was created or merged.

12. **Known limitations:** The scheduler benchmark's largest workload is 512 tasks, not one million; no queue-lock contention was observed in its samples. The benchmark is not proof of starvation freedom: the relevant source-rotation and fairness tests provide the functional evidence. These limits are documented; they are not unreported acceptance claims.

13. **Pending work:** No F5 gates remain. Under R-104, a person must tag the closure commit `phase-5-complete`; no tag was created by this work.

14. **Next phase:** F6.1. PR #43 remains incomplete until its separately authorized worker-owned runqueues, worker-side selection/stealing, and remaining acceptance gates are demonstrated; no merge is authorized here.
