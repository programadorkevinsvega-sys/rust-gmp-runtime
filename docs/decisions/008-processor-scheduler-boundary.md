# ADR 008: Frontera entre Processor, Scheduler y Machine

- Estado: Aceptado para la etapa 2; no introduce un Scheduler de producción.
- Contexto: Processor posee la cola local y sus invariantes, pero la API de inserción estaba ligada al guard de afinidad del worker. MachineManager también elegía el worker mediante round-robin, mezclando transporte de ejecución con política de planificación.
- Decisión:
  1. Processor conserva LocalQueue, el índice de duplicados, la validación de estado Runnable y las operaciones mecánicas de la cola. Su método `enqueue` es una entrada sincronizada que puede invocar un futuro Scheduler desde otro thread mientras el P permanece asociado al worker.
  2. ProcessorBinding representa el lado consumidor, ligado al thread propietario. Solo el propietario puede retirar elementos y consultar la cola mediante el binding.
  3. MachineManager deja de elegir destinos. Expone identificadores estables y `dispatch_to(MachineId, ...)`, que transporta trabajo al Machine exacto indicado por el caller. No mantiene contador round-robin ni decide afinidad, balanceo o fairness.
  4. Machine/worker conserva el ciclo de vida del thread, asociación M-P, recepción del comando directo, adquisición del ExecutionPermit y ejecución one-shot. No inserta ni retira rutinas de la cola P en este camino directo; ProcessorBinding mantiene su lado consumidor para la futura integración del Scheduler.
  5. La dependencia permitida es Scheduler -> Processor y Scheduler -> Machine (a través de la interfaz de transporte). Processor y Machine no dependen de Scheduler. La comprobación arquitectónica hace cumplir esta dirección.
- Responsabilidades futuras del Scheduler: aceptar/publicar trabajo, elegir P, invocar Processor::enqueue, hacer que el worker consuma la cola local y decidir cuándo/despertar un M. Estas responsabilidades no se implementan en esta etapa.
- Fuera de alcance: Global Run Queue, injection queue, Work Stealing, scheduler loop, parking/unparking, wake-up, fairness, preemption, yield/reanudación, timers, I/O y cualquier cambio al modelo G-M-P observable.
- Alternativas descartadas: mantener round-robin en MachineManager (retiene política en la capa de transporte); permitir enqueue solo desde ProcessorBinding (impide publicación desde un Scheduler remoto); crear un Scheduler stub con estado/loop (adelanta comportamiento y no aporta una frontera funcional).
- Validación: prueba de enqueue desde thread distinto mientras el P está bound; pruebas de no duplicación y estado Runnable; dispatch dirigido por MachineId; pruebas de concurrencia/once/shutdown conservadas; check estático que prohíbe dependencias Processor/Machine -> Scheduler; CI completo.
- Criterio de cierre: ninguna política de selección en MachineManager, inserción local publicable sin transferir el binding, dependencia arquitectónica unidireccional y ausencia de scheduler loop o comportamiento de ejecución nuevo.
