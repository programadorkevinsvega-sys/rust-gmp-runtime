# ADR 009: Frontera de ownership entre Machine y Processor

- Estado: Decisión arquitectónica aceptada para implementación en etapa 3; cierre sujeto a pruebas y CI del PR.
- Etapa: 3 — Machine ↔ Processor.
- Base: `main` en `c748583049dee40ef9b77a0042fc473ac274badc`.

## Contexto

La etapa 2 separó la entrada del Processor de la política de selección/transporte de Machine. Sin embargo, `MachineManager` aún recibe y retiene `Arc<ProcessorPool>`, enumera Processors y crea un Worker por Processor. `Worker` y `WorkerControl` conocen `ProcessorId`; el loop del worker resuelve el Processor y mantiene su `ProcessorBinding` durante toda la vida del thread. `MachineSnapshot` mezcla identidad/estado de M con identidad de P.

F4.2 y F4.3 establecieron explícitamente la asociación M-P y su ciclo de vida. La etapa 3 no puede borrar esa semántica ni alterar la topología ya aceptada. Debe separar quién administra cada recurso y quién compone su asociación.

## Decisión

1. **MachineManager** administra exclusivamente threads nativos: creación, canal de comandos, estado de Machine, dispatch dirigido, stop y join. Sus tipos internos no importan Processor.
2. **ProcessorPool/Processor** administran exclusivamente capacidad lógica, cola local, ownership del binding y operaciones de enqueue/dequeue. Sus tipos no importan Machine.
3. Se introduce una capa de composición explícita **runtime::MachineProcessorManager**, ubicada en el dominio `runtime` ya reservado en el árbol del proyecto. El módulo `src/runtime` hoy contiene solo scaffolding no compilado; se activará para componer ambos managers sin convertirlo en Scheduler. Es la única capa autorizada a depender de ambos dominios.
4. La composición mantiene la topología actual de un Processor asociado a cada worker Machine durante su vida, con binding adquirido en el thread propietario y liberado antes de que el worker termine.
5. El Worker de Machine recibe un bootstrap/entrypoint abstracto para el thread. El código de composición proporciona el bootstrap que resuelve Processor y mantiene vivo el ProcessorBinding; Machine no conoce los tipos concretos de Processor.
6. `MachineSnapshot` describe únicamente identidad, thread y estado de Machine. La relación M-P se expone desde la capa de composición mediante un snapshot compuesto, si los consumidores necesitan observarla.
7. La fachada de composición conserva el comportamiento público necesario para dispatch one-shot y shutdown. El dispatch sigue dirigido por `MachineId`; no consume la cola P ni introduce planificación.
8. Se preservan la cantidad y el ciclo de vida M-P establecidos por F4. No se introduce asignación dinámica ni cardinalidades independientes en la ejecución integrada de esta etapa.

## No objetivos

- Eliminar la asociación M-P aceptada por F4 o cambiar su topología.
- Scheduler, selección/asignación dinámica M-P o scheduler loop.
- Global/injection queues, work stealing, fairness, parking/unparking o wake-up.
- Yield, reanudación, preemption, timers o I/O.
- Cambios al context switching, stacks, ciclo de vida de G o resultado de dispatch.
- Afinidad de CPU del sistema operativo o virtualización de TLS.
- Optimización de rendimiento o nuevas dependencias.

## Migración

Los consumidores que actualmente crean `MachineManager` con un `ProcessorPool` migrarán a `runtime::MachineProcessorManager` para el modo integrado M-P. Los tests unitarios de Machine podrán construir un MachineManager sin Processor; los tests de Processor seguirán probando ProcessorPool/binding sin Machine. Benchmarks integrados usarán la fachada de composición. Se revisarán todos los call sites antes de cambiar firmas.

## Invariantes de seguridad

- Cada Processor admite como máximo un binding propietario; el guard no se transfiere entre threads.
- El bootstrap adquiere el binding dentro del worker thread y lo libera en ese mismo thread al finalizar el loop.
- Si el bootstrap falla, startup debe reportarlo y revertir/joinear los workers ya iniciados.
- Machine conserva stop/join transaccional y dispatch exactly-once, panic y rollback.
- La separación no puede introducir referencias colgantes, doble liberación, pérdida de rutina ni liberación de P antes de finalizar el worker.
- No se descartan errores ni se relajan protocolos existentes.

## Validación y criterios de cierre

- Guard de CI bidireccional que impida imports/referencias Machine ↔ Processor en los dominios puros y permita la dependencia explícita solo en la capa de composición.
- Tests de Machine sin ProcessorPool: startup, dispatch dirigido, exactly-once, panic, shutdown, startup rollback y worker failure.
- Tests de Processor sin Machine: binding exclusivo, enqueue remoto, dequeue del propietario y liberación RAII.
- Tests de composición: asociación uno-a-uno, binding adquirido en el thread correcto, binding liberado en shutdown, rollback ante fallo parcial y dispatch concurrente.
- Tests de regresión de topología y snapshots compuestos.
- Actualización de todos los call sites, tests, benchmarks, documentación y mapa de módulos.
- `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all-targets`, `cargo doc --no-deps`, `./scripts/check-forbidden.sh` y guardas arquitectónicos en CI.
- Informe de etapa con archivos, pruebas reales, memoria, rendimiento (sin alegar mejora), seguridad, limitaciones y commit exacto.
- Cierre solo con CI completo verde y auditoría de criterios; no se fusiona ni se inicia etapa 4 sin autorización explícita.

## Alternativas descartadas

- Mantener `Arc<ProcessorPool>` dentro de MachineManager: perpetúa el acoplamiento que se quiere retirar.
- Eliminar el binding M-P: contradice el contrato de F4.2/F4.3.
- Hacer que Machine consuma la cola local: implementa parte de Scheduler, fuera de alcance.
- Crear un Scheduler mínimo para componer M-P: adelanta comportamiento y responsabilidades de una etapa posterior.
- Duplicar `ProcessorId` en snapshots de Machine: mezcla dominios; la relación pertenece al snapshot compuesto.

## Consecuencias

Machine y Processor tendrán ownership y APIs separados, mientras la capa de composición conserva explícitamente la asociación ya existente. El cambio es de arquitectura y ubicación de responsabilidades, no de comportamiento observable. La cola Processor seguirá sin conectarse al dispatch one-shot.
