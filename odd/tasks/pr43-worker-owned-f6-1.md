# PR #43 — Worker-owned F6.1 dispatch
Objetivo: completar la migración de selección y ejecución a workers sin cerrar F6.1 mientras haya gates pendientes.
Rama: `feat/f6-1-worker-owned-dispatch`, base `perf/f6-1-worker-wakeup-queues` (#41).
Entrega: `ask-on-risk`; tests rápidos locales, suites completas, benchmarks y matrices largas en GitHub Actions.
Riesgo: items 3 y 5 por contratos compartidos y ausencia de tests que cubran regresiones de concurrencia.

## Specs

### S1 — Mantener exclusivamente la rama de PR #43
Solicitud original: `continua`
Criterio: trabajar sobre `feat/f6-1-worker-owned-dispatch`, base actual sobre `perf/f6-1-worker-wakeup-queues`; no modificar ni fusionar PR #43 sin autorización separada.

### S2 — Implementar runqueues propietarias para WorkItem
Solicitud original: `Implementar las runqueues propietarias de cada worker para WorkItem, no solamente para DispatchTask.`
Criterio: el fast path local usa exclusivamente una runqueue propietaria sin `Mutex`; no quedan runqueues de `DispatchTask` como unidad de scheduling. Los productores externos publican en un Injector concurrente no casero.

### S3 — Eliminar Mutex del fast path y usar Injector concurrente
Solicitud original: `Eliminar el Mutex del fast path del propietario. Los productores externos deben publicar mediante un Injector concurrente.`
Criterio: no se usa una implementación casera de deque presentada como lock-free. El código de PR #43 conserva `crossbeam-deque` o reemplaza su uso por un contenedor explícitamente sincronizado y probado; no se entrega una copia Chase-Lev.

### S4 — Mover selección, ejecución y stealing a workers
Solicitud original: `Trasladar la selección, ejecución y work-stealing a los workers. El pump central no debe seleccionar trabajo.`
Criterio: workers hacen pop local, selección de fuentes, claim, execution, continuation, y stealing; el pump deja de ser motor de selección/dispatch.

### S5 — Completar semántica concurrente
Solicitud original: `Completar publicación exactamente una vez, exclusión de ejecución, wake/resume, equidad y prevención de starvation.`
Criterio: pruebas de exactamente una vez, doble claim, wake-before-park, lost wakeup, fairness 90/10 y 100/0, starvation, push/pop/steal/growth/reclamation y shutdown.

### S6 — Probar producción y comparar Fixed Stack
Solicitud original: `Completar benchmarks y pruebas con el backend Go-inspired de producción. Fixed Stack permanece para comparación.`
Criterio: CI ejecuta las suites largas y benchmarks; no se ejecutan benchmarks o suites lentas localmente.

### S7 — Conservar artefactos y gates
Solicitud original: `Conseguir CI completamente verde sobre el último commit y conservar los artefactos de evidencia.`
Criterio: el último commit tiene `formal gate`, tests, benchmarks y artifacts verdes. Los gates actuales de stealing, quantum 1, asignaciones/resume siguen abiertos hasta demostrarlos.

## Tasks
- T1 | S2-S3 | inline | done | commit: `9494dbb` — Definir el reemplazo std-only explícitamente sincronizado y tests de contención/publicación.
- T2 | S2-S4 | inline | pending | commit: pending — Implementar runqueues WorkItem y selección worker-side.
- T3 | S4-S5 | inline | pending | commit: pending — Retirar selección central y completar wake/claim/stealing.
- T4 | S5-S7 | inline | pending | commit: pending — Completar pruebas de carreras, fairness, starvation y shutdown.
- T5 | S6-S7 | inline | pending | commit: pending — Ajustar CI/benchmarks, subir el SHA final y conservar artifacts.

## Log
- L1: `continua` — continuación aprobada después del cierre técnico y aprobación explícita de Fase 5.
- L2: Fase 5 aprobada por el usuario el 2026-12-10; el tag `phase-5-complete` queda reservado a una persona.
- L3: El PR #43 está abierto, Draft, base `perf/f6-1-worker-wakeup-queues`, head `feat/f6-1-worker-owned-dispatch`, SHA local/remoto `093ac698aa33bfe93ede8922ee444f8016aa0b13`.
- L4: El body de #43 declara abiertos los gates de runqueues, pump, exactly-once, wake/park, métricas y CI.
- L5: Una modificación documental previa ya existe en `docs/decisions/014-worker-local-dispatch-and-wakeup.md`; se conserva hasta integrar la decisión final de contenedores.
- L6: El último CI visible de #43 presentó fallos en work-stealing, stackful resume allocations y resume/stealing gates; no se iniciará desde una interpretación antigua ni se ejecutarán benchmarks largos localmente.
- L7: Se confirmó RED→GREEN para el primer cambio std-only: `worker_runqueue_owner_pop_and_peer_steal_once` falló antes de la implementación y pasó después. `cargo test --lib machine::worker::execution` pasó 3/3 y `cargo clippy --lib --all-features -- -D warnings`, formato, patrones prohibidos y diff check pasan.
- L8: La prueba de exactly-once falló inicialmente con `worker exited before dispatch completed`; se añadió drenaje de runqueues/Injector/steals en `WorkerCommand::Stop`. La matriz completa se detuvo localmente por superar 120 segundos y queda para CI, según instrucción de no ejecutar suites largas localmente.
- L9: El run nuevo de CI mostró un fallo real en `Stackful allocation bytes`; los tres workflows nuevos de PR #43 fueron cancelados. Se añadió un monitor `Fail-fast cancellation monitor` en `.github/workflows/ci.yml` que consulta los jobs del run y cancela el workflow completo ante `failure`, `timed_out` o `startup_failure`.
