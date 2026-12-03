# PHASE REPORT

**Estado:** criterios técnicos satisfechos y cierre de etapa 2 aprobado por el usuario en esta conversación. PR #17 permanece abierto y sin fusionar; la etapa 3 sigue bloqueada hasta integrar este PR.
**PR:** [#17 — refactor(scheduler): separate Processor ingress from Machine routing](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/17).
**Alcance:** etapa 2 del plan de desacoplamiento arquitectónico. No corresponde a la F2 funcional de rutinas y stacks, que ya tiene su propio informe.

## 1. Phase

Etapa 2 — Frontera Processor ↔ Scheduler y separación de Machine routing.

## 2. Objectives

- Permitir publicar trabajo en la cola local de un Processor desde un thread distinto al que mantiene su binding.
- Mantener el consumo de la cola y la consulta de su longitud restringidos al thread propietario mediante ProcessorBinding.
- Eliminar la política de selección de worker de MachineManager y exponer destinos MachineId estables.
- Hacer que el transporte one-shot ejecute el comando en el Machine explícitamente seleccionado sin insertar y retirar artificialmente la misma rutina de la cola local.
- Mantener la dirección de dependencias Scheduler → Processor/Machine; Processor y Machine no deben depender de Scheduler.
- Preparar la integración futura del Scheduler sin implementar Scheduler, scheduler loop ni cambios al modelo observable G-M-P.

## 3. Architecture

- **Processor:** conserva LocalQueue, el conjunto de IDs para evitar duplicados y la validación del estado Runnable. `Processor::enqueue` serializa publicación y detección de duplicados mediante el mutex interno. La publicación no transfiere ni modifica el binding.
- **ProcessorBinding:** representa el lado consumidor. `dequeue` y `queue_len` verifican el thread propietario y el estado de asociación antes de acceder a la cola.
- **MachineManager:** expone `machine_ids()` y `dispatch_to(MachineId, ...)`. No mantiene contador round-robin ni decide afinidad, balanceo o fairness. Valida el ID antes de publicar la rutina.
- **Machine/worker:** conserva el ciclo de vida del thread, asociación M-P, recepción de comandos, adquisición de ExecutionPermit y ejecución one-shot. El comando directo no pasa por la cola local del Processor.
- **Guard arquitectónico:** el script `check-processor-scheduler-boundary.py` inspecciona fuentes de producción bajo `src/processor` y `src/machine`, ignora comentarios y literales, detecta imports agrupados/alias y referencias directas a Scheduler. Es un control léxico, no un parser ni un análisis de tipos Rust.
- **ADR:** la decisión y los límites quedan registrados en [ADR 008](../decisions/008-processor-scheduler-boundary.md).

## 4. Files created

- `docs/decisions/008-processor-scheduler-boundary.md` — decisión arquitectónica.
- `scripts/check-processor-scheduler-boundary.py` — guard de dependencias.
- `docs/phases/decoupling-stage-2-report.md` — este informe.

## 5. Files modified

- `src/processor/processor.rs`
- `src/processor/tests.rs`
- `src/machine/error.rs`
- `src/machine/thread_manager.rs`
- `src/machine/worker/execution.rs`
- `src/machine/tests/dispatch.rs`
- `src/machine/tests/dispatch/stress.rs`
- `scripts/check-architecture-boundaries.sh`
- `PHASES.md`
- `STATUS.md`
- `benches/machine_dispatch.rs`
- `benches/machine_dispatch_stabilized/measure.rs`
- `benches/machine_dispatch_stabilized/stages.rs`

## 6. Features implemented

- Publicación sincronizada desde un producer thread mientras el Processor permanece bound.
- Consumo y consulta de la cola mediante ProcessorBinding ligado al propietario.
- Rechazo de rutinas no Runnable y duplicadas.
- Enumeración de MachineId estables y dispatch dirigido a un Machine concreto.
- Rechazo de MachineId desconocidos antes de cambiar el estado de publicación de la rutina.
- Ejecución one-shot directa en el worker, sin round-trip artificial por LocalQueue.
- Guard de CI para impedir dependencias Processor/Machine → Scheduler.
- Adaptación de pruebas y benchmarks al dispatch explícito.
- Actualización del estado del proyecto para reflejar que F4.3/PR #9 ya está integrado y que la etapa 2 sigue en revisión.

No se implementó Scheduler ni se agregó comportamiento de planificación.

## 7. Tests executed

La suite de CI del repositorio valida formato, patrones prohibidos, fronteras arquitectónicas, Clippy, tests y documentación. Las pruebas relevantes incorporadas o adaptadas cubren:

- Enqueue remoto mientras el Processor permanece bound.
- Rechazo de estados no Runnable y de rutinas duplicadas.
- Binding exclusivo y rechazo de un segundo binding.
- Dispatch dirigido a IDs existentes.
- Rechazo de un MachineId desconocido antes de publicar la rutina.
- Ejecución concurrente acotada, exactamente una vez, panic, shutdown y drenaje.
- Fixtures del guard arquitectónico para imports simples/agrupados, alias, comentarios, strings, literales raw, literales de carácter y rutas multilínea.

## 8. Test results

- Las verificaciones obligatorias son los seis jobs del workflow de CI: Tests, Formatting, Documentation, Architectural boundaries, Clippy y Forbidden patterns. La evidencia vigente es la ejecución asociada al HEAD exacto del PR #17; el estado y los enlaces de los runs se consultan en la sección Checks del PR, no mediante referencias históricas copiadas en este informe.
- Las ejecuciones intermedias que detectaron defectos de compilación/formato no se consideran validación; se corrigieron el binding mutable, el formato de la firma y el punto y coma, y se revalidó el HEAD.
- Durante la auditoría de cierre se detectó y corrigió una inconsistencia documental: este informe y STATUS.md conservaban referencias antiguas a los runs #230/#231 pese a que existían validaciones posteriores. Se eliminaron esos identificadores históricos para evitar que el informe presente como vigente un CI de otro commit.

## 9. Memory considerations

- No se añade un nuevo pool ni una nueva cola; LocalQueue conserva su almacenamiento basado en VecDeque y HashSet.
- Processor sigue serializando operaciones sobre su estado y cola mediante Mutex.
- Se elimina el AtomicUsize que MachineManager usaba para round-robin.
- La enumeración de IDs en los benchmarks se realiza en el caller y no introduce estado de planificación en MachineManager.
- No se afirma una reducción de memoria medida.

## 10. Performance considerations

- Los benchmarks se adaptan para seleccionar MachineId explícitamente desde el caller.
- La selección round-robin que aparece en harnesses de benchmark es una estrategia del propio benchmark, no una política de MachineManager.
- No se declara mejora ni regresión de rendimiento: esta etapa cambia fronteras y responsabilidades, no pretende optimizar throughput.
- Las líneas base históricas de F4.3 se conservan y no se presentan como mediciones de esta etapa.

## 11. Safety review

- La cola está protegida por Mutex; publicación y consumo no acceden concurrentemente a sus estructuras internas.
- ProcessorBinding sigue siendo !Send y verifica el propietario en las operaciones consumidoras.
- La publicación remota no cambia el owner ni transfiere el binding.
- MachineManager valida el MachineId antes de llamar a `Routine::publish`.
- El worker reclama ExecutionPermit antes de marcar la Machine como Running y conserva el protocolo one-shot existente.
- Si el worker rechaza el comando, se intenta revertir la publicación descartando la rutina; los errores de rollback se propagan.
- No se añade código unsafe ni dependencias externas.
- El guard arquitectónico es deliberadamente léxico y no sustituye revisión de código, análisis de tipos ni auditoría manual.

## 12. Known limitations

- No existe Scheduler de producción ni scheduler loop.
- No hay Global Run Queue, injection queue, Work Stealing, parking/unparking, fairness, preemption, yield/reanudación, timers ni I/O gestionado.
- El dispatch sigue siendo one-shot y el caller debe elegir el MachineId.
- La cola local conserva su interfaz consumidora, pero el camino one-shot actual no la consume; su integración corresponde a la futura fase de Scheduler.
- El guard estático no es un parser Rust completo; sus límites quedan documentados y cubiertos por fixtures de regresión.

## 13. Pending work

- Integrar el PR #17 en `main` antes de iniciar la etapa 3. La aprobación conversacional cierra la etapa en cuanto a alcance y aceptación, pero no sustituye la integración del cambio.
- Si se añade cualquier commit antes del merge, volver a exigir los seis jobs verdes en el HEAD exacto.

## 14. Next phase

Etapa 3 del desacoplamiento arquitectónico, únicamente después de integrar el PR #17 en `main`. La fase funcional F5 —Scheduler G-M-P— permanece bloqueada hasta completar las etapas de desacoplamiento requeridas.

**Aprobación humana:** cierre aprobado por el usuario en esta conversación. Esta aprobación no registra una review de GitHub ni ejecuta el merge.
