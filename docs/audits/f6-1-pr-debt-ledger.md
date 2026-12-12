# F6.1 — Consolidated PR debt ledger (PR #46)

**Status: tracking specification only. No implementation gate is closed by this document.**

This ledger transfers every explicitly outstanding implementation, verification, and evidence obligation identified in PRs #37, #40, #41, and #43 into one follow-up workstream. The source PRs remain open and unchanged. This PR must not be merged as a substitute for implementing or validating the listed work.

## 1. Governing rules (mandatory)

1. **Production backend:** Go-inspired is the only production backend. All runtime, scheduler, machine, processor, lifecycle, admission, stack, tests, stress tests, benchmarks, and CI gates in this workstream must exercise the Go-inspired production path (StackBackend::production, Routine::new_production, and the public Go-inspired integration/cache APIs where applicable).
2. **Fixed isolation:** Fixed Stack may remain only as explicitly isolated comparison/reference code. No Fixed variant, constructor, allocation/release path, compatibility fallback, test target, or benchmark target may enter production runtime or F6.1 acceptance gates. Do not restore Fixed tests to satisfy coverage.
3. **No duplicated allocator:** Scheduler/worker code must not reimplement Go-inspired allocation, cache, span/slot/pool, retention, refill, release, purge, or accounting policy. Use the Go-inspired backend's supported API. Prove integration by tests and instrumentation, not by a parallel allocator.
4. **No weakened gates:** Do not delete, skip, quarantine, loosen, reduce thresholds, lower cardinality, reduce repetitions, or replace a failing test/benchmark with a weaker check to obtain green CI. If a test is obsolete because it exclusively tested Fixed internals, document why and provide a Go-inspired contract test whenever the underlying production contract still applies.
5. **Real implementation before claims:** Documentation, declarations, compilation, or a green subset of CI do not close a gate. Every acceptance item requires implementation (where missing), execution on the exact final candidate SHA, raw artifacts, and inspection of those artifacts.
6. **No artificial scheduling evidence:** Never force worker alternation, destination selection, migration rates, affinity, or synthetic steals to satisfy a metric. Distinguish injector draining from actual runqueue stealing and actual continuation migration.
7. **No main changes or premature integration:** Work only on the follow-up branch until reviewed. Do not merge #46 or any source PR without explicit authorization and all gates satisfied. Keep #37/#40/#41/#43 open until their remaining work is either completed in this follow-up and its evidence accepted, or explicitly dispositioned with proof.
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


---

# Appendix A — Original PR descriptions preserved verbatim

The following sections preserve the complete PR descriptions as retrieved from GitHub at the time this ledger was expanded. They are snapshots of the source PR bodies, not rewritten summaries. Historical validation claims remain historical and do not prove the same result on this follow-up branch.

## A.1 Original PR #37 description

## F6.1 — contexto stackful reanudable e integración con Scheduler

### Implementación en esta rama

- Contexto CPU reanudable con frame estable y stack persistente.
- Transferencias repetidas Machine ↔ Routine; yield/wait devuelven outcomes tipados al Scheduler.
- Continuaciones republicadas exactamente una vez y permisos exclusivos nuevos en cada reanudación.
- Waiting/wake con reconciliación wake-before-registration y protección contra lost wakeups.
- Migración entre Machines/workers sin mover el stack ni compartir referencias mutables.
- Panic capturado dentro del trampoline; shutdown/cancelación resuelven continuaciones pendientes.
- Benchmark stackful específico: `benches/stackful_yield_resume.rs`.
- Benchmark de cardinalidad stackful real: `benches/stackful_suspension_scale.rs`.
- Auditoría manual Linux/AMD64 y pruebas reales x87/MXCSR, DF y red zone.

### Validación integrada sobre el candidato stack F6.1

La validación final se ejecutó sobre la rama apilada de F6.1 en el commit `dff0ef9fc00c26ca838824d6269a2eff049d329f`:

- Runtime CI: success.
- Rust/Go diagnostics: success, sin afirmar equivalencia global de throughput.
- Scheduler cardinality audit: success.
- 1.000.000 de continuaciones stackful realmente Waiting y 1.000.000 reanudadas con cuatro workers.
- Tres procesos independientes de 1.024 rutinas × 32 yields: cero allocations, cero bytes y cero reallocations en reanudaciones no terminales.
- 101 muestras batch de yield/resume; p50/p95/p99 publicados.
- Stress de migración repetido tres veces.
- Auditoría manual de ABI/unsafe completada para Linux x86_64/System V AMD64.

### Jerarquía de integración actual

- PR #38 está **merged dentro de esta rama**: API de política de memoria, purge/reclamación y pruebas/documentación asociadas.
- PR #39 está **merged dentro de esta rama**: atribución de asignaciones por worker/etapa y gate de cero allocations no terminales.
- PR #40 es la rama hija de evidencia completa y ahora tiene como base el HEAD actual de esta PR. Su commit de integración conserva ambas historias.
- PR #41 depende de #40; debe incorporar el HEAD actualizado de #40 antes de cerrar su CI.
- No fusionar esta PR a `main` hasta que #40 y #41 estén validadas y la evidencia F6.1 esté auditada.

### Resultado de memoria a 1M

Tras shutdown y pressure trim, la reserva virtual del stack allocator y los slots libres llegan a cero. RSS permanece en aproximadamente 1,20 GiB hasta `malloc_trim(0)`, que lo reduce a 18,6 MiB. La evidencia atribuye el residual al heap/arenas del allocator de proceso, no a stacks vivos. No se invoca `malloc_trim` automáticamente en el camino caliente. MADV_COLD/PAGEOUT siguen deshabilitados y MADV_DONTNEED sigue prohibido para continuaciones vivas.

### Evidencia consolidada

- `docs/benchmarks/results/2026-12-08-f6-1-stackful-final-evidence.md`
- `docs/audits/f6-1-resumable-abi-unsafe-audit.md`
- `docs/decisions/013-resumable-context-switching.md`

**Estado:** mantener Draft hasta que el CI del commit de documentación finalice y las dependencias #38/#39 sean revisadas e integradas. No iniciar F6.2/F6.3 ni mergear parcialmente F6.1.

## A.2 Original PR #40 description

## F6.1 evidence completion — stacked on allocation instrumentation

This draft extends the Go-inspired production backend validation without changing backend selection or merging any existing PR.

### Implemented in this branch
- Dedicated three-cycle, one-million-routine stackful lifecycle benchmark with separate creation, suspension, resume, shutdown, default trim, pressure trim and libc trim timings.
- Process RSS/PSS, Anonymous RSS, Pss_Anon/Pss_File/Pss_Shmem, private/shared clean/dirty, swap, VmSize and glibc mallinfo2 arena/allocated/free/mmapped accounting at each memory phase.
- Complete per-VMA TSV inventories with address range, permissions, backing identity, size, RSS/PSS, anonymous/private/shared accounting and swap.
- Exact Go-inspired stack-span address ranges classify stack guard/inaccessible reservations versus usable/retained stack pages. VMA comparisons are streaming and bounded-memory, with added/removed/resized ranges and net virtual/RSS/PSS attribution.
- CI job preserves all raw VMA inventories from three one-million-routine memory cycles.
- Suspended-continuation cardinality matrix includes 1k, 10k, 50k, 100k, 500k and 1M.
- Repeated stackful migration benchmark records worker distribution, actual worker changes, same-worker resumes, per-dispatch latency, allocations/bytes/reallocations and scheduler steal probes.
- Existing work-stealing benchmark now runs on Go-inspired production stacks and reports attempts, successful transfers, failed victim probes and worker distribution across skewed local-queue scenarios; three independent CI attempts.
- Yield/resume sample reports include process CPU ticks, CPU nanoseconds, effective core utilization, throughput, per-dispatch/per-resume latency and allocation attribution.
- Allocation attribution now resets after benchmark setup, suppresses snapshot self-counting, and fails unless per-stage/per-worker calls, bytes and reallocations exactly reconcile with global allocator counters.
- Public stack-size, retention, coordinated purge and reserved-span-range APIs with reclamation regression tests.
- Scheduler exposes cumulative steal-attempt/success/failure counters in metrics snapshots.

### Attribution boundary
Named heap, file-backed mappings, native thread stacks and Go-inspired stack-span VMAs are classified directly. Other anonymous mappings remain explicitly labelled unclassified; the benchmark does not falsely split glibc arenas from runtime metadata without allocator address ownership. glibc mallinfo2 accounting and runtime allocation-stage counters are reported separately. The stackful continuation benchmark distinguishes worker reassignment from actual local-queue work stealing.

### Acceptance remains gated
Keep this PR Draft. Do not merge until the latest CI passes, all raw artifacts are inspected, the three one-million-routine memory cycles complete, allocation-stage reconciliation is exact, and remaining anonymous mapping attribution is either instrumented or explicitly accepted. A green build alone does not close F6.1.

### Base-branch reconciliation

The current head contains a two-parent integration commit `18a027748e70ea95ebef6921430617a01d29679d` whose first parent is the previous evidence-audit head and whose second parent is the current F6.1 parent branch (#37). This preserves the complete #37/#38/#39 ancestry. The merge tree retains the VMA-rich #40 memory audit, adds the #38 reclamation regression coverage and ADR/docs, and restores benchmarked mmap/mprotect/munmap timing plus the 1 MiB post-warmup growth gate. CI must validate this integrated tree before merge.

### Audited evidence — integrated code commit `f47c0ff6088a00f1690608837a0a8b104b889ea3`

- Pull-request CI run [48409691831](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/48409691831): **30/30 jobs successful**.
- The `stackful-memory-vma-audit` artifact preserves all three cycles' raw VMA inventories. Waiting snapshots contain 2,000,055 / 2,000,054 / 2,000,054 VMAs in cycles 1 / 2 / 3: each has exactly 1,000,000 guard/inaccessible and 1,000,000 usable stack mappings; the remaining 55 / 54 / 54 are non-stack VMAs.
- After shutdown, default trim leaves 64 free slots in one span; pressure trim releases the span and removes all stack VMAs (175 total VMAs before purge, 47 after pressure trim).
- After explicit `malloc_trim(0)`, RSS/PSS are 19,640/17,919 KiB, 19,648/17,927 KiB and 19,664/17,943 KiB across cycles 1–3. The cycle-2-to-3 growth is +16 KiB RSS/PSS and +8 KiB VmSize.
- The one-time cycle-1-to-2 VmSize increase (+131,620 KiB) is now attributed by per-VMA inventory and `mallinfo2` to libc heap/arena growth, not retained Go-inspired stack mappings. The full breakdown is recorded in `docs/benchmarks/f6-1-memory-reclamation.md`.

The latest documentation/workflow-only commits are being revalidated separately; the above benchmark artifact is tied to the stated code commit and is not misrepresented as an artifact from a later SHA.

## A.3 Original PR #41 description

## Objetivo

Optimizar de punta a punta el ciclo suspend → publish → wake → resume del backend Go-inspired de producción. Fixed Stack permanece disponible exclusivamente para comparación.

## Base

- Rama creada desde el head del PR #40, nunca desde `main`.
- Base del PR: `feat/f6-1-complete-evidence-audit`.
- No mergear ni cerrar esta etapa hasta que todos los gates estén implementados y validados.

## Implementado en esta rama hasta ahora

- ADR 014 define los límites de ownership G-P-M, las colas locales, el robo, spinning y los criterios de aceptación.
- Se corrigió un error heredado de compilación en `GoInspiredStackManager::allocate_cached` (estado `LOCAL_FREE`).
- Se añadió un camino de recepción con spinning acotado y configurable por `RUST_GMP_WORKER_SPIN_ITERATIONS`; el default es cero.
- La espera final usa el mismo mutex/protocolo Condvar que la publicación, para cerrar el intervalo wake-before-park.
- Se añadieron contadores por canal para intentos de spin, hits, park calls, tiempo acumulado en park y notificaciones; el worker los emite al cerrar.
- Se añadieron pruebas del camino spin y un stress de 10.000 mensajes para detectar pérdida/duplicación.
- Se añadió benchmark de ping-pong stackful de dos rutinas con p50/p95/p99, throughput y tiempo total.
- CI compara presupuestos de spin 0/32/128 en tres muestras independientes.
- Se amplió el benchmark de work-stealing para incluir carga equilibrada, skew 90/10 y ráfagas 100/0.
- El benchmark yield/resume ahora falla si observa llamadas mmap o mprotect durante la fase medida de reanudaciones.

## Gates que siguen abiertos — no declarar completado

1. Sustituir el pump centralizado por run queues realmente propiedad de worker y fast path de propietario; el diseño actual aún selecciona desde el pump y las colas tienen Mutex.
2. Work-stealing ejecutado por workers, con transferencia/claim exclusivo y pruebas de fairness/starvation.
3. Medición desglosada de lock wait vs push/pop/steal, publicación atómica/orden de memoria y latencia de notificación hasta comienzo de dispatch. Los contadores de park/spin no bastan por sí solos para cerrar esta atribución.
4. Demostrar que el spinning reduce p50/p95/p99 sin CPU waste inaceptable, comparando 0/32/128 con evidencia cruda.
5. Ping-pong, carga equilibrada, ráfagas y migraciones ejecutados y auditados sobre el mismo commit.
6. Cardinalidad real de continuaciones Waiting: 1k, 10k, 50k, 100k, 500k y 1M.
7. Cero asignaciones, bytes y reallocations no terminales, en tres procesos independientes.
8. Cero mmap/mprotect en resume, comprobado por contadores de syscalls del allocator durante la fase medida.
9. Pruebas de ausencia de pérdida, duplicación, doble claim, lost wakeup, carreras, starvation y corrupción de contexto/stack durante migraciones y shutdown.
10. Comparación final de throughput, tiempo total, p50/p95/p99, CPU-seconds y spin-waste con artifacts completos y reproducibles.

## Criterio de cierre

**Draft / no merge.** No se acepta cerrar el PR con documentación, compilación o CI verde solamente. Cada gate anterior debe estar implementado, ejecutado en el commit final y respaldado por artifacts auditados. El backend Go-inspired continúa siendo el único backend de producción; no duplicar ni modificar su allocator para resolver problemas del Scheduler.

## A.4 Original PR #43 description

## Objetivo

Primera entrega ejecutable de la migración hacia scheduling propiedad de workers para el backend Go-inspired de producción.

## Cambios implementados en esta rama

- Se añadió publicación de rutinas y continuaciones sin un MachineId elegido por Scheduler.
- **El ingreso está particionado por worker:** `MachineManager` crea un shard de `WorkerInjector` independiente por worker; cada handle publica exclusivamente en su shard.
- Todos los workers pueden drenar cualquier shard mediante un sondeo rotativo, por lo que el worker elegido para publicar/notificar es solo un wake hint y no impone afinidad de ejecución.
- `notify_target_and_peer()` despierta tanto al worker de referencia como a un peer, permitiendo que el peer consuma el shard mientras el destino está ocupado.
- Si una publicación no puede notificarse, se elimina únicamente el WorkItem correspondiente del shard publicador; no se vacían ni descartan shards ajenos.
- No existe un Injector global ni un Mutex global de ingreso. Cada shard tiene su propio `Mutex<VecDeque<WorkItem>>`; el fast path de la deque local propietaria sigue sin Mutex.
- Scheduler dejó de calcular y pasar un destino a cada dispatch.
- Se añadió prueba unitaria de shards independientes y drenaje cruzado, más una prueba de integración que bloquea al ejecutor inicial y exige que un peer ejecute trabajo publicado en su shard.
- El runtime expone exclusivamente Go-inspired. Fixed no es una variante de `StackBackend` ni tiene rutas en Routine, Scheduler, Machine o Processor; sus tests y benchmarks heredados no se registran en esta rama.

## Estado de la discrepancia ADR 014

La discrepancia del Injector global queda corregida en el código de esta rama y recogida en ADR 014 y en `odd/tasks/pr43-worker-owned-f6-1.md`. La prueba CI del SHA actual y la medición de lock wait/distribución siguen pendientes; no se declara aceptada la fase hasta inspeccionar esa evidencia.

## Gates que siguen abiertos — PR Draft, no merge

1. Completar la selección de origen en el ciclo de workers para todas las fuentes de admisión y comprobar que no se reintroduce selección central.
2. Reemplazar `Processor::queue/LocalQueue` basado en `WorkQueue+Mutex` por una runqueue con fast path del propietario y entrada externa separada.
3. Mover el tratamiento completo de Yielded/Waiting/wake/re-publicación/claim/finalización fuera del pump.
4. Retirar `run_until_idle`, `run_until_shutdown` y `take_next_work` como motor de ejecución.
5. Completar pruebas y stress de exactly-once, wake-before-park, doble claim, stealing, migración, fairness 90/10 y 100/0, starvation y shutdown.
6. Completar métricas por worker y desglose de push/pop/steal/lock-wait, junto con benchmarks y artefactos.
7. Ejecutar CI completa y auditar todos los artefactos del commit final.

## Gate adicional obligatorio: distribución y migración naturales

La aceptación de F6.1 también exige evidencia por worker de:

- **Distribución:** dispatches y tiempo efectivo de ejecución por worker.
- **Work stealing:** steals exitosos, fallidos y cantidad de trabajo obtenido; distinguirlos del drenaje de Injector.
- **Migración:** worker de origen y destino de cada continuación stackful en cada reanudación.
- **Balanceo:** desviación entre workers y evolución temporal de las colas/runqueues.
- **Equidad:** demostrar que ningún worker queda sistemáticamente sin trabajo mientras exista backlog robable.
- **Saturación:** pruebas separadas con cargas equilibradas, skew 90/10 y ráfagas 100/0.
- **Afinidad:** ninguna política artificial que fuerce destinos, alternancia o migraciones; la ejecución debe distribuirse naturalmente y cualquier worker disponible debe poder consumir continuaciones.
- **Integridad:** pila, punteros, contexto de CPU, estado, ownership/lease y permiso exclusivo válidos después de migrar.

La tasa mínima de migración del 12,5 % no demuestra por sí sola distribución ni balanceo. No se permite reducir umbrales ni fabricar migraciones para hacer pasar CI. Los resultados deben separar trabajo local, drenaje de Injector y stealing real, e incluir muestras crudas y artefactos por worker. Estos gates permanecen abiertos hasta su validación en CI.

Documentación detallada: `odd/tasks/pr43-worker-owned-f6-1.md` y `docs/decisions/014-worker-local-dispatch-and-wakeup.md`.

## Implementation work underway — natural distribution and continuation accounting

The current implementation preserves the last executing Machine ID on yielded/waiting `WorkItem` continuations and carries it independently from the next dispatch target. Worker snapshots now expose execution nanoseconds, a destination-by-origin migration matrix, runqueue current depth/high-water mark, per-worker steal attempts/successes/failures and individual stolen item counts. The work-stealing benchmark records a time series of worker runqueue depths and dispatch imbalance (standard deviation/CV), and exercises balanced, 90/10 and 100/0 loads. The stackful migration test compares the observed thread sequence of one routine against the exact origin→destination matrix while checking stack address and terminal routine state.

These are implementation changes and stricter acceptance checks, not a claim that the gates have passed. CI must compile, format and execute the new tests/benchmarks; any failures are to be fixed without weakening the gates. Backend under test remains Go-inspired production. No Fixed Stack test or benchmark target is registered.

**Fast-path constraint:** runqueue depth telemetry now reads the owner-local length plus an atomic shared-stealable depth counter. It does not acquire the stealable queue mutex merely to measure depth; mutex acquisition remains confined to publication/steal/reclaim operations. The benchmark's timeline is diagnostic sampling, not a scheduler destination policy.

## Stack backend isolation update

- `StackBackend` and `StackLease` now represent Go-inspired only; the Fixed variant, constructor, allocation branch, release branch, and runtime rejection error were removed.
- Routine, Scheduler, Machine, Processor, and runtime metrics no longer have a Fixed backend path.
- Fixed allocator source is retained, but its standalone tests and allocator benchmark targets are no longer registered or executed. The runtime integration and heap-allocation benchmarks exercise Go-inspired only.
- Go-inspired contract/recovery coverage now includes real backend-level test seams for one-shot `mprotect` and `munmap` failures (both gated by `cfg(test)`; no production API or runtime overhead).
- The recovery test forces protection failure on a fresh slot, verifies quarantine and active-stack accounting, preserves a pre-existing live lease, then forces a cleanup failure and proves the span reservation/accounting are restored before a successful retry.
- Span reclamation now subtracts reclaimed quarantined slots from the current quarantine gauge.
- This replaces the missing failure-injection coverage without claiming that every internal detail of the removed Fixed allocator's VMA state machine is identical. CI for the new HEAD is still required; no gate is closed.

No test or benchmark calls the legacy allocator's allocation/release API. The only stack backend represented by runtime types is Go-inspired. CI execution and result/artifact inspection remain mandatory.


---

# Appendix B — Implementation, verification and ADR disposition audit (#40, #41, #43)

**Audit rule:** the original PR descriptions in Appendix A remain verbatim. This appendix does not rewrite them. It classifies their claims using the source PR bodies, changed-file inventories, ADRs, PR discussion and Actions records retrieved for this audit. “Implemented” means code/docs are present in the cited source branch; “verified” means an execution is tied to the exact SHA and its result is known. Historical success is never promoted to proof for a later SHA.

## B.1 PR #40 — memory/VMA/cardinality and allocator evidence

Source branch: `feat/f6-1-complete-evidence-audit`  
Audited head: `f6fdb05491b95c67b6d66bc0c08595cfa5dcac88`  
Base: PR #37, `feat/f6-1-resumable-routines`.

### Implemented in the PR #40 tree

- Three-cycle, one-million-routine Go-inspired lifecycle/memory benchmark with creation, suspension, resume, shutdown, default trim, pressure trim and explicit libc trim phases.
- Process memory reporting: RSS/PSS, Anonymous RSS, Pss_Anon/Pss_File/Pss_Shmem, private/shared clean/dirty, swap, VmSize and glibc `mallinfo2` arena/allocated/free/mmapped.
- Per-VMA TSV inventory and streaming/bounded-memory range comparison, including added/removed/resized mappings and virtual/RSS/PSS deltas.
- Classification of Go-inspired guard/inaccessible stack reservations versus usable stack mappings.
- Suspended continuation cardinality matrix 1k, 10k, 50k, 100k, 500k and 1M.
- Repeated stackful migration and work-stealing measurements, including worker distribution, actual worker changes, same-worker resumes, latency, allocations/bytes/reallocations, steal probes and three independent steal attempts.
- Yield/resume CPU and allocation reports; allocation-stage/per-worker reconciliation against global counters with snapshot self-counting suppressed.
- Public stack-size, retention, coordinated purge and reserved-span-range APIs; reclamation regression coverage.
- Scheduler cumulative steal-attempt/success/failure metrics.
- CI workflow additions for migration, stealing and the three-cycle memory/VMA audit.

### Verified historical evidence — preserve exact scope

1. Integrated code commit: `f47c0ff6088a00f1690608837a0a8b104b889ea3`.
2. CI run [48409691831](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/48409691831): the PR body reports 30/30 jobs successful for that integrated commit.
3. The associated `stackful-memory-vma-audit` artifact was reported to contain all three raw inventories. Waiting snapshots: 2,000,055 / 2,000,054 / 2,000,054 VMAs; exactly 1,000,000 guard/inaccessible plus 1,000,000 usable stack mappings per cycle.
4. After shutdown, default trim retained 64 free slots in one span; pressure trim released the span and removed all Go-inspired stack VMAs (175 mappings before purge, 47 after pressure trim).
5. After `malloc_trim(0)`, reported RSS/PSS: 19,640/17,919 KiB; 19,648/17,927 KiB; 19,664/17,943 KiB for cycles 1–3. Cycle 2→3 growth: +16 KiB RSS/PSS and +8 KiB VmSize.
6. The one-time cycle 1→2 VmSize increase (+131,620 KiB) was attributed in the PR body to libc heap/arena growth using per-VMA inventory and `mallinfo2`, not retained Go-inspired stack mappings.
7. The current audited PR #40 head `f6fdb054...` has three completed successful workflow runs: Rust vs Go comparison `48411597836`, Runtime CI `48411597913`, Scheduler cardinality `48411598011`.

**Important qualification:** item 2–6 are historical evidence tied to `f47c0ff...` and its artifact, not a claim that those raw files were re-downloaded and independently re-parsed in this follow-up audit. The three successful runs on `f6fdb054...` establish workflow success for that SHA, but do not by themselves prove that every artifact was inspected or that every campaign's numerical acceptance criteria passed.

### Still open / must be revalidated on the final candidate

- Re-run the three full one-million-routine cycles and preserve all phase snapshots and raw VMA inventories on the final candidate SHA.
- Re-run all six suspended-continuation cardinalities and inspect actual Waiting/resumed counts, worker distribution, latency, memory and VMA totals.
- Inspect the complete allocation reconciliation artifacts; prove per-stage/per-worker calls, bytes and reallocations exactly equal global counters.
- Revalidate migration and stealing benchmarks with actual continuation migration separated from worker reassignment and Injector draining.
- Close the explicit anonymous-mapping attribution boundary. The PR's own rule is to label other anonymous mappings unclassified unless ownership instrumentation exists; no unsupported split of libc arenas/runtime metadata is allowed.
- Validate VMA admission under simultaneous reservations, refresh, failed reads/retry, snapshots during syscalls, and no over-reservation.
- Preserve Go-inspired contracts for guard pages, alignment, invalid dimensions, foreign-cache fallback, VMA rejection without leaked spans/leases/accounting, refill/reuse/flush/cache migration, failed span release/recovery, trim/retention, concurrent snapshots and protection/cleanup failure injection.
- Inspect raw artifacts and the exact workflow/job results for the final candidate. CI success alone does not close memory attribution or architecture gates.

### ADRs and decisions relevant to #40

**ADR 013 — resumable context/suspension:** #40 carries the accepted Linux x86_64/System V AMD64 stackful contract forward. Relevant constraints include persistent Routine stack/context; symmetric Machine↔Routine transfers; typed Yielded/Waiting/Completed/Panicked outcomes; exclusive execution permits; no locks held across stack switches; terminal panic containment; no per-resume stack allocation; no thread-per-routine; and real million-continuation scale validation. The ADR's historical acceptance evidence is tied to commit `dff0ef9fc00c26ca838824d6269a2eff049d329f`, not to arbitrary later SHAs.

**Memory reclamation decision:** do not call `MADV_DONTNEED` on live suspended continuations. `MADV_COLD` / `MADV_PAGEOUT` remain disabled pending a post-switch safe point, serialization against wake/claim, same-worker and cross-worker sentinel/frame preservation, race tests and page-fault/latency/RSS measurements. `malloc_trim(0)` is diagnostic benchmark instrumentation, not an automatic production shutdown policy. RSS is process-wide; exact stack allocator ownership counters and process RSS must remain distinct.

**ADR 011 integration boundary:** Go-inspired owns spans, slots, pools, caches, synchronization, accounting and release. Scheduler/Processor/Machine must not duplicate those policies. This ADR was later narrowed to Go-inspired-only runtime exposure by the #43 branch; see B.3.

### PR #40 disposition

- Implemented: substantial memory/VMA instrumentation, campaigns, reclamation APIs and metrics are present in the PR tree.
- Historically verified: the specific integrated commit/artifact and the listed CI runs above.
- Not yet accepted for final F6.1: final-SHA re-execution and artifact inspection, complete remaining attribution disposition, and integration with the final worker-owned dispatch architecture.
- Gate: **OPEN**.

## B.2 PR #41 — wake/resume latency, spinning, runqueues and stealing

Source branch: `perf/f6-1-worker-wakeup-queues`  
Audited head: `6bb382aa0b82574e7c10d233fb91b18b809618f1`  
Base: PR #40 head `f6fdb054...`.

### Implemented in the PR #41 tree / recorded in its ADR and discussion

- Configurable bounded receive-side spinning through `RUST_GMP_WORKER_SPIN_ITERATIONS`; default zero.
- Final park uses the same mutex/Condvar synchronization protocol as publication to close the wake-before-park interval.
- Per-channel counters for spin attempts/hits, park calls, accumulated park time and notifications, emitted when workers close.
- Spin-path tests and a 10,000-message loss/duplication stress test.
- Stackful two-routine ping-pong benchmark reporting p50/p95/p99, throughput and elapsed time.
- CI comparison of spin budgets 0/32/128 in three independent samples.
- Work-stealing scenarios expanded to balanced, skew 90/10 and burst 100/0.
- Yield/resume benchmark asserts no `mmap`/`mprotect` during measured resume.
- Machine-layer owner-local FIFO deques, worker Injectors/Stealers, coalesced worker notifications, per-worker local-pop/injected-batch/steal counters and a saturation integration test requiring more than one worker to execute all published work.
- Independent suspension → wake publication → resume latency benchmark.
- ADR 014 records the intended G-P-M design, lock/latency attribution, bounded spinning, persistent stack lease, benchmark matrix and safety requirements.

### What is verified, and what is not

- PR #41's current audited head `6bb382a...` has **no pull_request workflow run returned by GitHub** in this audit. Therefore there is no CI result/artifact claim for that exact head.
- PR discussion records several earlier runs that were partial, failed, cancelled, or stale relative to subsequent fixes. Examples include run `48413060459` with 29/30 jobs (formatting failure later fixed), run `48416333146` pending at the time, and run `48419799442` where sibling jobs/matrix shards were cancelled and Clippy failed. Later fixes were described, but those earlier runs do not validate the final head.
- PR discussion records local focused tests, formatting, Clippy and architecture scanners passing at various intermediate commits. These are useful development evidence only; they are not GitHub Actions evidence for `6bb382a...`.
- ADR 014 explicitly states that the pump remains centralized, Scheduler still selects work, and `Processor::LocalWorkQueue` still uses `Mutex + VecDeque + HashSet` at the #41 stage. The owner-local Machine queue did not complete the end-to-end worker-owned architecture.

### Gates still open

1. Remove central pump selection and move selection/claim/execution to the worker loop.
2. Replace Processor admission `WorkQueue + Mutex` local queue with a real owner-local runqueue and separate external publication path.
3. Execute work stealing in workers with exclusive transfer/claim; distinguish local work, Injector drains, successful steals, failed probes and stolen item counts.
4. Measure lock wait separately from push/pop/steal, plus atomic publication ordering, notification-to-dispatch latency, park duration and spin time.
5. Prove wake-before-park, duplicate notification, no lost wakeup, cancellation, shutdown and worker-exit behavior under stress.
6. Compare 0/32/128 spin budgets with three independent processes and the ADR-required repetitions; demonstrate p50/p95/p99 benefit without unacceptable CPU-seconds/spin-waste. Keep default zero unless evidence justifies otherwise.
7. Run ping-pong, balanced, 90/10, 100/0 and repeated migration workloads on the same final SHA; retain raw samples and worker/queue time series.
8. Re-run real Waiting cardinalities 1k/10k/50k/100k/500k/1M.
9. Re-prove zero calls/bytes/reallocations on non-terminal resume in independent processes and zero memory syscalls during resume. Parallel global allocator deltas are not valid per-resume attribution; ADR 014 requires the serialized single-continuation gate for strict allocation counting.
10. Prove no lost/duplicated work, double claim, race, starvation, unfairness or context/stack corruption through migration and shutdown.
11. Complete exact-SHA CI and inspect every raw artifact. No threshold reduction or synthetic worker alternation is permitted.

### ADR 014 — decision history and current interpretation

- The initial ADR selected worker-owned FIFO deques, lock-free shared Injector and Stealers using `crossbeam-deque 0.8`, bounded worker turns, and a spin budget defaulting to zero. It explicitly required the Injector backpressure budget to be resolved.
- The PR #43 update supersedes that implementation choice: no crossbeam-deque/DispatchTask design. It authorizes std-only `VecDeque<WorkItem>` owner-local queues, independent per-worker `Mutex<VecDeque<WorkItem>>` Injector shards and per-worker stealable stores, with worker-side selection/claim/execution/stealing. Locks are acknowledged as locks, not described as lock-free. No custom unsafe Chase–Lev deque is allowed.
- The wake/park synchronization contract remains: publication and final park must share a protocol that closes wake-before-park.
- Spin remains bounded/configurable and default zero until comparative evidence proves benefit.
- Go-inspired stack lease/context must persist across non-terminal resume; no allocator activation or memory syscall on resume.
- The ADR requires causal metrics for lock wait, queue operations, worker notification/park/spin, publication/claim and stack syscalls; at least ten samples per cell and three independent processes; six Waiting cardinalities; and race/fairness/shutdown validation.
- The ADR's PR #41 status section explicitly says the pump and Processor Mutex queues remain, CI/artifacts were not confirmed, and #41 must not merge. PR #43's amendment changes the chosen queue topology but does not waive the acceptance gates.

### PR #41 disposition

- Implemented: bounded spin/park protocol, counters, stress/benchmark coverage and an intermediate Machine-layer worker queue/steal path.
- Verified: only intermediate/local evidence is recorded; no exact-head Actions evidence is available for the audited #41 SHA.
- Pending: complete owner-runqueue integration, pump removal, fair real stealing, causal metrics, full matrix and final-SHA artifacts.
- Gate: **OPEN**.

## B.3 PR #43 — worker-owned dispatch, pump removal and Fixed isolation

Source branch: `feat/f6-1-worker-owned-dispatch`  
Audited head: `85a45e3218b2d2d43743e5f6a7c4573a7fae9e29`  
Base: PR #41 head `6bb382a...`.

### Implemented in the PR #43 tree / documented claims

- Publication of routines/continuations without a Scheduler-selected MachineId.
- Independent per-worker WorkerInjector shards created by MachineManager; handles publish only to their own shard.
- Every worker may drain any shard by rotating across shards; publication target is a wake hint, not execution affinity.
- Target and peer notification; a blocked target can have a peer consume work from its shard.
- Failed notification rolls back only the corresponding WorkItem from the publishing shard.
- No global Injector or global ingress mutex. Each ingress shard is explicitly a `Mutex<VecDeque<WorkItem>>`; owner-local deque fast path has no Mutex.
- Scheduler stops computing/passing a dispatch destination.
- Tests for independent shards/cross-shard drain and an integration scenario with the initial executor blocked while a peer executes published work.
- Runtime stack types are Go-inspired only: Fixed variant/constructor/allocation/release branch/runtime rejection path removed from StackBackend/StackLease and Routine/Scheduler/Machine/Processor/runtime metrics. Legacy Fixed allocator source may remain disconnected.
- Go-inspired failure-injection seams under `cfg(test)` for one-shot `mprotect` and `munmap` failures, with quarantine/accounting/lease preservation and successful recovery assertions.
- VMA admission and pending-reservation tests restored because they cover production Go-inspired admission, not Fixed-only internals.
- Go-inspired contract/recovery tests include guard page, alignment, usable/reserved dimensions, invalid dimensions, foreign-cache fallback, VMA rejection without leaked spans/leases/accounting, refill/reuse/flush/cache migration, failed span release/recovery, trim/retention, concurrent snapshots and read-failure retry.
- Runtime backend integration and heap-allocation benchmarks use Go-inspired; raw mapping-layout comparison is excluded from production benchmark targets.
- Work underway/implemented telemetry includes origin worker metadata, destination-by-origin migration matrix, per-worker execution nanoseconds, runqueue depth/high-water marks, steal counters and time-series imbalance reporting.
- Fast-path depth telemetry reads owner-local length plus atomic shared-stealable depth; it must not lock the stealable queue just to measure depth.

### Required distinctions

- The existence of independent Injector shards and cross-shard drain tests does **not** prove complete worker-owned dispatch. PR #43's own gates say Processor::queue/LocalQueue still needs replacement, Yielded/Waiting/wake/republish/claim/finalization must move out of pump, and `run_until_idle`, `run_until_shutdown`, `take_next_work` must cease being execution engines.
- Injector drain is not work stealing. Migration must be recorded from the last executing worker to the actual worker that resumes the continuation. A wake target is not a migration destination.
- A migration percentage alone (including the cited 12.5% threshold) cannot prove balance, fairness or useful stealing. No forced alternation, pinning or synthetic steals.
- Removed Fixed allocator tests must not be restored into production gates, but production-relevant VMA parser/admission and Go-inspired allocator contracts must remain. Every removed/unregistered test/benchmark requires a mapping to a Go-inspired replacement or a justified Fixed-only exclusion.
- The PR #43 description says its branch removes Fixed from runtime types, but that is an implementation claim until code and tests on the final candidate prove there is no import/call path from Routine, Scheduler, Machine, Processor, runtime metrics, tests or acceptance benchmarks to Fixed.

### Coverage migration and failure injection — decision recorded in PR discussion

- Initial Go-inspired contract tests were added for public lease bounds, guard page, alignment, invalid dimensions, foreign-manager cache release fallback and VMA rejection without leaked accounting.
- Production admission tests for VMA budget and pending reservations were restored; concurrent snapshot sharing and failed-read retry were added at the Go-inspired wrapper.
- The initial limitation about missing `mprotect`/partial cleanup injection was subsequently addressed in the PR discussion: test-only one-shot `mprotect` injection during slot activation and `munmap` injection during recovery were added under `cfg(test)`; the regression test verifies quarantine, active-stack accounting, preservation of an existing lease, restoration of span reservation/accounting and successful retry. Quarantined-slot gauge accounting was corrected on span reclamation.
- These are implementation reports tied to the listed commits in the PR discussion; the latest CI for the final candidate must still compile and execute them. Do not report them as verified by the earlier run that failed before compile/tests.

### ADR 011 — current decision and supersession

ADR 011 on the PR #43 branch has been revised from its earlier two-backend selectable model. The current version says:
- Go-inspired is the only backend exposed to runtime routines.
- The runtime contract requests stacks from Go-inspired and retains the originating native lease.
- Go-inspired owns spans/slots/pools/local caches/synchronization/accounting/release.
- Processor owns execution coordination/queues; Machine owns worker execution; Scheduler owns admission/scheduling policy, never stack allocation/cache/reclamation.
- Existing `allocate_cached()` / `release_to_cache()` remain backend-owned; migration returns the lease to the releasing thread's cache without scheduler affinity.
- Legacy Fixed allocator source may remain, but is not connected to Routine/Scheduler/Machine/Processor, tests or benchmarks.
- Runtime conformance/benchmarks are Go-inspired only.

This is the operative ADR 011 text on #43's tree and supersedes the earlier text (still present on older #37/#40 ancestry) that allowed explicit Fixed selection through runtime APIs. The final candidate must preserve this isolation; no Fixed compatibility fallback is permitted in F6.1 acceptance paths.

### ADR 014 — current PR #43 decision

PR #43's ADR 014 update authorizes std-only owner-local `VecDeque<WorkItem>` queues, independent per-worker Mutex-backed Injector shards and stealable stores, with the worker responsible for selection, claim, execution and stealing. The pump may coordinate waits/results but must not select work. Cross-shard rotating drain means publication target is a wake hint only. The ADR explicitly acknowledges shared Mutexes; it does not call the design lock-free. It requires lock-wait and performance evidence, publication/steal/reclaim stress, exactly-once validation and full benchmarks before acceptance.

### CI / verification record for PR #43

- Audited head `85a45e3218b2d2d43743e5f6a7c4573a7fae9e29`: GitHub returned Runtime CI run `48954073301` in **queued** state. No successful completion is recorded for that exact SHA in this audit.
- Earlier run `48945612108` on SHA `3e0175994ff3dc488413431d777cbb9c553bce60` failed Formatting and Clippy/compile because VMA parser tests had been removed while still referenced and worker-selection imports/visibility were incorrect. Corrections were later published, but that run does not validate those corrections.
- Run `48946577945` on SHA `f15b0b5562a88bd5f750e87312a8452914d68a39` was reported pending with no jobs at the time. It is not proof of successful tests.
- Failure-injection commits listed in PR discussion culminated at `3e017599...`; later coverage and integration commits continued beyond it. Do not infer current-head validation from that intermediate state.
- PR #43 body and discussion explicitly keep architecture and CI gates open pending final worker source selection, Processor runqueue replacement, complete pump removal, lifecycle processing in workers, fairness/stealing/migration, metrics and artifact inspection.

### Gates still open

1. Prove every production admission source enters the worker-owned topology without central destination selection.
2. Replace Processor `WorkQueue + Mutex` local queue with owner-local runqueue plus separate external ingress.
3. Move Yielded/Waiting/wake/republication/claim/finalization into worker execution.
4. Remove `run_until_idle`, `run_until_shutdown` and `take_next_work` as production execution engines; prove by call graph/static tests that no runtime path uses the pump to drive work.
5. Prove exactly-once publication/claim, wake-before-park, duplicate wake, double-claim prevention, cancellation, panic, shutdown and worker exit.
6. Prove real worker-executed stealing and natural continuation migration, separate from Injector drain; publish origin→destination matrices and per-worker time series.
7. Run balanced, 90/10 and 100/0 workloads and prove progress/fairness under stealable backlog without artificial affinity or forced migration.
8. Complete lock-wait/push/pop/steal/notification-to-dispatch attribution, queue depth/high-water marks and CPU/spin-waste metrics.
9. Re-audit all removed tests/benchmarks and publish a complete replacement-or-exclusion matrix; ensure Cargo targets and workflow references are consistent and every required campaign still executes.
10. Execute CI, benchmarks, ABI/race/stress and all artifacts on the final candidate SHA; fix failures without weakening any gate.

### PR #43 disposition

- Implemented: sharded ingress, cross-shard drain, peer wake hint, no global ingress lock, claimed Fixed runtime isolation, Go-inspired failure-injection/contract coverage and worker telemetry.
- Verified: implementation claims and intermediate focused/local evidence are recorded; exact audited head CI is only queued, so final-SHA validation is **not verified**.
- Pending: Processor owner-runqueue, worker-owned full lifecycle, pump removal, real stealing/fairness/migration, full test/benchmark migration audit and exact-SHA artifact review.
- Gate: **OPEN**.

## B.4 ADR conflict and precedence register

| Decision | Earlier rule | Later rule / current authority | Required action |
|---|---|---|---|
| ADR 011 — backend selection | Earlier #37/#40 ancestry allowed explicit Fixed selection through runtime APIs while Go-inspired was default. | Revised ADR 011 on #43 says Go-inspired is the only runtime backend; Fixed source may remain disconnected. | Preserve #43 revision as current F6.1 authority; audit code/imports/tests/benchmarks to prove isolation. |
| ADR 013 — resumable context | Persistent stack/context, typed transfer outcomes, exclusive permit, no locks across switch, panic terminal, Linux x86_64/System V AMD64. | No later ADR reverses this lifecycle/ABI contract. Worker-owned dispatch must integrate without weakening it. | Keep all ABI, unsafe, migration and exactly-once requirements; re-audit final call paths/SHA. |
| ADR 014 — queue topology | #41 selected crossbeam-deque 0.8 Worker/Injector/Stealer and owner fast path. | #43 explicitly replaces crossbeam/DispatchTask with std-only owner-local VecDeque plus per-worker Mutex Injector/stealable shards; workers select/claim/execute/steal. | Use #43's topology as current decision, but do not call it lock-free; measure lock costs and prove full pump disconnection. |
| Park/spin | Bounded configurable spin; default 0; shared wake/park synchronization. | Retained in #43 ADR update. | Keep default 0 until comparative data proves a better choice; no unlimited spinning. |
| Stack memory | Same Go-inspired lease/context across resume; no mmap/mprotect on non-terminal resume. | Retained across #40/#41/#43. | No allocator policy duplication or stack reactivation; verify syscalls on final SHA. |
| Memory advice | MADV_DONTNEED prohibited for live continuations; MADV_COLD/PAGEOUT disabled pending safety/perf proof. | No later decision authorizes enabling them. | Keep disabled until the specified safe-point/race/sentinel/page-fault/latency evidence exists. |
| Pump | #41 still has central selection/pump; #43 proposes worker-owned selection and pump only coordinating waits/results. | #43's own gates still require removing run_until_* / take_next_work as execution engines and moving lifecycle handling to workers. | Treat complete disconnection as OPEN, not as already achieved. |

## B.5 Evidence and status rules

For each item above, maintain separate fields in future updates:
- **Implemented at SHA:** exact code/document commit and source paths.
- **Tests present:** exact test names/paths and whether registered/enabled.
- **Executed at SHA:** exact Actions run/job and conclusion.
- **Artifact inspected:** artifact name, raw files inspected, and conclusions.
- **Remaining gap:** exact requirement not yet demonstrated.
- **Decision authority:** ADR and section that governs the current implementation.

Do not mark a requirement “verified” merely because a PR body says “implemented”, a local test is reported green, an ADR says accepted, or a workflow was queued. Historical evidence remains historical. Keep #40/#41/#43 Draft/open and all F6.1 gates open until the final candidate SHA satisfies the applicable proof.


---

# Appendix C — Code-to-obligation audit (2026-12-12)

**Audited source candidate:** PR #43 head `85a45e3218b2d2d43743e5f6a7c4573a7fae9e29`  
**Source base:** PR #41 head `6bb382aa0b82574e7c10d233fb91b18b809618f1`  
**Follow-up tracker:** PR #46 head before this audit update `f045861d02afac43028957c3bc30f8bc5fd30bb1`  
**Runtime CI:** [run 48954073301](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/48954073301)

This appendix records direct source inspection, not a claim that the acceptance gates passed. The exact source paths below were read from the #43 candidate tree. CI results are tied only to the SHA shown above.

## C.1 Findings from executable code

| Obligation | Direct source evidence | Audit classification |
|---|---|---|
| Worker owns selection and dispatch loop | `src/machine/worker/execution/worker_loop.rs` calls `selection::take_next_task`, prepares the claim and calls `lifecycle::execute_task` in the worker thread. | Implemented in this candidate; exact-head tests still required. |
| Worker-local owner fast path | `src/machine/worker/runqueue.rs`: owner `VecDeque<WorkItem>`, `push_owner`, `pop_owner`; separate peer-visible `StealableQueue`. | Implemented; mutex/steal cost and fairness remain unverified. |
| Actual steal path | `src/machine/worker/execution/selection/next_task.rs` probes peer queues, records attempts/success/failure and stolen item count. `runqueue.rs::steal_batch` transfers a batch. | Implemented as a path; benchmark failures mean acceptance is not verified. |
| Worker ingress shards | `src/machine/worker/injector.rs` has one owned shard per handle and rotating cross-shard drain; each shard is `Mutex<VecDeque<WorkItem>>`. | Implemented; do not describe as lock-free. |
| Worker claim and exclusive permit | `src/machine/worker/execution/prepare.rs` calls `Routine::try_start()` only after a worker removes/stole the item; scheduler bridge receives the permit afterward. | Implemented in the inspected path; race/exactly-once tests remain required. |
| Yield/Waiting execution outcomes | `src/machine/worker/execution/lifecycle.rs` dispatches Completed/Yielded/Waiting outcomes from worker execution. | Implemented in the inspected path; full race/shutdown proof remains open. |
| Scheduler's remaining role | `src/scheduler/worker_source/dispatch.rs` performs completion bookkeeping after worker claim; `src/scheduler/selection/sources.rs` extracts Global and Continuation items. | Partial separation; audit every admission and terminal path. |
| Processor local queue | `src/processor/local_queue.rs` still wraps `crate::queue::LocalWorkQueue`; `src/processor/processor.rs` retains Processor ownership mutex and queue-facing enqueue/dequeue APIs. `src/machine/worker/work_source.rs` declares only Global and Continuation as worker selection sources. | OPEN: Processor-local queue is not shown as a worker runqueue source. Trace every producer/consumer and remove dead/parallel execution semantics or connect it to the owner-runqueue design without duplicating policy. |
| Pump | `src/scheduler/pump.rs` describes `run_until_idle` as a compatibility barrier and explicitly says it does not drain queues or dispatch WorkItems; `run_until_shutdown` likewise documents coordination, not pumping. | The old direct-dispatch role is not present in the inspected methods. OPEN: prove complete production call graph and that no other pump/selection path drives work; do not delete a compatibility barrier blindly. |
| Go-inspired-only runtime type | `src/stack/backend.rs` contains only `StackBackend::GoInspired`; allocate/release call `allocate_cached` and `release_to_cache`. `src/stack/backend/production.rs` constructs production backend via Go-inspired. | Implemented in inspected adapter; still require whole-tree import/call-path and acceptance-target audit. |
| Allocator ownership boundary | `docs/decisions/011-stack-backend-ownership.md` assigns spans, slots, pools, caches, accounting and release to Go-inspired; Processor/Machine/Scheduler do not own stack memory. | Decision authority confirmed; implementation conformance must be checked across all call sites. |
| ADR 014 topology | `docs/decisions/014-worker-local-dispatch-and-wakeup.md` authorizes std-only owner-local queues plus per-worker mutex-backed ingress/stealable stores; explicitly rejects claims of lock-free behavior and leaves lock/performance evidence gated. | Current topology decision; acceptance remains OPEN. |

## C.2 Concrete work items — do not duplicate completed code

The following are implementation/verification tasks derived from the code gaps above. Each item remains OPEN until its own acceptance evidence is attached.

### C-01 — Trace and reconcile Processor admission with worker-owned runqueues
- **Source debt:** #41 and #43; ADR 014 ownership and queue topology.
- **Inspect:** `src/processor/local_queue.rs`, `src/processor/processor.rs`, `src/processor/processor/queue_ops.rs`, `src/machine/worker/work_source.rs`, `src/scheduler/selection/sources.rs`, all Processor enqueue/dequeue call sites.
- **Required implementation:** establish one authoritative production route for every admitted WorkItem. A Processor compatibility queue must not silently retain runnable work outside worker selection. Either connect it through an explicit bounded external-publication/owner-runqueue handoff or remove the obsolete route only after proving all producers/consumers have migrated. Preserve admission backpressure and error/rollback semantics. Do not add another scheduler-side queue or stack allocator.
- **Tests:** producer admission from every public entry point; worker consumes each admitted item; rejected publication returns the original item; shutdown drains/reconciles all pending work; no item remains stranded in Processor-local storage.
- **Acceptance:** source-to-worker call graph plus concurrent integration tests on the Go-inspired production backend; zero unexplained pending Processor items after drain/shutdown.
- **Status:** OPEN.

### C-02 — Prove pump disconnection by production call graph
- **Source debt:** #41 and #43; ADR 014.
- **Inspect:** `src/scheduler/pump.rs`, `src/scheduler/selection/`, `src/scheduler/lifecycle/`, `src/machine/worker/execution/`, every call site of `run_until_idle`, `run_until_shutdown`, `take_next_work` and equivalent methods.
- **Required implementation:** worker loop remains the only production selector/claimer/executor. Pump/compatibility methods may coordinate worker progress or shutdown only. Remove any remaining central selection/dispatch path if reachable; retain a compatibility barrier only if its non-execution role is proven and tested.
- **Tests:** static architecture/call-graph assertion and integration test proving dispatch progresses with worker selection while pump only waits/coordinates; assert no pump path claims ExecutionPermit or dequeues a WorkItem.
- **Acceptance:** forbidden-call-path check passes on final SHA; exact production call graph and tests attached.
- **Status:** OPEN (direct pump methods inspected are barriers, not dispatch engines; repository-wide reachability is not yet proven).

### C-03 — Validate worker queue correctness and real stealing
- **Source debt:** #41/#43; ADR 014.
- **Inspect:** `src/machine/worker/runqueue.rs`, `injector.rs`, `execution/selection/next_task.rs`, `execution/selection/owner.rs`, `execution/selection/notifications.rs`.
- **Required implementation:** preserve owner-only local fast path, per-worker independent ingress shards and peer-visible stealable stores. Do not call Injector drain a steal. Ensure steal batch ownership, depth accounting, wake/retry and reclaim cannot lose, duplicate or strand a WorkItem.
- **Tests:** exactly-once under concurrent publish/pop/steal/reclaim; queue-depth accounting under contention; owner progress and peer progress; shutdown with queued and stealable batches; balanced, 90/10 and 100/0 backlog; fairness/starvation stress.
- **Acceptance:** successful tests and three independent raw benchmark runs; separate local pops, Injector drains, steal probes, successful steals, stolen item counts, worker execution time and queue depth time series.
- **Status:** OPEN; current CI work-stealing jobs failed.

### C-04 — Complete causal lock/wake/spin attribution
- **Source debt:** #41; ADR 014.
- **Required implementation:** separately measure lock wait and hold time for Injector push/drain, stealable push/steal/reclaim, queue push/pop, worker notification, park/unpark, spin duration and wasted spin; capture publication-to-dispatch latency and atomic publication/claim stages. Instrumentation must not add a shared lock or hot-path allocation.
- **Tests/benchmarks:** spin 0/32/128, at least ten samples per cell and three independent processes; same workload and environment; p50/p95/p99, throughput, CPU-seconds, effective utilization and spin-waste.
- **Acceptance:** raw per-sample artifacts and analysis demonstrate whether spinning improves tail latency without unacceptable CPU waste. Keep default spin zero absent evidence.
- **Status:** OPEN.

### C-05 — Verify full continuation lifecycle and race closure in workers
- **Source debt:** #37/#41/#43; ADR 013 and ADR 014.
- **Required implementation:** trace create → dispatch → yield → Waiting → wake → republish → worker claim → resume → terminal completion/cancel/panic. Preserve exactly-once continuation publication, exclusive permit, completion notification and origin metadata; no locks across context switch.
- **Tests:** wake-before-registration, wake-before-park, duplicate wake, concurrent wake, double claim, cancellation racing wake, panic, worker failure/exit, shutdown and repeated cross-worker migration. Verify no lost/duplicated/stranded continuation and no double finalization.
- **Acceptance:** race/stress suites execute on exact final SHA; each state transition is tied to worker-owned source code and raw results.
- **Status:** OPEN.

### C-06 — Reconcile backend isolation and removed coverage
- **Source debt:** #43; ADR 011.
- **Required implementation:** Go-inspired remains the only runtime backend and only backend for F6.1 tests/benchmarks. Fixed source may remain disconnected. Prove runtime types, imports, feature flags, tests, benches and workflows do not instantiate or call Fixed. Do not restore Fixed tests.
- **Coverage migration:** create a complete inventory of removed/unregistered test and benchmark targets. Map every production-relevant behavior to a Go-inspired contract/recovery/admission test; list genuinely Fixed-internal-only exclusions with rationale. Preserve VMA parser/admission/pending-reservation tests, guard/alignment/lease/cache/recovery/failure-injection/trim tests and runtime integration coverage.
- **Acceptance:** whole-tree static scan + Cargo target/workflow consistency check + all Go-inspired replacement tests executed. No missing workflow target or silently dropped campaign.
- **Status:** OPEN; current CI Forbidden patterns and Go-inspired VMA jobs failed.

### C-07 — Revalidate F6.1 ABI, unsafe, memory and scale evidence
- **Source debt:** #37/#40; ADR 013.
- **Required implementation:** re-audit final code for Linux x86_64/System V AMD64 callee-saved registers, x87, MXCSR, DF, red zone, stack alignment, stable frame, TLS bridge, pointer provenance/aliasing/lifetime, lease ownership across migration and panic containment.
- **Tests/benchmarks:** real ABI regressions, repeated migration, 1k/10k/50k/100k/500k/1M actually Waiting continuations; three one-million-routine memory cycles; full RSS/PSS/VmSize/VMA/mallinfo2 phases; allocation calls/bytes/reallocations with exact per-stage/per-worker reconciliation; no mmap/mprotect on non-terminal resume.
- **Acceptance:** manual audit tied to source lines and exact SHA; raw artifacts inspected; no inference from historical #37/#40 runs.
- **Status:** OPEN. Historical artifacts remain useful background but do not validate #43 head.

### C-08 — Repair current #43 CI failures without weakening gates
- **Candidate SHA:** `85a45e3218b2d2d43743e5f6a7c4573a7fae9e29`.
- **Workflow:** [48954073301](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/48954073301).
- **Observed job summary at audit time:** 81 success, 17 failure, 1 in progress, 1 skipped (100 jobs).
- **Failed jobs:** Forbidden patterns; Go-inspired production VMA tests; GitHub-hosted Linux x86_64 benchmark; VMA fragmentation measurements; Audit centralized CI and prepared executable consumers; all three Work-stealing metrics attempts; Runtime diagnostic memory repeats 1–3; Runtime diagnostic work_stealing repeats 1–3; Runtime diagnostic allocator_high_cardinality repeats 1–3.
- **Required implementation:** retrieve each failed job's failing step/log, identify root cause, correct code/workflow/scripts, and retain the original thresholds and required campaign. Do not merely rerun failures until green; first determine whether the failure is deterministic, environmental or a real regression.
- **Acceptance:** new final candidate SHA; complete required workflow green; failed-job root causes and fixes recorded; artifacts inspected. A partial green run or retry without root-cause resolution does not close this item.
- **Status:** OPEN; run was still in progress at the time of this snapshot.

## C.3 Immediate execution order and dependencies

1. C-08: resolve current failing checks and establish a valid exact-SHA CI baseline; do not change thresholds.
2. C-01 and C-02: finish the Processor-to-worker topology and prove pump is not a dispatch engine.
3. C-03 and C-05: prove exactly-once worker lifecycle, steal/reclaim, races and shutdown.
4. C-04: obtain causal latency/lock/spin attribution after the queue topology is stable.
5. C-06: finish backend isolation and replacement/exclusion matrix for every removed test/benchmark.
6. C-07: rerun and inspect final ABI, allocator, memory, cardinality and performance evidence after implementation changes.

No item above is closed by this appendix. The existing Appendix A source PR descriptions remain verbatim and unchanged. All F6.1 gates remain OPEN.


## C.4 Root-cause evidence extracted from failed job logs

The following are confirmed from the raw job logs for run 48954073301, not inferred from job names:

| Failed job | Log evidence | Required correction / task |
|---|---|---|
| Forbidden patterns | `./scripts/check-forbidden.sh: Permission denied`, exit 126. | C-08: invoke with `bash scripts/check-forbidden.sh` or commit executable mode; verify mode in Git and rerun. Do not skip the check. |
| Go-inspired production VMA tests | The two filtered test invocations report `running 0 tests`, `191 filtered out`; the workflow expected `vma_preflight_component_costs ... ok` and one passing test. | C-06/C-08: reconcile exact test names and registration against the compiled prepared binary. Fail if zero tests match; execute the intended ignored tests rather than changing expected counts. |
| GitHub-hosted Linux x86_64 benchmark | Benchmark produced samples, but audit failed with `Benchmark metadata does not identify the dispatched commit.` | C-08: ensure the prepared runner emits the candidate SHA in the required metadata format and the audit parser validates the actual field. Retain same-SHA proof. |
| VMA fragmentation measurements | Prepared consumer reports `prepared bench executable missing for variant=allocator-benchmark`; no fallback compilation is allowed. | C-06/C-08: build and publish the required production VMA fragmentation executable in the one prepare-release step, or replace the campaign with an existing Go-inspired target while preserving its full measurement contract. Do not reintroduce Fixed allocator targets. |
| Audit centralized CI and prepared executable consumers | The audit reports missing prepared executables for `vma_fragmentation` and `allocator_high_cardinality` under `allocator-benchmark`. | C-08: align producer manifest, variant naming, Cargo bench targets and all consumer references. Preserve the one-build-per-SHA/no-consumer-rebuild contract. |
| Work-stealing metrics (three attempts) and runtime diagnostic work_stealing (three repeats) | Balanced workload dispatched across all four workers, but reports `migrated_dispatches=0` and `migration_matrix_total=0`; the benchmark then fails its origin→destination accounting requirement. | C-03/C-05/C-08: inspect why the workload contains no continuation migration/origin accounting. Keep actual migration and worker distribution separate; do not manufacture migrations or lower the gate. Ensure the scenario actually yields/resumes stackful continuations if migration is what it intends to measure. |
| Runtime diagnostic allocator_high_cardinality (three repeats) | `prepared bench executable missing for variant=allocator-benchmark`; no fallback compilation is allowed. | C-06/C-08: same producer/consumer mismatch as VMA fragmentation; either provide the intended Go-inspired benchmark executable through prepare-release or map the full required campaign to a valid registered target. |
| Runtime diagnostic memory (three repeats) | The prepared `memory` benchmark emits ten Go-inspired stack and ten native-thread samples, then the prepared command exits 1 without a descriptive assertion in the captured tail. | C-07/C-08: inspect the complete raw artifact and benchmark exit path; add a precise failure diagnostic, correct the actual failing condition, and preserve the ten-sample measurement. Do not treat emitted samples as a passing benchmark. |

**Important distinction:** some failures are orchestration/invocation defects (permission bit, zero-test filter, missing prepared executable, missing commit metadata); the work-stealing zero-migration failure is a substantive measurement/behavior mismatch; the memory diagnostic's cause is not yet established. These must not be collapsed into one generic “CI flaky” explanation.

At the time of this update the run remained `in_progress`, with 81 successful jobs, 17 failed jobs, one skipped job and one still running. Its final conclusion must be refreshed before any status statement.


## C.5 Mandatory branch-ancestry reconciliation — #40 is not in #41/#43 ancestry

GitHub commit comparison confirms the discrepancy is structural, not merely a stale display label:

- PR #40 HEAD: `f6fdb05491b95c67b6d66bc0c08595cfa5dcac88`.
- PR #41 base: `2f4ea2857385f042e16a2b91f0929b77d6c5022b`.
- PR #41 HEAD: `6bb382aa0b82574e7c10d233fb91b18b809618f1`.
- PR #43 base: PR #41 HEAD `6bb382aa0b82574e7c10d233fb91b18b809618f1`.
- Compare #40 HEAD → #41 HEAD: **diverged**, #41 is 204 commits ahead and 70 commits behind #40; merge base is exactly `2f4ea2857385f042e16a2b91f0929b77d6c5022b`.
- Compare #40 HEAD → #43 HEAD: **diverged**, #43 is 947 commits ahead and 70 commits behind #40; merge base remains `2f4ea2857385f042e16a2b91f0929b77d6c5022b`.
- Compare #41 base → #40 HEAD: #40 contains 70 commits not present in #41's base.

### C-09 — Reconcile the missing #40 ancestry before treating #43 as integrated
- **Source debt:** dependency chain #37 → #40 → #41 → #43; all #40 memory/VMA/allocation obligations.
- **Required action:** perform a path-by-path and commit-by-commit reconciliation of the 70 commits unique to #40 against #41/#43. Identify which code, tests, workflows, artifacts, ADR changes and benchmark changes are absent, superseded, independently reimplemented or conflicting.
- **Do not:** merely retarget #41 to the moving branch name; merge the whole branch blindly; overwrite #43 worker-owned implementation; mark #40 covered because similarly named files exist; or claim equivalent behavior without comparing the actual code and tests.
- **Required outputs:** (1) a 70-commit ancestry disposition table; (2) a file/test/workflow/ADR reconciliation matrix for all #40-only changes; (3) an explicit integration plan preserving the #43 worker architecture and #40 memory/VMA evidence requirements; (4) conflict-resolution commits on the follow-up branch; (5) complete CI and affected benchmark campaigns on the resulting exact SHA.
- **Acceptance:** resulting candidate contains every applicable #40 requirement, with each commit/file disposition justified and all affected tests/artifacts re-executed. The candidate's merge base and ancestry must prove the intended integration, or the ledger must explicitly identify any requirement reimplemented rather than inherited.
- **Status:** OPEN — confirmed 70-commit gap.

This finding blocks any statement that the current #43 branch is a fully integrated #37 → #40 → #41 → #43 chain. It does not by itself prove that every #40 code change is absent from #43's tree; that requires the C-09 content-level reconciliation. It does prove the 70 commits are not ancestors of #43 and must be individually dispositioned.


## C.6 Consolidation action requested by repository owner — PR #40 merged into #37

On 2026-12-12, PR #40 was marked ready for review and merged into its declared base branch, PR #37's branch `feat/f6-1-resumable-routines`.

- PR #40: merged; merge commit `45b74915a308efd24983b220218ea172a2d80fc7`.
- PR #40 HEAD validated before merge: `f6fdb05491b95c67b6d66bc0c08595cfa5dcac88`; its 65 GitHub check-runs were all successful.
- PR #37 head now advances to merge commit `45b74915a308efd24983b220218ea172a2d80fc7`, so the #40 changes are consolidated into #37's branch.
- PR #37 remains open/Draft and is still reported `dirty` against `main`; it has no checks yet for the new merge commit. Do not merge it into main until its conflict state is resolved and checks run on this exact head.
- PR #41 remains `dirty`; its base branch reference is `feat/f6-1-complete-evidence-audit`, but its recorded base SHA is still `2f4ea285...`, not PR #40's head `f6fdb054...`. Reconcile this stale/diverged ancestry before merging #41.
- PR #43 remains `unstable`; its latest inspected candidate has 11 failing check-runs (and the workflow run previously inspected had multiple failed jobs). Do not merge it yet.
- PR #46 remains the sole follow-up/debt continuation PR based on `main`; continue implementation and verification work on its branch after consolidating the source PRs, and keep the original source obligations intact.

This is an actual merge action, not a closure of F6.1. All remaining F6.1 acceptance gates remain OPEN.


## C.7 PR #41 retargeted to the consolidated #37 branch — ancestry still unresolved

On 2026-12-12, PR #41's base was changed from the stale branch `feat/f6-1-complete-evidence-audit` to `feat/f6-1-resumable-routines`, the current base branch of PR #37. This is a base retarget only; it does not rewrite or discard PR #41's head commits.

- PR #41 base SHA after retarget: `45b74915a308efd24983b220218ea172a2d80fc7` (the #40 merge commit now at #37's head).
- PR #41 head remains: `6bb382aa0b82574e7c10d233fb91b18b809618f1`.
- GitHub compare after retarget still reports `diverged`, 204 commits ahead and 71 behind, merge base `2f4ea2857385f042e16a2b91f0929b77d6c5022b`, with 54 changed files in the PR diff.
- The 71-commit behind count includes the newly consolidated #40 merge ancestry; it must not be treated as proof that 71 commits are all unique or simply discarded. The previously identified 70-commit gap still requires commit-by-commit and file/content disposition.
- GitHub still reports PR #41 `dirty`; no merge was attempted. Retargeting alone is not a conflict resolution and no CI evidence exists for a reconciled candidate.

**Next required work:** enumerate the divergent commits on both sides; map each to changed files, tests, workflows, ADRs and artifacts; identify exact overlap/duplicate implementation versus genuinely missing changes; then create a conflict-resolved integration candidate preserving all required changes and validate it. Do not force-update either source head, drop commits, or merge #37/#41 until that evidence and exact-SHA CI exist. PR #46 remains the canonical debt ledger; all gates stay OPEN.


## E. Worker-owned execution and pump decoupling — 2026-12-12

Source-level implementation changes are tracked in [the autonomous worker dispatch audit](f6-1-worker-autonomous-dispatch-review.md).

- Processor is now a worker-binding resource only; the duplicate Processor-local queue files are removed from the production module tree.
- RunState defaults to enabled/unbounded at Scheduler construction; accepted admission directly wakes workers. `run_until_idle`/ `run_until_shutdown` remain compatibility observation/lifecycle APIs, not the production dispatch engine.
- F6.1 scheduler tests and the stackful migration/ping-pong/suspend-wake/yield-resume benchmarks were converted to autonomous worker execution and completion-handle synchronization.
- VMA benchmark and Go-inspired ignored test filters were restored earlier in this branch.
- C-01/C-02 implementation changes are present but their call-graph proof, stress and exact-SHA execution remain OPEN. C-03 true stealing/migration evidence remains OPEN. The benchmark conversion is source-only until final CI and artifact review.
- As explicitly directed, CI failure remediation remains deferred to the final stage in #46.

**No acceptance gate is closed by the source changes recorded here.**
