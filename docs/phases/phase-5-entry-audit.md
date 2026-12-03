# F5 — auditoría de entrada y mapa de dependencias

- Estado: auditoría de entrada; F5.0 establece el contrato de handoff, pero F5 como Scheduler funcional aún no está implementada.
- Base auditada: `main` al iniciar F5.
- Alcance: F5 one-shot G-M-P; no incluye yield, Waiting, suspensión/reanudación, wake-up de G ni preemption (F6).
- Plataforma: Linux x86_64, conforme al alcance vigente.
- Dependencias externas: ninguna; mantener las secciones de dependencias vacías.

## 1. Inventario del estado real

| Componente | Código existente | Autoridad actual | Trabajo requerido para F5 |
|---|---|---|---|
| Routine (G) | `Routine::publish`, `try_start`, `ExecutionPermit`, `complete`, estados y métricas | Única autoridad sobre lifecycle y reclamación exclusiva mediante el lock de lifecycle | Exponer solo las operaciones controladas mínimas que necesite el Scheduler; no exponer mutación interna |
| Processor (P) | `LocalQueue` FIFO con `Mutex`, índice de IDs, binding exclusivo por thread | Posee la cola local y su consumo mecánico | Añadir extracción/publicación necesarias para stealing y notificación sin transferir autoridad sobre G |
| Machine (M) | worker nativo por thread, canal de comandos, ejecución one-shot, join handle | Posee thread y transporte; consume un trabajo ya reclamado | Mantener el handoff basado en `ExecutionPermit`; no introducir selección ni reclamación dentro de Machine |
| Runtime | `MachineProcessorManager` compone un P por M | Posee composición/topología M-P | Integrar Scheduler sin alterar topología ni absorber política |
| Scheduler | `src/scheduler/*` son placeholders | No hay política funcional | Implementar política, colas global/injection, selección, stealing y parking |
 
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

Scheduler es el único dueño de la política. Runtime conserva la topología. Las colas solo transportan referencias/handles/IDs de G y nunca conceden permiso de ejecución.

## 3. Hallazgos bloqueantes antes del loop

1. **Resuelto en F5.0:** `Machine::execute_routine` consume el `ExecutionPermit` recibido y no llama a `Routine::try_start`. `MachineManager::dispatch_claimed_to` y `MachineProcessorManager::dispatch_claimed_to` son las únicas entradas de despacho; los métodos `dispatch_to` que publicaban y reclamaban implícitamente fueron eliminados. Los callers deben publicar y reclamar mediante Routine antes de transferir el permiso.
2. **Resuelto en F5.0:** Machine/Runtime ya no publican ni reclaman rutinas. La admisión/publicación y el claim pertenecen al caller de scheduling; Machine solo acepta el handoff reclamado.
3. **Pendiente para F5.1:** la cola local solo transporta Routine. La closure `FnOnce` y el canal de completion viven en `DispatchTask` dentro del dominio Machine. Hace falta definir un WorkItem estable que mantenga asociado el payload de ejecución y el resultado sin hacer que Processor adquiera ownership del lifecycle de G.
4. **Pendiente para F5.1/F5.2:** no hay colas globales ni de inyección, ni operaciones de stealing. Los módulos bajo `src/scheduler` siguen sin scheduler loop.
5. **Pendiente para F5.3:** el parking actual es parcial. El worker queda bloqueado esperando comandos en el canal estándar, pero no existe coordinación de idle workers, publicación y notificación por Scheduler.

## 4. Contrato de handoff y trabajo posterior

### Implementado en F5.0

- Routine conserva la transición atómica Runnable -> Running y entrega un `ExecutionPermit` exclusivo. El caller de scheduling publica y reclama mediante la API controlada de Routine antes del handoff.
- Machine recibe Routine + permit + entry + completion, consume el permiso y no vuelve a publicar ni reclamar.
- Runtime reenvía el handoff sin alterar la topología M-P.
- Si el destino no existe, el permiso no corresponde a la Routine o el worker rechaza el envío, el permiso se consume/abandona de forma terminal; no se reintroduce silenciosamente en Runnable.
- No hay loop, colas globales/injection, stealing ni parking en esta entrega.

### Requisitos de las subfases posteriores

- Definir WorkItem y su ownership fuera de locks de colas. Processor mantiene entradas de G y su índice de duplicados; no posee lifecycle, stack, contexto ni permiso.
- Scheduler conserva la asociación entre Routine y payload one-shot mientras el trabajo está en las colas, con ownership explícito y rollback probado para errores de admisión, publicación, selección y envío.
- La cola global y la cola de inyección usan sincronización convencional de `std` (Mutex/Condvar o canal cuando su semántica encaje); no lock-free ni spinlocks.
- Orden de selección baseline: cola local del P; global/injection; stealing acotado desde otros P.
- El parking serializa la condición «sin trabajo» con publicación/notificación; no usa sleeps ni polling y solo estaciona M, nunca cambia el estado de G.
- Runtime integra y drena admisión/colas antes de detener y unir M. No se modifica la topología M-P.

## 5. Orden de implementación por entregas

1. **F5.0 — Contrato de handoff:** establecer la frontera de propiedad: Routine publica y valida el claim mediante `ExecutionPermit`; el caller de scheduling selecciona el destino; Machine recibe una Routine ya reclamada y solo transporta/ejecuta; Runtime reenvía el handoff sin alterar la topología. Incluye pruebas del permiso, mismatch, rechazo de transporte y abandono. No incluye WorkItem/colas, loop, stealing, parking ni benchmarks.
2. **F5.1 — WorkItem y admisión/colas:** definir ownership del payload one-shot y su asociación con Routine; implementar colas local/global/injection, overflow, rollback y publicación concurrente.
3. **F5.2 — Selección/dispatch:** implementar el loop del Scheduler, reclamación exactamente una vez, dispatch one-shot y stealing acotado.
4. **F5.3 — Parking/shutdown/métricas:** parking sin busy waiting/lost wake-up y drenaje seguro.
5. **F5.4 — Aceptación final:** pruebas concurrentes, modelo secuencial con semilla fija, benchmarks reproducibles, análisis de fairness/throughput/latencia e informe final. Los benchmarks se ejecutan exclusivamente en esta fase.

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
