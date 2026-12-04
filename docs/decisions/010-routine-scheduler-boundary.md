# ADR 010: Frontera de ownership entre Routine y Scheduler

- Estado: Aceptado; F5.2 implementada en PR #28, pendiente de merge.
- Fecha: 2026-12-03.
- Relacionados: ADR 004, ADR 008 y ADR 009.

## Contexto

El Scheduler selecciona y distribuye G entre P y solicita ejecución en M.
No debe convertirse en autoridad sobre estado, stack, contexto o ciclo de vida
de G. ADR 008 separa política de Processor/transporte Machine; ADR 009 separa
ownership Machine/Processor y mantiene su composición en Runtime. Este ADR fija
la autoridad sobre G para impedir transiciones paralelas.

## Decisión

1. **Routine es autoridad única de G:** posee identidad, estado, contexto,
   stack, ciclo de vida, finalización y exclusión de ejecución. Reclamaciones y
   transiciones se validan mediante operaciones controladas de Routine.
   Scheduler no obtiene acceso mutable directo al estado interno.
2. **Scheduler posee política, no ciclo de vida:** publica trabajo, selecciona
   G runnable y P, coordina reclamación validada por Routine y solicita
   dispatch. No crea/destruye G ni la finaliza directamente.
3. **Processor posee colas:** publicar/retirar es mecánico. Una entrada no
   concede permiso de ejecución ni ownership de G.
4. **Machine posee thread:** ejecuta trabajo recibido por transporte dirigido;
   no selecciona G/P ni decide balanceo/fairness. Runtime conserva composición
   M-P establecida en F4 y ADR 009.
5. **Dependencias unidireccionales:** Scheduler puede depender de interfaces
   Routine, Processor y Machine/Runtime. Routine, Processor y Machine no
   dependen de Scheduler. Runtime compone sin absorber política.
6. **Reclamación exclusiva:** Routine valida reclamación antes de dispatch.
   Si G ya está reclamada, terminó o la entrada es obsoleta/duplicada, se
   rechaza. Nunca puede quedar ejecutable en dos P/M.
7. **F5/F6:** F5 planifica ejecución one-shot hasta finalización y aparca
   workers M ociosos. Yield, Running -> Runnable por cesión, Waiting,
   suspensión/reanudación, wake-up de G, bloqueo cooperativo y preemption son
   F6. Parking de M no equivale a suspender G.

Este ADR fija semántica y dirección de dependencias, no nombres ni firmas API.
La implementación usa las operaciones reales de Routine y no introduce acceso
mutable directo para simplificar Scheduler.

## Consecuencias y límites

- No se duplica autoridad sobre estado, ownership o permiso de ejecución.
- Entradas de cola pueden quedar obsoletas; Routine decide si se reclaman.
- F5 conserva topología M-P; asignación dinámica requiere ADR posterior.
- F5.2 implementa admisión acotada local/global/injection, selección rotativa,
  reclamación exclusiva, dispatch one-shot, stealing acotado, un pump finito
  caller-driven que envía trabajo a los workers Machine sin join intermedio,
  limita los joins pendientes al número de Machines, drena/cancela trabajo
  pendiente y coordina el cierre. No es un servicio autónomo en segundo plano.
- **F5.3 pendiente:** parking/unparking coordinado de workers M, notificación
  eficiente, prevención de despertares perdidos y métricas iniciales.
- **F5.4 pendiente:** suite de aceptación completa de F5 y benchmark
  reproducible de throughput/latencia. La prueba de F5.2 cubre rotación básica
  local/injection/global/steal, no fairness global estricta.
- F6 conserva yield, Waiting, suspensión, reanudación, wake-up, bloqueo
  cooperativo y preemption.

## Validación para cerrar F5.2

- Tests concurrentes de reclamación de una misma G desde varios P/M:
  exactamente una reclamación válida.
- Tests de publicación/retirada y entradas obsoletas/duplicadas sin doble
  ejecución ni pérdida de trabajo.
- Tests de carrera entre shutdown y cada vía de admisión: submit, publish y
  enqueue_local. Una publicación aceptada antes del cierre debe drenarse y
  cancelarse; una publicación posterior debe rechazarse conservando el item.
- Guard arquitectónico contra dependencias Routine/Processor/Machine -> Scheduler.
- Auditoría de locks durante dispatch/context switch/I/O.
- CI automatizada con formato, docs, clippy, tests y guards.
