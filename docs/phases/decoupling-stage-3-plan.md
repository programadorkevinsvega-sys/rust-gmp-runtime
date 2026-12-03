# Informe de planificación — Etapa 3: Machine ↔ Processor

**Estado:** iniciada por autorización explícita del usuario; auditoría y planificación en curso. No hay cambios funcionales implementados ni PR de implementación abierto.
**Rama de trabajo:** `stage-3/machine-processor-boundary`.
**Base auditada:** `main` en `c748583049dee40ef9b77a0042fc473ac274badc`.
**CI de base:** run #247, 6/6 jobs exitosos (Tests, Formatting, Documentation, Architectural boundaries, Clippy, Forbidden patterns).
**Decisión arquitectónica:** [ADR 009](../decisions/009-machine-processor-boundary.md).

## 1. Objetivo

Separar el ciclo de vida de Machines (threads nativos) de la capacidad lógica Processor, retirando la asociación permanente M-P de la administración de Machine. La etapa cambia ownership y dependencias; no implementa planificación ni altera la semántica one-shot existente.

## 2. Inventario de acoplamiento actual

| Archivo | Acoplamiento observado |
|---|---|
| `src/machine/thread_manager.rs` | `MachineManager` retiene `Arc<ProcessorPool>`, enumera Processors y crea un Worker por Processor. |
| `src/machine/worker.rs` | `Worker::spawn` recibe `ProcessorId` y `Arc<ProcessorPool>`. |
| `src/machine/worker/execution.rs` | El worker resuelve el Processor, hace `bind_current()` y retiene `ProcessorBinding` durante el loop. |
| `src/machine/worker/control.rs` | `WorkerControl` conserva `ProcessorId`. |
| `src/machine/machine.rs` | `MachineSnapshot` expone `processor_id`; estados describen el Processor asignado. |
| `src/machine/error.rs` | El error de Machine incluye `EmptyProcessorPool`. |
| `src/processor/processor.rs` | Processor mantiene ownership por `ThreadId`, mutex, cola y guard no-Send; no importa Machine. |
| `src/processor/processor_pool.rs` | Pool crea y expone Processors en orden estable; no importa Machine. |
| `src/processor/local_queue.rs` | Cola local y deduplicación pertenecen al Processor. |
| `src/machine/tests.rs` | Verifica asociación uno-a-uno, TLS de Machine y liberación de Processor al drop. |
| `src/machine/tests/dispatch.rs` | Dispatch, concurrencia, panic, shutdown y rechazo por MachineId. |
| `src/processor/tests.rs` | Binding exclusivo, cola y publicación remota independientes. |
| `docs/decisions/008-processor-scheduler-boundary.md` | Establece la frontera Scheduler → Processor/Machine, pero conserva la asociación M-P en Worker. |

## 3. Hallazgo arquitectónico principal

El worker mantiene un ProcessorBinding durante toda su vida, pero el dispatch one-shot usa un canal directo de comandos y no consume la cola local. Por ello, el vínculo actual impone una dependencia de ciclo de vida sin ser parte del camino de ejecución. MachineManager también determina la cardinalidad de Machines indirectamente a partir del número de Processors.

## 4. Alcance propuesto de implementación

1. Hacer que MachineManager cree Machines a partir de una cantidad explícita, sin recibir ni retener ProcessorPool.
2. Retirar ProcessorId de Worker, WorkerControl y MachineSnapshot.
3. Retirar la resolución/binding de Processor del loop de ejecución de Machine.
4. Mantener ProcessorPool y ProcessorBinding autónomos, con los contratos y pruebas existentes.
5. Añadir guard arquitectónico bidireccional Machine ↔ Processor.
6. Adaptar todos los call sites, tests, benchmarks y documentación.
7. Mantener intactos dispatch_to, ExecutionPermit, context switching, join, panic, shutdown y rollback.

## 5. Fuera de alcance

Scheduler real, loop de planificación, asignación M-P, colas globales/injection, Work Stealing, parking/unparking, fairness, yield/reanudación, preemption, timers, I/O, nuevas primitivas, nuevas dependencias y optimizaciones de rendimiento.

## 6. Criterios de aceptación

- Machine no importa ni almacena tipos de Processor y viceversa.
- Machine IDs y Processor IDs tienen ciclos de vida independientes.
- Se puede crear cualquier cardinalidad positiva de Machines y Processors de forma independiente.
- Tests de Machine no necesitan ProcessorPool; tests de Processor no necesitan MachineManager.
- El binding de Processor sigue siendo exclusivo y thread-bound.
- Dispatch one-shot conserva ejecución exactly-once, errores, panic, rollback y shutdown.
- CI ejecuta los seis controles existentes y el guard bidireccional.
- Informe final documenta resultados reales y limitaciones.
- No se fusiona el PR ni se inicia etapa 4 sin autorización explícita.

## 7. Riesgos y decisiones pendientes de auditoría

- Revisar todos los call sites de MachineManager fuera de los archivos ya inspeccionados antes de cambiar la firma pública.
- Revisar si snapshots/documentación/benchmarks dependen de processor_id.
- Verificar que ningún contrato de F4 exija asociación permanente uno-a-uno; si lo exige, detener la implementación y resolver el conflicto antes de modificar comportamiento.
- Mantener claro que Processor queue no se consume en esta etapa: hacerlo sería Scheduler y está expresamente excluido.
- Revisar los errores de startup/shutdown para no degradar rollback al eliminar la inicialización del binding.

## 8. Estado de ejecución

- [x] CI base verificado 6/6.
- [x] Rama de etapa 3 creada desde el HEAD auditado.
- [x] Inventario inicial de Machine/Processor y pruebas revisado.
- [x] ADR 009 redactado con frontera y criterios.
- [ ] Auditoría de todos los call sites y contratos F4.
- [ ] Implementación.
- [ ] Tests y guard arquitectónico.
- [ ] CI 6/6 verde.
- [ ] Informe final y aprobación humana.

**Nota:** este documento no declara la etapa cerrada ni autoriza merge. Es el plan de trabajo para la implementación controlada.
