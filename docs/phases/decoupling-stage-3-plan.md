# Informe de planificación — Etapa 3: Machine ↔ Processor

**Estado:** implementación, auditoría técnica y validación CI completadas en `stage-3/machine-processor-boundary`; PR #18 abierto en borrador, sin merge y pendiente de aprobación humana.
**Rama:** `stage-3/machine-processor-boundary`.
**Base auditada:** `main` en `c748583049dee40ef9b77a0042fc473ac274badc`.
**CI vigente del HEAD `48fabd78caa86064a7093b074ddcce8a4a4a1b30`:** push run #289 (`47059960253`) y pull_request run #290 (`47059965133`), ambos completados con éxito, 6/6 jobs (Tests, Formatting, Documentation, Architectural boundaries, Clippy, Forbidden patterns).
**Decisión:** [ADR 009](../decisions/009-machine-processor-boundary.md).

## 1. Objetivo

Separar ownership y administración de Machines (threads nativos) y Processors (capacidad lógica), moviendo la asociación M-P existente a una capa de composición explícita. Se preserva el contrato de F4: un Processor por worker Machine durante su vida. No se implementa Scheduler ni se cambia el comportamiento one-shot.

## 2. Inventario de acoplamiento actual

| Archivo | Acoplamiento observado |
|---|---|
| `src/machine/thread_manager.rs` | `MachineManager` retiene `Arc<ProcessorPool>`, enumera Processors y crea un Worker por Processor. |
| `src/machine/worker.rs` | `Worker::spawn` recibe `ProcessorId` y `Arc<ProcessorPool>`. |
| `src/machine/worker/execution.rs` | El worker resuelve Processor, hace `bind_current()` y retiene `ProcessorBinding` durante el loop. |
| `src/machine/worker/control.rs` | `WorkerControl` conserva `ProcessorId`. |
| `src/machine/machine.rs` | `MachineSnapshot` expone `processor_id`; estados describen el Processor asignado. |
| `src/machine/error.rs` | El error de Machine incluye `EmptyProcessorPool`. |
| `src/processor/processor.rs` | Processor mantiene ownership por `ThreadId`, mutex, cola y guard no-Send; no importa Machine. |
| `src/processor/processor_pool.rs` | Pool crea y expone Processors en orden estable; no importa Machine. |
| `src/processor/local_queue.rs` | Cola local y deduplicación pertenecen al Processor. |
| `src/machine/tests.rs` | Verifica asociación uno-a-uno, TLS de Machine y liberación de Processor al drop. |
| `src/machine/tests/dispatch.rs` | Dispatch, concurrencia, panic, shutdown y rechazo por MachineId. |
| `src/machine/tests/dispatch/stress.rs` | Stress de 1/2/4 M, 128/1.000/10.000 G y verificación de Processor liberado. |
| `src/processor/tests.rs` | Binding exclusivo, cola y publicación remota independientes. |
| `benches/machine_dispatch.rs` | Bench integrado construye MachineManager a partir de ProcessorPool. |
| `benches/machine_dispatch_stabilized.rs` | Harness integrado repite la misma composición. |
| `benches/machine_dispatch_stabilized/stages.rs` | Bench aislado de Processor queue y binding; no necesita Machine. |
| `docs/decisions/008-processor-scheduler-boundary.md` | Define Scheduler → Processor/Machine, pero conserva asociación M-P dentro de Worker. |

La búsqueda de código en el repositorio encontró 13 referencias de `MachineManager`, 6 de `processor_id`, 13 de `ProcessorPool` y 4 de `ProcessorBinding`. Los call sites están en los módulos anteriores, STATUS, PHASES, ADR 008 y benchmarks; se comprobarán nuevamente durante implementación.

## 3. Hallazgo arquitectónico principal

El worker mantiene un ProcessorBinding durante toda su vida, pero el dispatch one-shot usa un canal directo de comandos y no consume la cola local. La asociación sí forma parte del contrato de F4.2/F4.3 y debe preservarse. El defecto es que MachineManager, Worker y sus snapshots administran/conocen directamente Processor, en lugar de delegar esa composición.

## 4. Alcance de implementación

1. Hacer que MachineManager administre threads/commands/state/stop/join sin tipos Processor.
2. Introducir `runtime::MachineProcessorManager` como capa de composición, que retenga ProcessorPool y MachineManager, cree un worker por Processor y proporcione el bootstrap para adquirir/mantener el binding en el thread propietario.
3. Hacer genérico/abstracto el bootstrap del Worker para que Machine no importe Processor.
4. Retirar ProcessorId de WorkerControl y MachineSnapshot; exponer la asociación mediante snapshot compuesto de la capa de composición cuando corresponda.
5. Mantener ProcessorPool y ProcessorBinding autónomos.
6. Añadir guard arquitectónico bidireccional: los dominios Machine y Processor no se importan entre sí; la composición explícita puede depender de ambos.
7. Adaptar call sites, pruebas, benchmarks, documentación y mapa de módulos.
8. Mantener dispatch_to, ExecutionPermit, context switching, join, panic, shutdown, rollback y topología M-P existentes.

## 5. Fuera de alcance

Scheduler real, loop de planificación, selección/asignación dinámica M-P, colas globales/injection, Work Stealing, parking/unparking, fairness, yield/reanudación, preemption, timers, I/O, nuevas primitivas, nuevas dependencias y optimizaciones de rendimiento.

## 6. Criterios de aceptación

- Machine puro no importa ni almacena tipos Processor; Processor puro no importa ni almacena tipos Machine.
- La asociación M-P existente se conserva y vive en la capa de composición.
- El binding se adquiere y libera en el thread propietario; nunca se transfiere.
- Tests unitarios de Machine pueden correr sin ProcessorPool y tests de Processor sin MachineManager.
- Tests de composición verifican cardinalidad uno-a-uno, asociación, rollback y shutdown.
- Dispatch one-shot conserva ejecución exactly-once, errores, panic, rollback y shutdown.
- CI ejecuta los seis controles existentes y el guard bidireccional.
- Informe final documenta resultados reales y limitaciones.
- No se fusiona el PR ni se inicia etapa 4 sin autorización explícita.

## 7. Riesgos y restricciones de F4

PHASES.md F4.2 exige asociación/desasociación M-P y F4.3 exige pruebas de esa asociación. Por ello, eliminar el vínculo o permitir cardinalidades independientes en la ruta integrada sería una regresión contractual y queda descartado. La refactorización debe conservar el comportamiento de F4 y mover únicamente el ownership de la composición.

El guard arquitectónico debe permitir la única capa de composición y no debe bloquear el flujo de bootstrap por falso positivo. El bootstrap no puede devolver un ProcessorBinding a otro thread: debe adquirirlo, retenerlo y soltarlo localmente dentro del worker.

## 8. Estado

- [x] CI base verificado 6/6.
- [x] Rama creada desde el HEAD auditado.
- [x] Inventario inicial de Machine/Processor, pruebas y benchmarks revisado.
- [x] Contrato F4 revisado; se corrigió el diseño inicial para preservar asociación M-P.
- [x] ADR 009 y plan actualizados.
- [x] Auditoría de call sites completa: búsquedas de código confirmaron referencias en Machine/Processor, STATUS, PHASES, ADR 008 y dos benchmarks integrados; se revisaron los tests de dispatch/stress y el contrato F4.2/F4.3.
- [x] Se identificó `src/runtime` como scaffold disponible para alojar la composición sin contaminar los dominios puros.
- [x] Implementación inicial: MachineManager desacoplado de Processor mediante bootstrap thread-bound; composición y snapshot M-P trasladados a runtime.
- [x] Tests de integración migrados a MachineProcessorManager y test unitario de MachineManager que ejecuta dispatch sin Processor.
- [x] Guard bidireccional Machine ↔ Processor integrado al job de fronteras arquitectónicas.
- [x] CI final 6/6 verde en push run #289 y pull_request run #290 sobre `48fabd78caa86064a7093b074ddcce8a4a4a1b30`.
- [x] Informe técnico de etapa 3 publicado.
- [x] Auditoría final y CI 6/6 completados en ambos eventos sobre el HEAD definitivo.\n- [ ] Aprobación humana para retirar el borrador y autorizar merge.

**Nota:** el cierre técnico está listo para revisión humana. La etapa no se declara cerrada ni se fusiona sin aprobación explícita.
