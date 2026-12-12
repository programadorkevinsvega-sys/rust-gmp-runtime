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
