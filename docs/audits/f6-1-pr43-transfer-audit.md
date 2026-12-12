# F6.1 — Auditoría de transferencia PR #43 → PR #46

**Fecha de auditoría:** 2026-12-12  
**Repositorio:** `programadorkevinsvega-sys/rust-gmp-runtime`  
**PR fuente:** [#43](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/43)  
**PR consolidación:** [#46](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/46)

## 1. Identidad de las referencias auditadas

- PR #43 head: `85a45e3218b2d2d43743e5f6a7c4573a7fae9e29` (`feat/f6-1-worker-owned-dispatch`).
- Base original del PR #43 / HEAD de #41: `6bb382aa0b82574e7c10d233fb91b18b809618f1` (`perf/f6-1-worker-wakeup-queues`).
- PR #46 HEAD al comienzo de esta auditoría: `9bb7dc08236f105af13c62baf3460ce2b30760a5` (`chore/f6-1-pr-debt-consolidation`).
- Merge base entre #43 y #46: `ba500fca9daf62b7ce01f2388c5b6971d292d167`.
- Comparación de #43 contra su base original: ahead, 743 commits ahead, 0 behind, 229 rutas.
- Comparación de #43 contra HEAD #46: diverged, 1696 commits ahead, 39 behind, 288 rutas.
- Diferencia entre ambas listas de paths: 59 rutas adicionales debido al retarget/base divergente. No deben atribuirse automáticamente al delta original de #43 ni descartarse: necesitan reconciliación con #37/#40.

## 2. Conteos del diff actual contra #46

| Estado Git | Rutas |
|---|---:|
| Añadidas | 125 |
| Modificadas | 112 |
| Eliminadas | 51 |
| **Total** | **288** |

El PR #43 original contra su base #41 contenía 229 rutas: 64 añadidas, 114 modificadas y 51 eliminadas.

## 3. Disposición técnica por áreas

### 3.1 Código y arquitectura que debe conservarse e integrarse

- Contextos stackful reanudables, transferencias Machine ↔ Routine, soporte de ABI de pruebas y restauración de estado de CPU.
- Lifecycle de yield/wait/wake/resume, continuaciones, cancelación/shutdown, panic, claims y finalización exactly-once.
- Worker-owned `WorkerRunQueue`, `WorkerInjector` particionado por worker, recepción cruzada de shards, notificaciones a peers y selección de tareas dentro del loop del worker.
- Métricas de stealing, dispatch, migración, colas, asignaciones y tiempos.
- Aislamiento runtime: `StackBackend`/ `StackLease` representan Go-inspired como único backend del runtime; asignación/release se enrutan por `allocate_cached()` y `release_to_cache()`.
- Nuevas pruebas de lifecycle, migración, stealing, shutdown, ABI, caché, guard pages, recuperación, VMA y reclamación.
- ADR 013/014, auditoría ABI/unsafe, metodología, evidencia, tareas de PR43 y benchmark sources.

### 3.2 Límites y gates que siguen abiertos al integrar

- `Processor` conserva `LocalQueue` / `WorkQueue`; aún debe demostrarse y cerrar una única ruta de admisión hacia las runqueues de workers, sin duplicación ni cola muerta.
- `Scheduler::pump` conserva `run_until_idle` y `run_until_shutdown` como barreras de coordinación; el loop de worker hace selección/dispatch. Hace falta auditar el call graph completo y decidir la retirada de la API de compatibilidad, no asumir que está desconectada solo por comentarios.
- La runqueue local de worker es owner-only, mientras el canal stealable usa `Mutex<VecDeque<WorkItem>>`; el Injector también usa shards mutex. La aceptación debe probar que el fast path propietario no bloquea y medir la contención real.
- Los benchmarks previos muestran fallos de stealing/migración natural y métricas; no se autoriza forzar afinidad, alternancia o migraciones artificiales.
- No se cierra ningún gate por haber integrado código, documentación o por una campaña parcial de CI.

### 3.3 Workflow consolidation — cobertura que sí se ve en el nuevo `ci.yml`

Los workflows retirados de archivo se consolidan dentro del workflow central:
- F5.4 controlled scheduler benchmark: job `GitHub-hosted Linux x86_64 benchmark`.
- Go/Rust comparison: `Paired Rust-vs-Go comparison` y matrices de `Runtime diagnostic`.
- Scheduler cardinality: `Verify all 45 cardinality samples` y matriz de cardinalidades.
- El patrón de un único `prepare-release` y los consumidores que descargan los ejecutables SHA-bound permanece explícito.

**Excepción encontrada:** el workflow anterior de comparación Rust/Go también contenía `Block allocator audit (3 sequential controlled repeats)`. No encontré un job equivalente en el nuevo workflow. El benchmark `allocator_tournament` y los módulos `block_stack_compare` también se eliminaron. Como el proyecto debe conservar Fixed/Block únicamente para comparaciones aisladas, esta pérdida necesita una decisión/corrección explícita en #46; no se restaurará una ruta Fixed en runtime.

### 3.4 Eliminaciones que requieren revisión de cobertura

Los siguientes archivos están eliminados en el diff actual:
- `.github/workflows/f5-4-controlled-benchmark.yml`
- `.github/workflows/go-runtime-comparison.yml`
- `.github/workflows/scheduler-cardinality.yml`
- `benches/allocator_concurrent.rs`
- `benches/allocator_high_cardinality.rs`
- `benches/allocator_high_cardinality/report.rs`
- `benches/allocator_high_cardinality/workers.rs`
- `benches/allocator_tournament.rs`
- `benches/block_stack_compare.rs`
- `benches/block_stack_compare/allocator.rs`
- `benches/block_stack_compare/allocator/create.rs`
- `benches/block_stack_compare/allocator/operations.rs`
- `benches/block_stack_compare/common.rs`
- `benches/block_stack_compare/concurrency.rs`
- `benches/block_stack_compare/concurrency/demand_refill.rs`
- `benches/block_stack_compare/concurrency/lifetime.rs`
- `benches/block_stack_compare/concurrency/refill_burst.rs`
- `benches/block_stack_compare/concurrency/refill_matrix.rs`
- `benches/block_stack_compare/concurrency/refill_scenario.rs`
- `benches/block_stack_compare/concurrency/scenario.rs`
- `benches/block_stack_compare/concurrency/strategy.rs`
- `benches/block_stack_compare/concurrency/synchronized_refill.rs`
- `benches/block_stack_compare/concurrency/timing_helpers.rs`
- `benches/block_stack_compare/handle.rs`
- `benches/block_stack_compare/lifecycle.rs`
- `benches/block_stack_compare/lifecycle/cache.rs`
- `benches/block_stack_compare/lifecycle/retention.rs`
- `benches/block_stack_compare/lifecycle/reuse.rs`
- `benches/block_stack_compare/lifecycle/scale.rs`
- `benches/block_stack_compare/stats.rs`
- `benches/block_stack_compare/stats/process.rs`
- `benches/block_stack_compare/stats/vma.rs`
- `benches/block_stack_compare/timing.rs`
- `benches/block_stack_compare/workers.rs`
- `benches/block_stack_compare/workers/controlled.rs`
- `benches/block_stack_compare/workers/controlled_workers.rs`
- `benches/block_stack_compare/workers/demand_refill.rs`
- `benches/block_stack_compare/workers/lifetime.rs`
- `benches/block_stack_compare/workers/refill_burst.rs`
- `benches/block_stack_compare/workers/synchronized_refill.rs`
- `benches/vma_fragmentation.rs`
- `src/stack/allocator/two_phase_tests.rs`
- `src/stack/allocator_tests.rs`
- `src/stack/diagnostics_released_capacity_tests.rs`
- `src/stack/diagnostics_snapshot_tests.rs`
- `src/stack/diagnostics_tests.rs`
- `src/stack/mapping_tests.rs`
- `src/stack/performance_scale_tests.rs`
- `src/stack/performance_tests.rs`
- `tests/stack_tests.rs`
- `tests/vma_tests.rs`

Se añadieron pruebas Go-inspired para admission, guard pages, cache, contract, recovery, snapshots, trim, VMA parsing y lifecycle/stealing. No obstante, no se declara una sustitución completa hasta comprobar por contrato las pruebas antiguas de mprotect/munmap, partial cleanup, reservas pendientes, reconciliación de VMA, recuperación concurrente, mapeos/guard pages y high-cardinality.

**Gap confirmado por inspección estática del árbol de #43:** el workflow central todavía invoca los tests ignorados `high_vma_preflight_costs` y `vma_preflight_component_costs`, pero esos nombres ya no aparecen en los módulos Go-inspired del árbol. Por ello, la selección puede ejecutar cero tests y debe reescribirse con pruebas reales del backend de producción. Además, el job `VMA fragmentation measurements` consume el target `vma_fragmentation`, mientras el archivo y target `benches/vma_fragmentation.rs` fueron eliminados. Hay que restaurar/reimplementar ese benchmark Go-inspired y mantener sus criterios de muestra, no retirar el job.
 
### 3.5 Benchmarks de comparación

- `benches/vma_fragmentation.rs` era explícitamente Go-inspired y fue eliminado: debe restaurarse o reemplazarse por una versión Go-inspired equivalente.
- `benches/allocator_tournament.rs` comparaba Fixed serial/two-phase, Block/Arena y Go-inspired; se eliminó junto con `benches/block_stack_compare/**`. Debe preservarse una comparación aislada de benchmark si sigue siendo viable sobre las APIs actuales; no puede volver a ser una ruta del runtime ni contaminar los gates de producción.
- Benchmarks Fixed-only restantes se pueden retirar de aceptación funcional si existe disposición explícita y quedan preservados los artefactos históricos pertinentes.

## 4. Las 59 rutas adicionales por divergencia de base

Estas rutas aparecen en la comparación actual #43→#46, pero no en el diff original #41→#43. Son diferencias del historial/base retargeteado y deben rastrearse contra los 71 commits divergentes #37/#40. No se deben atribuir automáticamente a implementación nueva de #43.

| Ruta | Estado | Líneas |
|---|---|---:|
| `benches/stackful_suspension_scale.rs` | added | +198 / -0 |
| `benches/support/migration_allocator.rs` | added | +17 / -0 |
| `benches/support/process_memory.rs` | added | +161 / -0 |
| `benches/support/resume_metrics.rs` | added | +21 / -0 |
| `benches/support/resume_metrics_cpu.rs` | added | +53 / -0 |
| `benches/support/resume_metrics_dispatch.rs` | added | +128 / -0 |
| `benches/support/resume_metrics_validation.rs` | added | +19 / -0 |
| `benches/support/resume_report.rs` | added | +185 / -0 |
| `benches/support/stack_idle.rs` | added | +20 / -0 |
| `benches/support/vma_snapshot.rs` | added | +154 / -0 |
| `benches/support/vma_snapshot_model.rs` | added | +53 / -0 |
| `benches/support/vma_snapshot_read.rs` | added | +100 / -0 |
| `docs/audits/f6-1-resumable-abi-unsafe-audit.md` | added | +115 / -0 |
| `docs/benchmarks/go-runtime-comparison.md` | modified | +45 / -0 |
| `docs/benchmarks/results/2026-12-08-f6-1-stackful-final-evidence.md` | added | +162 / -0 |
| `docs/decisions/013-resumable-context-switching.md` | added | +75 / -0 |
| `docs/decisions/README.md` | modified | +1 / -1 |
| `src/context/abi_resumable_test_support.rs` | added | +109 / -0 |
| `src/context/arch/x86_64.rs` | modified | +1 / -1 |
| `src/context/error.rs` | modified | +40 / -0 |
| `src/context/resumable.rs` | added | +174 / -0 |
| `src/context/resumable/transfer.rs` | added | +134 / -0 |
| `src/context/switch.rs` | modified | +25 / -11 |
| `src/machine/channel/buffer.rs` | added | +54 / -0 |
| `src/machine/channel/errors.rs` | added | +60 / -0 |
| `src/machine/channel/receiver.rs` | added | +89 / -0 |
| `src/machine/worker/dispatch/failure.rs` | added | +49 / -0 |
| `src/machine/worker/dispatch/outcome.rs` | added | +163 / -0 |
| `src/machine/worker/dispatch/task_drop.rs` | added | +60 / -0 |
| `src/metrics/allocation_instrumentation.rs` | added | +188 / -0 |
| `src/metrics/allocation_instrumentation/counters.rs` | added | +37 / -0 |
| `src/metrics/allocation_instrumentation/snapshots.rs` | added | +33 / -0 |
| `src/metrics/allocation_instrumentation/stages.rs` | added | +74 / -0 |
| `src/metrics/allocation_instrumentation/tests.rs` | added | +40 / -0 |
| `src/metrics/mod.rs` | modified | +5 / -1 |
| `src/platform/memory.rs` | modified | +16 / -20 |
| `src/queue/metrics.rs` | added | +30 / -0 |
| `src/routine/context_storage.rs` | modified | +0 / -0 |
| `src/routine/error.rs` | modified | +0 / -0 |
| `src/routine/error/display.rs` | modified | +0 / -0 |
| `src/routine/handle.rs` | modified | +0 / -0 |
| `src/routine/handle/context.rs` | modified | +0 / -0 |
| `src/routine/handle/resumable.rs` | added | +0 / -0 |
| `src/routine/handle/waiting.rs` | added | +0 / -0 |
| `src/routine/lifecycle.rs` | modified | +0 / -0 |
| `src/routine/mod.rs` | modified | +0 / -0 |
| `src/routine/permit.rs` | modified | +0 / -0 |
| `src/routine/permit/transfer.rs` | added | +0 / -0 |
| `src/routine/permit/wait.rs` | added | +0 / -0 |
| `src/routine/wake.rs` | added | +0 / -0 |
| `src/stack/go_inspired/api.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/api/cached.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/cache.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/lease.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/manager.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/pool.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/pool/returning.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/slot.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/span.rs` | modified | +0 / -0 |

## 5. Inventario completo del diff actual #43 contra HEAD #46

Esta tabla es el inventario verificable de los 288 paths calculados por GitHub en la comparación `9bb7dc08236f105af13c62baf3460ce2b30760a5...85a45e3218b2d2d43743e5f6a7c4573a7fae9e29`. Cada ruta debe acabar con una disposición final: integrada sin cambio, integrada con adaptación, reemplazada por equivalente, preservada como histórico o descartada con justificación técnica explícita.

| Ruta | Estado | Líneas + / - |
|---|---|---:|
| `.githooks/pre-commit` | modified | +6 / -1 |
| `.github/workflows/ci.yml` | modified | +1469 / -49 |
| `.github/workflows/f5-4-controlled-benchmark.yml` | removed | +0 / -117 |
| `.github/workflows/go-runtime-comparison.yml` | removed | +0 / -325 |
| `.github/workflows/scheduler-cardinality.yml` | removed | +0 / -126 |
| `AGENTS.md` | modified | +4 / -3 |
| `Cargo.toml` | modified | +19 / -16 |
| `README.md` | modified | +17 / -21 |
| `SPEC.md` | modified | +51 / -77 |
| `STATUS.md` | modified | +16 / -29 |
| `agente_rules.d/90-ci-orquestacion.md` | added | +36 / -0 |
| `benches/allocator_concurrent.rs` | removed | +0 / -176 |
| `benches/allocator_high_cardinality.rs` | removed | +0 / -162 |
| `benches/allocator_high_cardinality/report.rs` | removed | +0 / -150 |
| `benches/allocator_high_cardinality/workers.rs` | removed | +0 / -61 |
| `benches/allocator_tournament.rs` | removed | +0 / -31 |
| `benches/block_stack_compare.rs` | removed | +0 / -31 |
| `benches/block_stack_compare/allocator.rs` | removed | +0 / -101 |
| `benches/block_stack_compare/allocator/create.rs` | removed | +0 / -88 |
| `benches/block_stack_compare/allocator/operations.rs` | removed | +0 / -112 |
| `benches/block_stack_compare/common.rs` | removed | +0 / -74 |
| `benches/block_stack_compare/concurrency.rs` | removed | +0 / -109 |
| `benches/block_stack_compare/concurrency/demand_refill.rs` | removed | +0 / -106 |
| `benches/block_stack_compare/concurrency/lifetime.rs` | removed | +0 / -97 |
| `benches/block_stack_compare/concurrency/refill_burst.rs` | removed | +0 / -112 |
| `benches/block_stack_compare/concurrency/refill_matrix.rs` | removed | +0 / -110 |
| `benches/block_stack_compare/concurrency/refill_scenario.rs` | removed | +0 / -108 |
| `benches/block_stack_compare/concurrency/scenario.rs` | removed | +0 / -71 |
| `benches/block_stack_compare/concurrency/strategy.rs` | removed | +0 / -65 |
| `benches/block_stack_compare/concurrency/synchronized_refill.rs` | removed | +0 / -102 |
| `benches/block_stack_compare/concurrency/timing_helpers.rs` | removed | +0 / -51 |
| `benches/block_stack_compare/handle.rs` | removed | +0 / -42 |
| `benches/block_stack_compare/lifecycle.rs` | removed | +0 / -62 |
| `benches/block_stack_compare/lifecycle/cache.rs` | removed | +0 / -89 |
| `benches/block_stack_compare/lifecycle/retention.rs` | removed | +0 / -141 |
| `benches/block_stack_compare/lifecycle/reuse.rs` | removed | +0 / -59 |
| `benches/block_stack_compare/lifecycle/scale.rs` | removed | +0 / -113 |
| `benches/block_stack_compare/stats.rs` | removed | +0 / -182 |
| `benches/block_stack_compare/stats/process.rs` | removed | +0 / -25 |
| `benches/block_stack_compare/stats/vma.rs` | removed | +0 / -21 |
| `benches/block_stack_compare/timing.rs` | removed | +0 / -70 |
| `benches/block_stack_compare/workers.rs` | removed | +0 / -70 |
| `benches/block_stack_compare/workers/controlled.rs` | removed | +0 / -71 |
| `benches/block_stack_compare/workers/controlled_workers.rs` | removed | +0 / -152 |
| `benches/block_stack_compare/workers/demand_refill.rs` | removed | +0 / -182 |
| `benches/block_stack_compare/workers/lifetime.rs` | removed | +0 / -119 |
| `benches/block_stack_compare/workers/refill_burst.rs` | removed | +0 / -93 |
| `benches/block_stack_compare/workers/synchronized_refill.rs` | removed | +0 / -154 |
| `benches/context_switching.rs` | modified | +6 / -6 |
| `benches/heap_allocations.rs` | modified | +29 / -113 |
| `benches/heap_allocations/allocator.rs` | added | +102 / -0 |
| `benches/machine_dispatch.rs` | modified | +16 / -2 |
| `benches/memory.rs` | modified | +21 / -14 |
| `benches/routine_lifecycle.rs` | modified | +43 / -13 |
| `benches/scale.rs` | modified | +54 / -80 |
| `benches/scheduler/measurement.rs` | modified | +42 / -134 |
| `benches/scheduler/measurement/filter.rs` | added | +64 / -0 |
| `benches/scheduler/measurement/sample.rs` | added | +117 / -0 |
| `benches/scheduler/measurement/scaling.rs` | modified | +13 / -0 |
| `benches/scheduler/measurement/support.rs` | modified | +11 / -1 |
| `benches/scheduler/measurement/warmup.rs` | added | +34 / -0 |
| `benches/scheduler/measurement/watchdog.rs` | added | +51 / -0 |
| `benches/stack_backend_integration.rs` | modified | +15 / -34 |
| `benches/stackful_memory_cycles.rs` | added | +52 / -0 |
| `benches/stackful_migration.rs` | added | +182 / -0 |
| `benches/stackful_ping_pong.rs` | added | +129 / -0 |
| `benches/stackful_suspend_wake.rs` | added | +154 / -0 |
| `benches/stackful_suspension_scale.rs` | added | +198 / -0 |
| `benches/stackful_yield_resume.rs` | added | +166 / -0 |
| `benches/support/counting_allocator.rs` | added | +164 / -0 |
| `benches/support/memory_cycle.rs` | added | +192 / -0 |
| `benches/support/memory_watchdog.rs` | added | +51 / -0 |
| `benches/support/migration_allocator.rs` | added | +17 / -0 |
| `benches/support/process_memory.rs` | added | +161 / -0 |
| `benches/support/resume_metrics.rs` | added | +21 / -0 |
| `benches/support/resume_metrics/measure.rs` | added | +195 / -0 |
| `benches/support/resume_metrics_cpu.rs` | added | +53 / -0 |
| `benches/support/resume_metrics_dispatch.rs` | added | +128 / -0 |
| `benches/support/resume_metrics_validation.rs` | added | +19 / -0 |
| `benches/support/resume_report.rs` | added | +185 / -0 |
| `benches/support/stack_idle.rs` | added | +20 / -0 |
| `benches/support/vma_snapshot.rs` | added | +154 / -0 |
| `benches/support/vma_snapshot_model.rs` | added | +53 / -0 |
| `benches/support/vma_snapshot_read.rs` | added | +100 / -0 |
| `benches/vma_fragmentation.rs` | removed | +0 / -87 |
| `benches/work_stealing.rs` | modified | +27 / -117 |
| `benches/work_stealing/metrics.rs` | added | +85 / -0 |
| `benches/work_stealing/reporting.rs` | added | +152 / -0 |
| `benches/work_stealing/reporting/summary.rs` | added | +80 / -0 |
| `benches/work_stealing/reporting/validation.rs` | added | +175 / -0 |
| `benches/work_stealing/scenarios.rs` | added | +154 / -0 |
| `benchmarks/go-runtime-comparison/main.go` | modified | +65 / -15 |
| `docs/architecture/stack-backend-integration.md` | modified | +16 / -15 |
| `docs/audits/f6-1-resumable-abi-unsafe-audit.md` | added | +115 / -0 |
| `docs/benchmarks/go-runtime-comparison.md` | modified | +45 / -0 |
| `docs/benchmarks/methodology.md` | modified | +10 / -0 |
| `docs/benchmarks/results/2026-12-08-f6-1-stackful-final-evidence.md` | added | +162 / -0 |
| `docs/decisions/011-stack-backend-ownership.md` | modified | +16 / -21 |
| `docs/decisions/013-resumable-context-switching.md` | added | +75 / -0 |
| `docs/decisions/014-worker-local-dispatch-and-wakeup.md` | added | +108 / -0 |
| `docs/decisions/README.md` | modified | +1 / -1 |
| `docs/scheduler.md` | modified | +17 / -21 |
| `docs/stack-management.md` | modified | +1 / -1 |
| `odd/tasks/pr43-worker-owned-f6-1.md` | added | +423 / -0 |
| `scripts/audit-ci-orchestration.py` | added | +151 / -0 |
| `scripts/check-forbidden.sh` | modified | +15 / -14 |
| `scripts/prepare-release.py` | added | +155 / -0 |
| `scripts/run-prepared.py` | added | +123 / -0 |
| `src/context/abi_resumable_test_support.rs` | added | +109 / -0 |
| `src/context/abi_test_support.rs` | modified | +6 / -94 |
| `src/context/abi_test_support/fp.rs` | added | +163 / -0 |
| `src/context/arch/x86_64.rs` | modified | +1 / -1 |
| `src/context/error.rs` | modified | +40 / -0 |
| `src/context/mod.rs` | modified | +10 / -1 |
| `src/context/resumable.rs` | added | +174 / -0 |
| `src/context/resumable/transfer.rs` | added | +134 / -0 |
| `src/context/resumable_tests.rs` | added | +185 / -0 |
| `src/context/switch.rs` | modified | +25 / -11 |
| `src/machine/channel.rs` | added | +87 / -0 |
| `src/machine/channel/buffer.rs` | added | +54 / -0 |
| `src/machine/channel/errors.rs` | added | +60 / -0 |
| `src/machine/channel/receiver.rs` | added | +89 / -0 |
| `src/machine/channel/sender.rs` | added | +60 / -0 |
| `src/machine/channel/tests.rs` | added | +149 / -0 |
| `src/machine/identity.rs` | modified | +1 / -1 |
| `src/machine/join.rs` | modified | +57 / -11 |
| `src/machine/machine.rs` | modified | +22 / -0 |
| `src/machine/mod.rs` | modified | +4 / -0 |
| `src/machine/tests.rs` | modified | +2 / -0 |
| `src/machine/tests/dispatch.rs` | modified | +2 / -0 |
| `src/machine/tests/dispatch/shutdown.rs` | added | +92 / -0 |
| `src/machine/tests/stealing.rs` | added | +151 / -0 |
| `src/machine/tests/stealing/ingress_shards.rs` | added | +94 / -0 |
| `src/machine/tests/stealing/work_source.rs` | added | +100 / -0 |
| `src/machine/thread_manager.rs` | modified | +71 / -44 |
| `src/machine/thread_manager/dispatch.rs` | added | +88 / -0 |
| `src/machine/thread_manager/publication.rs` | added | +60 / -0 |
| `src/machine/worker.rs` | modified | +95 / -45 |
| `src/machine/worker/control.rs` | modified | +41 / -83 |
| `src/machine/worker/control/lifecycle.rs` | added | +133 / -0 |
| `src/machine/worker/control/queue_metrics.rs` | added | +101 / -0 |
| `src/machine/worker/debug.rs` | added | +12 / -0 |
| `src/machine/worker/dispatch.rs` | modified | +100 / -71 |
| `src/machine/worker/dispatch/failure.rs` | added | +49 / -0 |
| `src/machine/worker/dispatch/outcome.rs` | added | +163 / -0 |
| `src/machine/worker/dispatch/task_drop.rs` | added | +60 / -0 |
| `src/machine/worker/dispatch/tests.rs` | modified | +13 / -4 |
| `src/machine/worker/dispatch_api.rs` | added | +85 / -0 |
| `src/machine/worker/execution.rs` | modified | +39 / -119 |
| `src/machine/worker/execution/identity.rs` | added | +27 / -0 |
| `src/machine/worker/execution/lifecycle.rs` | added | +77 / -0 |
| `src/machine/worker/execution/prepare.rs` | added | +65 / -0 |
| `src/machine/worker/execution/selection.rs` | added | +41 / -0 |
| `src/machine/worker/execution/selection/next_task.rs` | added | +150 / -0 |
| `src/machine/worker/execution/selection/notifications.rs` | added | +59 / -0 |
| `src/machine/worker/execution/selection/owner.rs` | added | +58 / -0 |
| `src/machine/worker/execution/tests.rs` | added | +171 / -0 |
| `src/machine/worker/execution/tests/owner_progress.rs` | added | +170 / -0 |
| `src/machine/worker/execution/tests/runqueue.rs` | added | +199 / -0 |
| `src/machine/worker/execution/tests/runqueue_capacity_stealing.rs` | added | +120 / -0 |
| `src/machine/worker/execution/tests/selection.rs` | added | +186 / -0 |
| `src/machine/worker/execution/wake.rs` | added | +30 / -0 |
| `src/machine/worker/execution/worker_loop.rs` | added | +181 / -0 |
| `src/machine/worker/factory.rs` | added | +50 / -0 |
| `src/machine/worker/injector.rs` | added | +177 / -0 |
| `src/machine/worker/notifications.rs` | added | +85 / -0 |
| `src/machine/worker/runqueue.rs` | added | +152 / -0 |
| `src/machine/worker/work_source.rs` | added | +97 / -0 |
| `src/metrics/allocation_instrumentation.rs` | added | +188 / -0 |
| `src/metrics/allocation_instrumentation/counters.rs` | added | +37 / -0 |
| `src/metrics/allocation_instrumentation/snapshots.rs` | added | +33 / -0 |
| `src/metrics/allocation_instrumentation/stages.rs` | added | +74 / -0 |
| `src/metrics/allocation_instrumentation/tests.rs` | added | +40 / -0 |
| `src/metrics/mod.rs` | modified | +5 / -1 |
| `src/metrics/scheduler_stats.rs` | modified | +16 / -88 |
| `src/metrics/scheduler_stats/types.rs` | added | +105 / -0 |
| `src/platform/memory.rs` | modified | +16 / -20 |
| `src/platform/procfs.rs` | modified | +0 / -5 |
| `src/processor/local_queue.rs` | modified | +0 / -3 |
| `src/processor/processor.rs` | modified | +18 / -24 |
| `src/processor/processor/queue_ops.rs` | modified | +3 / -38 |
| `src/processor/tests/admission.rs` | modified | +10 / -4 |
| `src/processor/tests/binding.rs` | modified | +10 / -4 |
| `src/queue/completion.rs` | added | +94 / -0 |
| `src/queue/local.rs` | modified | +0 / -7 |
| `src/queue/metrics.rs` | added | +30 / -0 |
| `src/queue/mod.rs` | modified | +11 / -5 |
| `src/queue/overflow.rs` | modified | +10 / -0 |
| `src/queue/queue.rs` | modified | +0 / -0 |
| `src/queue/queue/dispatch.rs` | added | +0 / -0 |
| `src/queue/queue/metrics_impl.rs` | added | +0 / -0 |
| `src/queue/tests.rs` | modified | +0 / -0 |
| `src/queue/work_item.rs` | modified | +0 / -0 |
| `src/queue/work_item/dispatch.rs` | added | +0 / -0 |
| `src/queue/work_item/drop.rs` | added | +0 / -0 |
| `src/routine/backend_conformance_tests.rs` | modified | +0 / -0 |
| `src/routine/context_storage.rs` | modified | +0 / -0 |
| `src/routine/error.rs` | modified | +0 / -0 |
| `src/routine/error/display.rs` | modified | +0 / -0 |
| `src/routine/handle.rs` | modified | +0 / -0 |
| `src/routine/handle/context.rs` | modified | +0 / -0 |
| `src/routine/handle/production.rs` | modified | +0 / -0 |
| `src/routine/handle/resumable.rs` | added | +0 / -0 |
| `src/routine/handle/waiting.rs` | added | +0 / -0 |
| `src/routine/handle_tests.rs` | modified | +0 / -0 |
| `src/routine/lifecycle.rs` | modified | +0 / -0 |
| `src/routine/mod.rs` | modified | +0 / -0 |
| `src/routine/permit.rs` | modified | +0 / -0 |
| `src/routine/permit/transfer.rs` | added | +0 / -0 |
| `src/routine/permit/wait.rs` | added | +0 / -0 |
| `src/routine/wake.rs` | added | +0 / -0 |
| `src/runtime/mod.rs` | modified | +0 / -0 |
| `src/runtime/worker_ingress.rs` | added | +0 / -0 |
| `src/scheduler/admission.rs` | modified | +0 / -0 |
| `src/scheduler/construction.rs` | added | +0 / -0 |
| `src/scheduler/continuation_queue.rs` | added | +0 / -0 |
| `src/scheduler/lifecycle.rs` | modified | +0 / -0 |
| `src/scheduler/lifecycle/dispatch.rs` | added | +0 / -0 |
| `src/scheduler/lifecycle/drain.rs` | added | +0 / -0 |
| `src/scheduler/lifecycle/shutdown.rs` | added | +0 / -0 |
| `src/scheduler/mod.rs` | modified | +0 / -0 |
| `src/scheduler/pump.rs` | modified | +0 / -0 |
| `src/scheduler/scheduler.rs` | modified | +0 / -0 |
| `src/scheduler/selection.rs` | modified | +0 / -0 |
| `src/scheduler/selection/completion.rs` | added | +0 / -0 |
| `src/scheduler/selection/continuations.rs` | added | +0 / -0 |
| `src/scheduler/selection/sources.rs` | added | +0 / -0 |
| `src/scheduler/selection/wakeups.rs` | added | +0 / -0 |
| `src/scheduler/tests.rs` | modified | +0 / -0 |
| `src/scheduler/tests/f5_2.rs` | modified | +0 / -0 |
| `src/scheduler/tests/f5_2/fairness.rs` | modified | +0 / -0 |
| `src/scheduler/tests/f5_2/publication.rs` | modified | +0 / -0 |
| `src/scheduler/tests/f5_3/metrics.rs` | modified | +0 / -0 |
| `src/scheduler/tests/f5_3/notifications.rs` | modified | +0 / -0 |
| `src/scheduler/tests/f5_3/stress.rs` | modified | +0 / -0 |
| `src/scheduler/tests/f5_4.rs` | modified | +0 / -0 |
| `src/scheduler/tests/stack_backend.rs` | modified | +0 / -0 |
| `src/scheduler/tests/waiting.rs` | added | +0 / -0 |
| `src/scheduler/tests/waiting/migration.rs` | added | +0 / -0 |
| `src/scheduler/tests/waiting/migration/worker_balance.rs` | added | +0 / -0 |
| `src/scheduler/tests/waiting/resumable_panic_stress.rs` | added | +0 / -0 |
| `src/scheduler/tests/waiting/shutdown_stress.rs` | added | +0 / -0 |
| `src/scheduler/tests/waiting/stress.rs` | added | +0 / -0 |
| `src/scheduler/tests/waiting/support.rs` | added | +0 / -0 |
| `src/scheduler/tests/worker_ingress.rs` | added | +0 / -0 |
| `src/scheduler/worker_source.rs` | added | +0 / -0 |
| `src/scheduler/worker_source/availability.rs` | added | +0 / -0 |
| `src/scheduler/worker_source/bridge.rs` | added | +0 / -0 |
| `src/scheduler/worker_source/dispatch.rs` | added | +0 / -0 |
| `src/stack/admission/refresh.rs` | modified | +0 / -0 |
| `src/stack/allocator.rs` | modified | +0 / -0 |
| `src/stack/allocator/two_phase.rs` | modified | +0 / -0 |
| `src/stack/allocator/two_phase_tests.rs` | removed | +0 / -0 |
| `src/stack/allocator_tests.rs` | removed | +0 / -0 |
| `src/stack/backend.rs` | modified | +0 / -0 |
| `src/stack/backend/production.rs` | modified | +0 / -0 |
| `src/stack/backend_tests.rs` | modified | +0 / -0 |
| `src/stack/diagnostics.rs` | modified | +0 / -0 |
| `src/stack/diagnostics_released_capacity_tests.rs` | removed | +0 / -0 |
| `src/stack/diagnostics_snapshot_tests.rs` | removed | +0 / -0 |
| `src/stack/diagnostics_tests.rs` | removed | +0 / -0 |
| `src/stack/go_inspired/admission.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/admission_tests.rs` | added | +0 / -0 |
| `src/stack/go_inspired/api.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/api/cached.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/api/metrics.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/api/spans.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/cache.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/lease.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/manager.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/memory.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/pool.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/pool/returning.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/slot.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/span.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/tests.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/tests/contract_tests.rs` | added | +0 / -0 |
| `src/stack/go_inspired/tests/recovery_tests.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/trim.rs` | modified | +0 / -0 |
| `src/stack/mapping.rs` | modified | +0 / -0 |
| `src/stack/mapping_tests.rs` | removed | +0 / -0 |
| `src/stack/mod.rs` | modified | +0 / -0 |
| `src/stack/performance_scale_tests.rs` | removed | +0 / -0 |
| `src/stack/performance_tests.rs` | removed | +0 / -0 |
| `tests/routine_tests.rs` | modified | +0 / -0 |
| `tests/scheduler_benchmark_selection.rs` | added | +0 / -0 |
| `tests/stack_tests.rs` | removed | +0 / -0 |
| `tests/vma_tests.rs` | removed | +0 / -0 |

## 6. Inventario original del PR #43 contra la base #41

Esta tabla preserva el diff del PR fuente antes del retarget a #46 (229 rutas).

| Ruta | Estado | Líneas + / - |
|---|---|---:|
| `.githooks/pre-commit` | modified | +6 / -1 |
| `.github/workflows/ci.yml` | modified | +928 / -155 |
| `.github/workflows/f5-4-controlled-benchmark.yml` | removed | +0 / -124 |
| `.github/workflows/go-runtime-comparison.yml` | removed | +0 / -329 |
| `.github/workflows/scheduler-cardinality.yml` | removed | +0 / -127 |
| `AGENTS.md` | modified | +4 / -3 |
| `Cargo.toml` | modified | +4 / -29 |
| `README.md` | modified | +17 / -21 |
| `SPEC.md` | modified | +51 / -77 |
| `STATUS.md` | modified | +16 / -29 |
| `agente_rules.d/90-ci-orquestacion.md` | added | +36 / -0 |
| `benches/allocator_concurrent.rs` | removed | +0 / -176 |
| `benches/allocator_high_cardinality.rs` | removed | +0 / -162 |
| `benches/allocator_high_cardinality/report.rs` | removed | +0 / -150 |
| `benches/allocator_high_cardinality/workers.rs` | removed | +0 / -61 |
| `benches/allocator_tournament.rs` | removed | +0 / -31 |
| `benches/block_stack_compare.rs` | removed | +0 / -31 |
| `benches/block_stack_compare/allocator.rs` | removed | +0 / -101 |
| `benches/block_stack_compare/allocator/create.rs` | removed | +0 / -88 |
| `benches/block_stack_compare/allocator/operations.rs` | removed | +0 / -112 |
| `benches/block_stack_compare/common.rs` | removed | +0 / -74 |
| `benches/block_stack_compare/concurrency.rs` | removed | +0 / -109 |
| `benches/block_stack_compare/concurrency/demand_refill.rs` | removed | +0 / -106 |
| `benches/block_stack_compare/concurrency/lifetime.rs` | removed | +0 / -97 |
| `benches/block_stack_compare/concurrency/refill_burst.rs` | removed | +0 / -112 |
| `benches/block_stack_compare/concurrency/refill_matrix.rs` | removed | +0 / -110 |
| `benches/block_stack_compare/concurrency/refill_scenario.rs` | removed | +0 / -108 |
| `benches/block_stack_compare/concurrency/scenario.rs` | removed | +0 / -71 |
| `benches/block_stack_compare/concurrency/strategy.rs` | removed | +0 / -65 |
| `benches/block_stack_compare/concurrency/synchronized_refill.rs` | removed | +0 / -102 |
| `benches/block_stack_compare/concurrency/timing_helpers.rs` | removed | +0 / -51 |
| `benches/block_stack_compare/handle.rs` | removed | +0 / -42 |
| `benches/block_stack_compare/lifecycle.rs` | removed | +0 / -62 |
| `benches/block_stack_compare/lifecycle/cache.rs` | removed | +0 / -89 |
| `benches/block_stack_compare/lifecycle/retention.rs` | removed | +0 / -141 |
| `benches/block_stack_compare/lifecycle/reuse.rs` | removed | +0 / -59 |
| `benches/block_stack_compare/lifecycle/scale.rs` | removed | +0 / -113 |
| `benches/block_stack_compare/stats.rs` | removed | +0 / -182 |
| `benches/block_stack_compare/stats/process.rs` | removed | +0 / -25 |
| `benches/block_stack_compare/stats/vma.rs` | removed | +0 / -21 |
| `benches/block_stack_compare/timing.rs` | removed | +0 / -70 |
| `benches/block_stack_compare/workers.rs` | removed | +0 / -70 |
| `benches/block_stack_compare/workers/controlled.rs` | removed | +0 / -71 |
| `benches/block_stack_compare/workers/controlled_workers.rs` | removed | +0 / -152 |
| `benches/block_stack_compare/workers/demand_refill.rs` | removed | +0 / -182 |
| `benches/block_stack_compare/workers/lifetime.rs` | removed | +0 / -119 |
| `benches/block_stack_compare/workers/refill_burst.rs` | removed | +0 / -93 |
| `benches/block_stack_compare/workers/synchronized_refill.rs` | removed | +0 / -154 |
| `benches/context_switching.rs` | modified | +6 / -6 |
| `benches/heap_allocations.rs` | modified | +29 / -113 |
| `benches/heap_allocations/allocator.rs` | added | +102 / -0 |
| `benches/machine_dispatch.rs` | modified | +16 / -2 |
| `benches/memory.rs` | modified | +21 / -14 |
| `benches/routine_lifecycle.rs` | modified | +43 / -13 |
| `benches/scale.rs` | modified | +54 / -80 |
| `benches/scheduler/measurement.rs` | modified | +42 / -134 |
| `benches/scheduler/measurement/filter.rs` | added | +64 / -0 |
| `benches/scheduler/measurement/sample.rs` | added | +117 / -0 |
| `benches/scheduler/measurement/scaling.rs` | modified | +13 / -0 |
| `benches/scheduler/measurement/support.rs` | modified | +59 / -17 |
| `benches/scheduler/measurement/warmup.rs` | added | +34 / -0 |
| `benches/scheduler/measurement/watchdog.rs` | added | +51 / -0 |
| `benches/stack_backend_integration.rs` | modified | +15 / -34 |
| `benches/stackful_memory_cycles.rs` | modified | +15 / -154 |
| `benches/stackful_migration.rs` | modified | +1 / -1 |
| `benches/stackful_ping_pong.rs` | modified | +3 / -3 |
| `benches/stackful_suspend_wake.rs` | modified | +18 / -17 |
| `benches/stackful_yield_resume.rs` | modified | +25 / -6 |
| `benches/support/counting_allocator.rs` | modified | +3 / -3 |
| `benches/support/memory_cycle.rs` | added | +192 / -0 |
| `benches/support/memory_watchdog.rs` | added | +51 / -0 |
| `benches/support/resume_metrics/measure.rs` | modified | +18 / -8 |
| `benches/vma_fragmentation.rs` | removed | +0 / -87 |
| `benches/work_stealing.rs` | modified | +8 / -197 |
| `benches/work_stealing/metrics.rs` | modified | +42 / -9 |
| `benches/work_stealing/reporting.rs` | added | +152 / -0 |
| `benches/work_stealing/reporting/summary.rs` | added | +80 / -0 |
| `benches/work_stealing/reporting/validation.rs` | added | +175 / -0 |
| `benches/work_stealing/scenarios.rs` | added | +154 / -0 |
| `benchmarks/go-runtime-comparison/main.go` | modified | +65 / -15 |
| `docs/architecture/stack-backend-integration.md` | modified | +16 / -15 |
| `docs/benchmarks/methodology.md` | modified | +10 / -0 |
| `docs/decisions/011-stack-backend-ownership.md` | modified | +16 / -21 |
| `docs/decisions/014-worker-local-dispatch-and-wakeup.md` | modified | +44 / -5 |
| `docs/scheduler.md` | modified | +17 / -21 |
| `docs/stack-management.md` | modified | +1 / -1 |
| `odd/tasks/pr43-worker-owned-f6-1.md` | added | +423 / -0 |
| `scripts/audit-ci-orchestration.py` | added | +151 / -0 |
| `scripts/check-forbidden.sh` | modified | +15 / -14 |
| `scripts/prepare-release.py` | added | +155 / -0 |
| `scripts/run-prepared.py` | added | +123 / -0 |
| `src/context/abi_test_support.rs` | modified | +5 / -94 |
| `src/context/abi_test_support/fp.rs` | added | +163 / -0 |
| `src/context/mod.rs` | modified | +1 / -1 |
| `src/context/resumable_tests.rs` | modified | +2 / -1 |
| `src/machine/channel.rs` | modified | +5 / -0 |
| `src/machine/channel/sender.rs` | modified | +17 / -1 |
| `src/machine/channel/tests.rs` | modified | +100 / -31 |
| `src/machine/identity.rs` | modified | +1 / -1 |
| `src/machine/join.rs` | modified | +1 / -1 |
| `src/machine/machine.rs` | modified | +14 / -0 |
| `src/machine/mod.rs` | modified | +2 / -1 |
| `src/machine/tests.rs` | modified | +2 / -99 |
| `src/machine/tests/dispatch.rs` | modified | +2 / -0 |
| `src/machine/tests/dispatch/shutdown.rs` | added | +92 / -0 |
| `src/machine/tests/stealing.rs` | added | +151 / -0 |
| `src/machine/tests/stealing/ingress_shards.rs` | added | +94 / -0 |
| `src/machine/tests/stealing/work_source.rs` | added | +100 / -0 |
| `src/machine/thread_manager.rs` | modified | +57 / -93 |
| `src/machine/thread_manager/dispatch.rs` | added | +88 / -0 |
| `src/machine/thread_manager/publication.rs` | added | +60 / -0 |
| `src/machine/worker.rs` | modified | +63 / -186 |
| `src/machine/worker/control.rs` | modified | +29 / -111 |
| `src/machine/worker/control/lifecycle.rs` | added | +133 / -0 |
| `src/machine/worker/control/queue_metrics.rs` | added | +101 / -0 |
| `src/machine/worker/debug.rs` | added | +12 / -0 |
| `src/machine/worker/dispatch.rs` | modified | +52 / -90 |
| `src/machine/worker/dispatch/tests.rs` | modified | +13 / -4 |
| `src/machine/worker/dispatch_api.rs` | added | +85 / -0 |
| `src/machine/worker/execution.rs` | modified | +28 / -266 |
| `src/machine/worker/execution/identity.rs` | added | +27 / -0 |
| `src/machine/worker/execution/lifecycle.rs` | added | +77 / -0 |
| `src/machine/worker/execution/prepare.rs` | added | +65 / -0 |
| `src/machine/worker/execution/selection.rs` | added | +41 / -0 |
| `src/machine/worker/execution/selection/next_task.rs` | added | +150 / -0 |
| `src/machine/worker/execution/selection/notifications.rs` | added | +59 / -0 |
| `src/machine/worker/execution/selection/owner.rs` | added | +58 / -0 |
| `src/machine/worker/execution/tests.rs` | modified | +138 / -7 |
| `src/machine/worker/execution/tests/owner_progress.rs` | added | +170 / -0 |
| `src/machine/worker/execution/tests/runqueue.rs` | added | +199 / -0 |
| `src/machine/worker/execution/tests/runqueue_capacity_stealing.rs` | added | +120 / -0 |
| `src/machine/worker/execution/tests/selection.rs` | added | +186 / -0 |
| `src/machine/worker/execution/wake.rs` | added | +30 / -0 |
| `src/machine/worker/execution/worker_loop.rs` | added | +181 / -0 |
| `src/machine/worker/factory.rs` | added | +50 / -0 |
| `src/machine/worker/injector.rs` | added | +177 / -0 |
| `src/machine/worker/notifications.rs` | added | +85 / -0 |
| `src/machine/worker/runqueue.rs` | added | +152 / -0 |
| `src/machine/worker/work_source.rs` | added | +97 / -0 |
| `src/metrics/scheduler_stats.rs` | modified | +11 / -132 |
| `src/metrics/scheduler_stats/types.rs` | added | +105 / -0 |
| `src/platform/procfs.rs` | modified | +0 / -5 |
| `src/processor/local_queue.rs` | modified | +0 / -3 |
| `src/processor/processor.rs` | modified | +2 / -1 |
| `src/processor/processor/queue_ops.rs` | modified | +2 / -21 |
| `src/processor/tests/admission.rs` | modified | +9 / -3 |
| `src/processor/tests/binding.rs` | modified | +9 / -3 |
| `src/queue/completion.rs` | modified | +6 / -0 |
| `src/queue/local.rs` | modified | +0 / -7 |
| `src/queue/mod.rs` | modified | +1 / -0 |
| `src/queue/overflow.rs` | modified | +3 / -0 |
| `src/queue/queue.rs` | modified | +41 / -7 |
| `src/queue/queue/dispatch.rs` | modified | +10 / -26 |
| `src/queue/queue/metrics_impl.rs` | modified | +4 / -1 |
| `src/queue/tests.rs` | modified | +60 / -12 |
| `src/queue/work_item.rs` | modified | +53 / -24 |
| `src/queue/work_item/dispatch.rs` | added | +86 / -0 |
| `src/queue/work_item/drop.rs` | added | +52 / -0 |
| `src/routine/backend_conformance_tests.rs` | modified | +46 / -75 |
| `src/routine/handle/production.rs` | modified | +1 / -5 |
| `src/routine/handle_tests.rs` | modified | +0 / -34 |
| `src/runtime/mod.rs` | modified | +51 / -12 |
| `src/runtime/worker_ingress.rs` | added | +28 / -0 |
| `src/scheduler/admission.rs` | modified | +40 / -12 |
| `src/scheduler/construction.rs` | modified | +95 / -15 |
| `src/scheduler/continuation_queue.rs` | added | +95 / -0 |
| `src/scheduler/lifecycle.rs` | modified | +46 / -87 |
| `src/scheduler/lifecycle/dispatch.rs` | added | +35 / -0 |
| `src/scheduler/lifecycle/drain.rs` | modified | +47 / -23 |
| `src/scheduler/lifecycle/shutdown.rs` | added | +49 / -0 |
| `src/scheduler/mod.rs` | modified | +40 / -12 |
| `src/scheduler/pump.rs` | modified | +146 / -112 |
| `src/scheduler/scheduler.rs` | modified | +65 / -63 |
| `src/scheduler/selection.rs` | modified | +3 / -186 |
| `src/scheduler/selection/completion.rs` | modified | +28 / -8 |
| `src/scheduler/selection/continuations.rs` | modified | +92 / -77 |
| `src/scheduler/selection/sources.rs` | added | +28 / -0 |
| `src/scheduler/selection/wakeups.rs` | added | +72 / -0 |
| `src/scheduler/tests.rs` | modified | +36 / -17 |
| `src/scheduler/tests/f5_2.rs` | modified | +10 / -3 |
| `src/scheduler/tests/f5_2/fairness.rs` | modified | +64 / -11 |
| `src/scheduler/tests/f5_2/publication.rs` | modified | +11 / -8 |
| `src/scheduler/tests/f5_3/metrics.rs` | modified | +30 / -11 |
| `src/scheduler/tests/f5_3/notifications.rs` | modified | +11 / -12 |
| `src/scheduler/tests/f5_3/stress.rs` | modified | +21 / -2 |
| `src/scheduler/tests/f5_4.rs` | modified | +8 / -9 |
| `src/scheduler/tests/stack_backend.rs` | modified | +70 / -103 |
| `src/scheduler/tests/waiting.rs` | modified | +84 / -66 |
| `src/scheduler/tests/waiting/migration.rs` | modified | +0 / -0 |
| `src/scheduler/tests/waiting/migration/worker_balance.rs` | added | +0 / -0 |
| `src/scheduler/tests/waiting/resumable_panic_stress.rs` | modified | +0 / -0 |
| `src/scheduler/tests/waiting/shutdown_stress.rs` | modified | +0 / -0 |
| `src/scheduler/tests/waiting/stress.rs` | modified | +0 / -0 |
| `src/scheduler/tests/waiting/support.rs` | added | +0 / -0 |
| `src/scheduler/tests/worker_ingress.rs` | added | +0 / -0 |
| `src/scheduler/worker_source.rs` | added | +0 / -0 |
| `src/scheduler/worker_source/availability.rs` | added | +0 / -0 |
| `src/scheduler/worker_source/bridge.rs` | added | +0 / -0 |
| `src/scheduler/worker_source/dispatch.rs` | added | +0 / -0 |
| `src/stack/admission/refresh.rs` | modified | +0 / -0 |
| `src/stack/allocator.rs` | modified | +0 / -0 |
| `src/stack/allocator/two_phase.rs` | modified | +0 / -0 |
| `src/stack/allocator/two_phase_tests.rs` | removed | +0 / -0 |
| `src/stack/allocator_tests.rs` | removed | +0 / -0 |
| `src/stack/backend.rs` | modified | +0 / -0 |
| `src/stack/backend/production.rs` | modified | +0 / -0 |
| `src/stack/backend_tests.rs` | modified | +0 / -0 |
| `src/stack/diagnostics.rs` | modified | +0 / -0 |
| `src/stack/diagnostics_released_capacity_tests.rs` | removed | +0 / -0 |
| `src/stack/diagnostics_snapshot_tests.rs` | removed | +0 / -0 |
| `src/stack/diagnostics_tests.rs` | removed | +0 / -0 |
| `src/stack/go_inspired/admission.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/admission_tests.rs` | added | +0 / -0 |
| `src/stack/go_inspired/api/metrics.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/api/spans.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/memory.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/tests.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/tests/contract_tests.rs` | added | +0 / -0 |
| `src/stack/go_inspired/tests/recovery_tests.rs` | modified | +0 / -0 |
| `src/stack/go_inspired/trim.rs` | modified | +0 / -0 |
| `src/stack/mapping.rs` | modified | +0 / -0 |
| `src/stack/mapping_tests.rs` | removed | +0 / -0 |
| `src/stack/mod.rs` | modified | +0 / -0 |
| `src/stack/performance_scale_tests.rs` | removed | +0 / -0 |
| `src/stack/performance_tests.rs` | removed | +0 / -0 |
| `tests/routine_tests.rs` | modified | +0 / -0 |
| `tests/scheduler_benchmark_selection.rs` | added | +0 / -0 |
| `tests/stack_tests.rs` | removed | +0 / -0 |
| `tests/vma_tests.rs` | removed | +0 / -0 |

## 7. Orden operativo acordado

1. Revisar y clasificar el inventario de 288 rutas, validar las adiciones/modificaciones y no descartar una eliminación con cobertura necesaria.
2. Integrar el trabajo de #43 en la rama del PR #46, con historia rastreable; no fusionar a `main`.
3. Reconciliar de forma explícita los 71 commits ausentes de la línea #41 respecto de #37/#40, incluyendo código, tests, benchmarks, workflows, ADRs, docs y artefactos.
4. **Solo al final**, corregir los fallos acumulados de CI en #46 y ejecutar las matrices completas sobre el SHA final. No reducir samples, umbrales, cardinalidad, repeticiones ni assertions; no usar `continue-on-error`, filtros que ejecuten cero tests ni gates condicionales para ocultar fallos.

**Estado de transferencia:** AUDITADA PARCIALMENTE; integración física pendiente.  
**Estado gates F6.1:** OPEN.  
**Prohibido:** merge a `main`, borrado de ramas fuente, cierre de gates sin evidencia.


## 8. Resultado final de integración a #46 (2026-12-12)

- El inventario de 288 rutas del compare #43 contra el HEAD #46 preintegración fue incorporado en un merge commit de dos padres: `ed30ae1b84f34d56970a2b3c29977554e70cfb85`. Primer padre: HEAD consolidado anterior `caa5d083279faf958715a5e29f9ba7b744ac6fda`; segundo padre: HEAD fuente #43 `85a45e3218b2d2d43743e5f6a7c4573a7fae9e29`.
- El merge aplicó las 288 rutas del delta calculado; 16 eran conflictos de tres vías y recibieron disposición explícita. Se conservaron mejoras de CI/seguridad preexistentes y la versión de worker F6.1 con reportes de panic.
- PR #43 ahora está **merged en la rama #46**, no en `main`. La rama de trabajo y el historial fuente siguen disponibles.
- La segunda integración incorporó el HEAD #37/#40 en el merge `41e54363132f69e7616223e6bb8eeed144f8d0ef`, y el manifiesto de 71 commits está en [f6-1-pr37-pr41-ancestry-reconciliation.md](./f6-1-pr37-pr41-ancestry-reconciliation.md).
- En el HEAD `41e54363132f69e7616223e6bb8eeed144f8d0ef`, las comparaciones de #37/#40, #41 y #43 contra #46 reportaron `behind=0`. La historia está incorporada; la revisión funcional y la validación de gates siguen abiertas.
- La corrección de los fallos de CI sigue diferida hasta el final, directamente en #46. La campaña final aún debe restaurar/sustituir el benchmark Go-inspired VMA y reemplazar los filtros de tests obsoletos sin reducir cobertura.

**Estado actualizado:** transferencias de historia y código integradas en #46; revisión funcional exhaustiva, fixes finales de CI y aceptación F6.1 pendientes. No declarar ningún gate cerrado.


## 11. Worker-owned execution and benchmark follow-up

See [f6-1-worker-autonomous-dispatch-review.md](f6-1-worker-autonomous-dispatch-review.md) for the source-level map of Processor queue removal, autonomous worker dispatch, test migration, benchmark migration, and remaining gates. These changes are in the #46 branch; they have not yet been compile/test/benchmark validated on the final SHA. Work-stealing source attribution and C-03 remain open. CI fixes remain intentionally deferred until the final #46 validation stage.
