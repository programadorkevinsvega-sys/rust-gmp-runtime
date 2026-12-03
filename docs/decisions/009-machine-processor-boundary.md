# ADR 009: Frontera de ownership entre Machine y Processor

- Estado: Propuesta aceptada para implementación en la etapa 3; su cierre depende de las pruebas y CI del PR de etapa 3.
- Etapa: 3 — Machine ↔ Processor.
- Base: `main` en `c748583049dee40ef9b77a0042fc473ac274badc`.

## Contexto

La etapa 2 separó la entrada del Processor de la política de selección/transporte de Machine. Aun así, la implementación conserva una asociación estructural permanente: `MachineManager` recibe y retiene `Arc<ProcessorPool>`; crea exactamente un Worker por Processor; cada Worker recibe el pool, resuelve un `ProcessorId` y mantiene un `ProcessorBinding` durante toda la vida del thread. `MachineSnapshot` y `WorkerControl` también exponen/conservan `ProcessorId`.

Esa asociación pertenece al composition/scheduling layer, no al ciclo de vida del thread nativo. Además, el dispatch one-shot actual no consume `ProcessorBinding` ni la cola local; por tanto, la asociación no participa en el camino de ejecución existente.

## Decisión

1. **Machine** posee exclusivamente el ciclo de vida del thread nativo: spawn, canal de comandos, estado del worker, dispatch one-shot explícito, stop y join.
2. **Processor** posee exclusivamente capacidad lógica, cola local, exclusión del binding y operaciones de enqueue/dequeue. No conoce Machine, Worker ni ThreadManager.
3. El módulo Machine no debe importar `Processor`, `ProcessorId`, `ProcessorPool` ni `ProcessorBinding`. El módulo Processor no debe importar tipos de Machine.
4. Se elimina la asociación permanente M-P de los metadatos y del ciclo de vida del Worker. Machine IDs y Processor IDs conservan espacios de identidad independientes.
5. La topología inicial de workers se expresa con un número explícito de Machines; la cardinalidad de ProcessorPool se configura independientemente. No se introduce un coordinador de asignación en esta etapa.
6. `ProcessorBinding` se conserva como contrato local de ownership del consumidor; no se crea scheduler loop ni se conecta la cola a la ejecución one-shot.
7. `MachineManager::dispatch_to(MachineId, ...)` conserva su semántica one-shot y no adquiere, selecciona ni consume un Processor.

## No objetivos

- Scheduler, selección o asignación dinámica M-P.
- Global/injection queues, work stealing, fairness, parking/unparking o wake-up.
- Yield, reanudación, preemption, timers o I/O.
- Cambios al context switching, stacks, ciclo de vida de G o resultado de dispatch.
- Afinidad de CPU del sistema operativo o virtualización de TLS.
- Optimización de rendimiento o nuevas asignaciones de memoria.

## Migración y compatibilidad

La API de construcción de MachineManager dejará de recibir ProcessorPool y recibirá la cantidad de Machines. Los call sites que requieran igual cardinalidad deberán pasar explícitamente el mismo valor a ambos constructores. `MachineSnapshot` dejará de publicar `processor_id`; los tests verificarán de forma independiente el ciclo de vida de Machines y el ownership de Processors. Antes de cambiar la API se inventariarán todos los call sites públicos, internos, tests y benchmarks.

## Invariantes de seguridad

- Cada Processor admite como máximo un binding propietario; el binding no se transfiere entre threads.
- El guard del binding se libera al salir el thread propietario; no se puede soltar desde otro thread.
- Cada Machine conserva stop/join transaccional y despacho exactamente una vez según el contrato actual.
- La eliminación de la asociación no puede dejar referencias a Processor dentro de tareas, canales o snapshots de Machine.
- No se descartan errores ni se relajan los protocolos de rollback, panic o shutdown.

## Validación y criterios de cierre

- Guard de CI que impida imports/referencias Machine → Processor y Processor → Machine en código de producción, con fixtures para imports, alias y falsos positivos léxicos.
- Tests de ProcessorPool, binding exclusivo, enqueue remoto y dequeue del propietario sin Machine.
- Tests de MachineManager con cardinalidad explícita, dispatch dirigido, ejecución exactly-once, panic, shutdown, startup rollback y worker failure sin ProcessorPool.
- Tests que prueben que cardinalidades distintas de Machines y Processors son válidas e independientes.
- Actualización de tests/benchmarks/documentación y matriz de módulos.
- `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all-targets`, `cargo doc --no-deps`, `./scripts/check-forbidden.sh` y guardas arquitectónicos en CI.
- Informe de etapa con archivos, pruebas reales, memoria, rendimiento (sin alegar mejora), seguridad, limitaciones y commit exacto.
- Cierre solo con CI completo verde y auditoría de todos los criterios; no se fusiona ni se inicia etapa 4 sin autorización explícita.

## Alternativas descartadas

- Mantener `Arc<ProcessorPool>` en MachineManager: perpetúa ownership y ciclo de vida acoplados.
- Crear un coordinador M-P o un Scheduler mínimo: añade una capa de asignación sin consumidor funcional y adelanta la etapa de Scheduler.
- Hacer que Machine consuma la cola local: cambia el camino de ejecución y constituye funcionalidad de Scheduler fuera del alcance.
- Conservar `ProcessorId` en MachineSnapshot solo por diagnóstico: mantiene una dependencia conceptual que el snapshot no necesita para describir un thread.

## Consecuencias

Machine y Processor pasan a tener ciclos de vida e identidades independientes. El caller que construye ambos recursos es responsable de configurar sus cantidades; cualquier asignación futura deberá introducirse en una etapa posterior y explícita. El camino de dispatch actual sigue siendo one-shot y no usa la cola Processor.
