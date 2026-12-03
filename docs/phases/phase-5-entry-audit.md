# F5 — auditoría de entrada y mapa de dependencias

- Estado: F5.0 y F5.1 implementadas; F5 como Scheduler completo aún no está implementada.
- Base auditada: `main` al iniciar F5.
- Alcance: F5 one-shot G-M-P; no incluye yield, Waiting, suspensión/reanudación, wake-up de G ni preemption (F6).
- Plataforma: Linux x86_64, conforme al alcance vigente.
- Dependencias externas: ninguna; mantener las secciones de dependencias vacías.

## 1. Inventario del estado real

| Componente | Código existente | Autoridad actual | Trabajo requerido para F5 |
|---|---|---|---|
| Routine (G) | `Routine::publish`, `try_start`, `ExecutionPermit`, `complete`, estados y métricas | Única autoridad sobre lifecycle y reclamación exclusiva mediante el lock de lifecycle | Exponer solo las operaciones controladas mínimas que necesite el Scheduler; no exponer mutación interna |
| Processor (P) | `LocalQueue` FIFO acotada de WorkItem con `Mutex`, índice de IDs y binding exclusivo | Posee la cola local y su consumo mecánico | F5.2 añadirá selección/claim; no adquiere lifecycle de G |
| Machine (M) | worker nativo por thread, canal de comandos, ejecución one-shot, join handle | Posee thread y transporte; consume un trabajo ya reclamado | Mantener el handoff basado en `ExecutionPermit`; no introducir selección ni reclamación dentro de Machine |
| Runtime | `MachineProcessorManager` compone un P por M | Posee composición/topología M-P | Integrar Scheduler sin alterar topología ni absorber política |
| Scheduler | `AdmissionQueues` con colas global e injection acotadas | Dueño de admisión global e injection | F5.2 añade selección/dispatch; F5.3 parking |
 
## 2. Dependencias permitidas

```text
                 Runtime (composición M-P)
                    |             |
                    v             v
                Scheduler ----> Machine (transporte/ejecución)
                  |   \
                  |    +-------> Processor (colas/binding)
                  +------------> Routine (claim/lifecycle API)

Routine, Processor y Machine -X-> Scheduler
```

Scheduler es el único dueño de la política. Runtime conserva la topología. Las colas transportan WorkItem y nunca conceden permiso de ejecución.

## 3. Hallazgos bloqueantes antes del loop

1. **Resuelto en F5.0:** `Machine::execute_routine` consume el `ExecutionPermit` recibido y no llama a `Routine::try_start`. `MachineManager::dispatch_claimed_to` y `MachineProcessorManager::dispatch_claimed_to` son las únicas entradas de despacho; los métodos `dispatch_to` que publicaban y reclamaban implícitamente fueron eliminados. Los callers deben publicar y reclamar mediante Routine antes de transferir el permiso.
2. **Resuelto en F5.0:** Machine/Runtime ya no publican ni reclaman rutinas. La admisión/publicación y el claim pertenecen al caller de scheduling; Machine solo acepta el handoff reclamado.
3. **Resuelto en F5.1:** WorkItem asocia Routine, closure `FnOnce + Send + UnwindSafe` y canal de completion one-shot. Processor almacena WorkItem en su cola local sin adquirir ownership del lifecycle de G.
4. **Resuelto en F5.1:** Scheduler posee colas global e injection FIFO y acotadas. **Pendiente para F5.2:** selección, claim, dispatch y stealing; todavía no hay scheduler loop.
5. **Pendiente para F5.3:** no existe coordinación de idle workers, publicación y notificación por Scheduler.

## 4. Contrato de handoff y trabajo posterior

### Implementado en F5.0

- Routine conserva la transición atómica Runnable -> Running y entrega un `ExecutionPermit` exclusivo. El caller de scheduling publica y reclama mediante la API controlada de Routine antes del handoff.
- Machine recibe Routine + permit + entry + completion, consume el permiso y no vuelve a publicar ni reclamar.
- Runtime reenvía el handoff sin alterar la topología M-P.
- Si el destino no existe, el permiso no corresponde a la Routine o el worker rechaza el envío, el permiso se consume/abandona de forma terminal; no se reintroduce silenciosamente en Runnable.
- No hay loop, colas globales/injection, stealing ni parking en esta entrega.

### Implementado en F5.1

- WorkItem posee Routine, payload FnOnce y sender del canal de completion. El handle de resultado se extrae exactamente una vez antes de la admisión.
- Processor posee la cola local; Scheduler posee GlobalQueue e InjectionQueue. Todas son FIFO, acotadas y sincronizadas con Mutex.
- Las colas validan estado Runnable y evitan duplicados por RoutineId.
- Overflow, rutina no Runnable, duplicado o mutex envenenado devuelve el WorkItem original, sin consumir el payload ni el sender de completion.
- ProcessorPool permite configurar la capacidad local por Processor; el valor por defecto es 1024.
- Las pruebas cubren recuperación del payload y completion tras rechazo, FIFO, independencia de global/injection y publicación concurrente.

### Requisitos de las subfases posteriores

- F5.1 define WorkItem y su ownership fuera de locks de colas. Processor mantiene WorkItem y su índice de duplicados; no posee lifecycle, stack, contexto ni permiso.
- F5.1 devuelve el WorkItem completo en errores de admisión. F5.2 deberá probar rollback para selección y envío.
- La cola global y la cola de inyección usan sincronización convencional de `std` (Mutex/Condvar o canal cuando su semántica encaje); no lock-free ni spinlocks.
- Orden de selección baseline: cola local del P; global/injection; stealing acotado desde otros P.
- El parking serializa la condición «sin trabajo» con publicación/notificación; no usa sleeps ni polling y solo estaciona M, nunca cambia el estado de G.
- Runtime integra y drena admisión/colas antes de detener y unir M. No se modifica la topología M-P.

## 5. Orden de implementación por entregas

1. **F5.0 — Contrato de handoff:** completada. Routine publica y valida el claim mediante `ExecutionPermit`; Machine recibe trabajo reclamado y solo transporta/ejecuta; Runtime conserva la topología. Incluye pruebas de permiso, mismatch, rechazo y abandono.
2. **F5.1 — WorkItem y admisión/colas:** completada. WorkItem, payload y completion one-shot; colas local/global/injection; overflow con devolución del item; pruebas concurrentes.
3. **F5.2 — Selección/dispatch:** implementar el loop del Scheduler, reclamación exactamente una vez, dispatch one-shot y stealing acotado.
4. **F5.3 — Parking/shutdown/métricas:** parking sin busy waiting/lost wake-up y drenaje seguro.
5. **F5.4 — Aceptación final:** modelo secuencial con semilla fija, benchmarks reproducibles, análisis de fairness/throughput/latencia e informe final. Los benchmarks se ejecutan exclusivamente en esta fase.

Cada entrega requiere CI. El CI de cada subfase ejecuta formato, documentación, Clippy y las pruebas funcionales/arquitectónicas que correspondan; los benchmarks quedan reservados a F5.4. El CI es evidencia de aceptación, no una afirmación manual.

## 6. Límites explícitos

Fuera de F5: yield, Running -> Runnable por cesión, Waiting, wake-up de G, suspensión/reanudación, preemption, sincronización/canales, timers, netpoller, asignación dinámica M-P y etapa arquitectónica 5 Runtime–componentes. No cambiar comportamiento ni APIs no requeridos por estos contratos.

## 7. Puerta de salida de F5

- Ninguna G se pierde, duplica ni puede ejecutarse en dos P/M.
- Entradas obsoletas/duplicadas se descartan sin dispatch.
- No se mantienen locks de colas durante reclamación externa, dispatch, context switch ni I/O.
- Local/global/injection, overflow y stealing tienen pruebas concurrentes.
- Parking no realiza busy waiting y no pierde notificaciones durante publicación/shutdown.
- Fairness básica, throughput y latencia tienen mediciones reproducibles y límites declarados.
- CI completo en verde y diff auditado contra el alcance de F5.


## 8. Evidencia de F5.0 — eliminación del despacho implícito

- `MachineManager` y `MachineProcessorManager` exponen únicamente `dispatch_claimed_to` para el handoff de ejecución.
- No existe `dispatch_to` en las APIs de producción. Las pruebas funcionales publican la Routine, obtienen `ExecutionPermit` y llaman explícitamente a `dispatch_claimed_to`; los benchmarks permanecen sin migrar hasta F5.4.
- La selección del destino continúa siendo responsabilidad del caller; esta entrega no implementa todavía la política del Scheduler.
- El permiso se consume en el handoff. Si el destino no existe o el worker rechaza el envío, el permiso se abandona y la Routine queda terminal; no se reintroduce implícitamente en Runnable.
- CI de F5.0 valida library tests, formato, documentación, Clippy y límites arquitectónicos; no compila ni ejecuta targets de benchmark.


## 9. Evidencia de F5.1

- WorkItem contiene Routine, payload one-shot y completion one-shot; el handle se extrae antes de encolar.
- Processor almacena WorkItem; Scheduler es dueño de las colas global e injection.
- El rechazo conserva el ownership y devuelve el WorkItem completo al productor.
- CI de F5.1: Formatting, Documentation, Clippy, Tests, Forbidden patterns y Architectural boundaries en verde.
- Benchmarks no se compilan ni ejecutan en F5.1; quedan reservados a F5.4.
