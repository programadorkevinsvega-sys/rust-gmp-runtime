# F5 — auditoría de entrada y mapa de dependencias

- Estado: F5.0 y F5.1 implementadas en sus PR; F5 como Scheduler completo aún no está implementada.
- Base auditada: `main` al iniciar F5.
- Alcance: F5 one-shot G-M-P; no incluye yield, Waiting, suspensión/reanudación, wake-up de G ni preemption (F6).
- Plataforma: Linux x86_64, conforme al alcance vigente.
- Dependencias externas: ninguna; mantener las secciones de dependencias vacías.

## 1. Inventario del estado real

| Componente | Código existente | Autoridad actual | Trabajo requerido para F5 |
|---|---|---|---|
| Routine (G) | `Routine::publish`, `try_start`, `ExecutionPermit`, `complete`, estados y métricas | Única autoridad sobre lifecycle y reclamación exclusiva | No transferir lifecycle a las colas |
| Processor (P) | Cola local FIFO acotada con Mutex, índice de IDs y binding exclusivo | Posee cola local y consumo mecánico | F5.2 añadirá extracción/selección |
| Machine (M) | Worker nativo, canal de comandos, ejecución one-shot, join handle | Posee thread y transporte | Mantener handoff basado en `ExecutionPermit` |
| Runtime | `MachineProcessorManager` compone un P por M | Posee composición/topología M-P | Integrar Scheduler sin alterar topología |
| Scheduler | `AdmissionQueues` y colas global/injection acotadas | Dueño de admisión global e injection | F5.2 añade selección/dispatch |
 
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

1. **Resuelto en F5.0:** Routine publica y valida el claim mediante `ExecutionPermit`; Machine solo recibe trabajo ya reclamado y no publica ni reclama.
2. **Resuelto en F5.1:** `WorkItem` asocia Routine y closure `FnOnce + Send + UnwindSafe` en una única unidad de ownership.
3. **Resuelto en F5.1:** Processor almacena WorkItem en su cola local; Scheduler posee colas global e injection. Las tres colas son FIFO, acotadas, sincronizadas con Mutex y rechazan IDs duplicados.
4. **Resuelto en F5.1:** overflow y otros rechazos devuelven el WorkItem original sin consumir su payload. La admisión solo acepta rutinas Runnable.
5. **Pendiente para F5.2:** selección de colas, reclamación exactly-once, dispatch y stealing. No hay scheduler loop.
6. **Pendiente para F5.3:** coordinación de idle/parking y shutdown.

## 4. Contrato de handoff y trabajo posterior

### Implementado en F5.0
- Routine conserva la transición atómica Runnable -> Running y entrega un ExecutionPermit exclusivo.
- Machine recibe Routine + permit + entry y ejecuta el trabajo one-shot; Runtime reenvía sin alterar la topología M-P.
- Los fallos de destino/worker consumen y abandonan el permiso; no hay retorno silencioso a Runnable.

### Implementado en F5.1
- WorkItem posee conjuntamente Routine, payload FnOnce y sender del canal de completion. El completion handle se extrae una sola vez antes de admitir el item. La cola no posee lifecycle, stack, contexto ni permiso.
- Processor posee su cola local; Scheduler posee GlobalQueue e InjectionQueue.
- Todas las colas tienen capacidad no nula configurable, FIFO, protección contra duplicados y Mutex.
- Rechazo por overflow, estado no Runnable, duplicado o mutex envenenado devuelve el WorkItem exacto, incluido el sender de completion y el payload, para retry/rollback.
- ProcessorPool permite configurar la capacidad local por Processor; el valor por defecto es 1024.
- La publicación concurrente se valida con pruebas de productores concurrentes y contabilidad de IDs.
- La API de compatibilidad `Processor::enqueue(&Routine)` crea un payload no-op; nuevo código debe usar `enqueue_work_item`.

### Requisitos de subfases posteriores
- F5.2: selección local/global/injection, claim exactly-once, dispatch one-shot y stealing acotado.
- F5.3: parking sin busy waiting/lost wake-up y drenaje seguro.
- F5.4: aceptación final, pruebas de rendimiento y benchmarks reproducibles; benchmarks exclusivamente en esta fase.

## 5. Orden de implementación por entregas

1. **F5.0 — Contrato de handoff:** completada.
2. **F5.1 — WorkItem y admisión/colas:** WorkItem, ownership del payload, colas local/global/injection, overflow, rollback por devolución del item y pruebas concurrentes.
3. **F5.2 — Selección/dispatch:** loop, reclamación exactly-once, dispatch y stealing.
4. **F5.3 — Parking/shutdown/métricas:** parking sin busy waiting/lost wake-up y drenaje seguro.
5. **F5.4 — Aceptación final:** benchmarks reproducibles, fairness/throughput/latencia e informe. Benchmarks se ejecutan exclusivamente aquí.

Cada entrega requiere CI. CI ejecuta formato, documentación, Clippy y pruebas funcionales/arquitectónicas. Los benchmarks quedan reservados a F5.4.

## 6. Límites explícitos

Fuera de F5: yield, Running -> Runnable por cesión, Waiting, wake-up de G, suspensión/reanudación, preemption, sincronización/canales, timers, netpoller, asignación dinámica M-P y etapa arquitectónica 5 Runtime–componentes.

## 7. Puerta de salida de F5

- Ninguna G se pierde, duplica ni puede ejecutarse en dos P/M.
- Entradas obsoletas/duplicadas se descartan sin dispatch.
- No se mantienen locks de colas durante reclamación externa, dispatch, context switch ni I/O.
- Local/global/injection, overflow y stealing tienen pruebas concurrentes.
- Parking no realiza busy waiting y no pierde notificaciones durante publicación/shutdown.
- Fairness básica, throughput y latencia tienen mediciones reproducibles.
- CI completo en verde y diff auditado contra el alcance de F5.

## 8. Evidencia de F5.0 y F5.1

- F5.0 eliminó las entradas de despacho implícito y estableció el handoff reclamado.
- F5.1 añade WorkItem y colas acotadas con rechazo ownership-preserving.
- CI de F5.1 no compila ni ejecuta targets de benchmark.
