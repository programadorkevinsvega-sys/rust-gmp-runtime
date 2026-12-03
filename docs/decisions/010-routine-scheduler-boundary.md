# ADR 010: Frontera de ownership entre Routine y Scheduler

- Estado: Aceptado; implementación F5.2 en curso sobre este contrato.
- Fecha: 2026-12-03.
- Relacionados: ADR 004, ADR 008 y ADR 009.

## Contexto

El Scheduler selecciona y distribuye G entre P y solicita ejecución
en M. No debe convertirse en autoridad sobre estado, stack, contexto o ciclo
de vida de G. ADR 008 separa política de Processor/transporte Machine; ADR 009
separa ownership Machine/Processor y mantiene su composición en Runtime. Falta
fijar explícitamente la autoridad sobre G para impedir transiciones paralelas.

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
Antes de F5 se inspeccionará la API real de Routine y se propondrán operaciones
mínimas faltantes. No se permite inventar acceso mutable directo para simplificar
Scheduler.

## Consecuencias y límites

- No se duplica autoridad sobre estado, ownership o permiso de ejecución.
- Entradas de cola pueden quedar obsoletas; Routine decide si se reclaman.
- F5 conserva topología M-P; asignación dinámica requiere ADR posterior.
- F5.2 implementa colas global/injection/local, selección, reclamación exclusiva,
  dispatch one-shot, stealing acotado, un pump finito que envía trabajo a los workers Machine sin join intermedio,
  limita los joins pendientes al número de Machines, drena/cancela trabajo
  pendiente y coordina el cierre. Un
  scheduler autónomo en segundo plano y su política completa de
  parking/notificación quedan sujetos a la siguiente etapa F5. El parking de M
  no equivale a suspender G.

## Alternativas descartadas

- Scheduler escribiendo directamente estados/campos G: duplica autoridad.
- Processor como dueño de G por almacenarla: confunde publicación y lifecycle.
- Machine seleccionando G/P: reintroduce política retirada por ADR 008.
- Yield/Waiting/reanudación en F5: mezcla el alcance de F5/F6.

## Validación requerida para cerrar F5

- Tests concurrentes de reclamación de una misma G desde varios P/M:
  exactamente una reclamación válida.
- Tests de publicación/retirada y entradas obsoletas/duplicadas sin doble
  ejecución ni pérdida de trabajo.
- Guard arquitectónico contra dependencias Routine/Processor/Machine -> Scheduler.
- Auditoría de locks durante dispatch/context switch/I/O.
- CI automatizada con formato, docs, clippy, tests y guards.
