# ADR 013: Contexto reanudable y suspensión stackful

- Estado: Implementación F6.1 presente; aceptación pendiente de CI completo y artifacts reproducibles.
- Fecha: 2026-12-05.
- Depende de: ADR 003, ADR 007, ADR 008, ADR 009 y ADR 010.

## Problema

F3 implementa una entrada one-shot: inicializa un contexto, ejecuta una closure y vuelve al stack llamador al terminar. F6.1 necesita que una rutina pueda ceder el control, conservar su stack y registros, volver a una cola ejecutable y continuar desde la instrucción posterior al yield, posiblemente en otra Machine.

Un simple cambio de estado `Running -> Runnable` no suspende la ejecución. Tampoco basta con reutilizar el contexto del worker: ese contexto pertenece a una invocación concreta y a su stack nativo.

## Decisión propuesta

1. Cada Routine conserva un contexto de CPU reanudable y un frame de control estable en su almacenamiento de contexto. El frame y el stack de la Routine viven mientras la Routine pueda reanudarse; no se ubican en el stack de una Machine.
2. Cada entrada de ejecución de una Machine prepara un contexto scheduler temporal en su propio stack. Antes de entrar a la Routine, publica en un slot TLS transitorio el frame de control actual. Ese slot se instala y limpia alrededor de cada transferencia; no forma parte del contexto migrable de la Routine.
3. El backend de arquitectura realiza transferencias simétricas: Machine -> Routine, Routine -> Machine y Machine -> Routine repetidamente. En una reanudación se restaura el RSP y la continuación guardada; no se vuelve a inicializar ni copiar el stack de la Routine.
4. Yield/wait actualizan el estado mediante el permiso exclusivo de ejecución antes de transferir control. La Machine recibe un resultado explícito (yielded/waiting/completed/panicked); no infiere suspensión de un cambio de estado aislado.
5. Un permiso de ejecución nunca se comparte. El permiso de la ejecución actual se consume al suspenderse; una reanudación requiere una nueva reclamación exclusiva. El punto de retorno del yield no vuelve a ejecutar la transición anterior.
6. La continuación se representa como una variante tipada de trabajo (inicio o reanudación), no como una closure nueva por cada yield. La entrada original se consume una sola vez. La notificación final al joiner se conserva hasta la terminación terminal.
7. Ningún mutex, guard de cola, lock de lifecycle ni lock de contexto se mantiene durante el cambio de stack. La dirección del almacenamiento de contexto es estable por el ownership de la Routine; el acceso mutable queda protegido por la reclamación exclusiva y las observaciones públicas coordinan lifecycle/contexto.
8. El estado TLS de la Machine no migra con la Routine. El slot TLS del runtime es solo un puente transitorio de la transferencia actual y debe restaurarse/limpiarse incluso en rutas de error. No se promete preservar TLS de aplicaciones ni referencias a recursos ligados a una Machine a través de yield.
9. La finalización y el panic son terminales. El unwind se captura en el trampoline de la Routine y nunca cruza Assembly. Un contexto terminal no puede volver a la cola ni ser reanudado.

## Modelo de eventos

- `Started`: entrada consumida, contexto inicializado una sola vez.
- `Yielded`: transición exclusiva a `Runnable`, retorno al worker y republicación de la continuación.
- `Waiting(reason)`: transición exclusiva a `Waiting`, retorno al worker sin republicación hasta un wake-up válido.
- `Completed`: transición terminal a `Dead`, notificación final exactamente una vez.
- `Panicked(payload)`: unwind capturado dentro del stack de la Routine, transición terminal a `Dead` y payload transferido al propietario de finalización.
- Error de worker: no puede dejar una Routine ejecutable sin dueño, duplicar la continuación ni perder la notificación final.

## Escalabilidad y costes

- No se crea un hilo nativo por Routine.
- No se asigna memoria por cada transferencia de contexto; el frame se reserva con el almacenamiento de la Routine y se reutiliza.
- No se crea un canal por yield; la comunicación usa el protocolo de dispatch ya existente y sus colas.
- El coste por rutina incluye contexto/frame y stack reservado. El coste por switch debe medirse separadamente del coste de publicación/reanudación.
- El número de rutinas no se limita mediante constantes arbitrarias. La admisión falla solo por límites reales del subsistema responsable (memoria, identificadores o capacidad de cola).
- El tamaño y la retención de stacks se medirán en cardinalidades crecientes; el benchmark existente de 1M rutinas no demuestra todavía 1M rutinas suspendidas/reanudables.

## Seguridad y condiciones de aceptación

- Verificar System V AMD64: RSP, continuación, RBX, RBP, R12-R15, x87 control, MXCSR control, alineación, red zone y DF.
- Verificar que el frame de control y el stack destino permanecen vivos, alineados y no se solapan con el stack de la Machine.
- Verificar ida/vuelta repetida, yield en profundidad de stack, reanudación en otro worker, y que el marcador local conserva la misma dirección dentro del stack de Routine.
- Verificar que no se ejecuta simultáneamente la misma Routine, incluso con múltiples productores/workers y work stealing.
- Verificar yield/wake concurrentes sin wake-up perdido, publicación duplicada ni estado Runnable sin continuación.
- Verificar panic, destructores, shutdown, cancelación y fallo del worker sin unwind a través de Assembly ni doble finalización.
- Ejecutar stress tests con cardinalidades progresivas y medir RSS, memoria virtual, tamaño de contexto, allocations por yield, throughput y latencias p50/p95/p99.
- Revisar manualmente cada bloque `unsafe` y la secuencia de registros/ABI; CI verde por sí solo no sustituye la auditoría.

## Fuera de alcance

F6.1 no implementa timers, canales, select, netpoller ni preemption asíncrona. La liberación/reasignación de P para syscalls gestionadas pertenece a F6.2. La preemption cooperativa/progresiva pertenece a F6.3.

## Estado de implementación F6.1

La rama incorpora el contexto stackful reanudable, el guard RAII de la ventana de transferencia, canales acotados y reutilizables para eventos por rutina (slot `Option` inline de capacidad 1) y comandos por worker (`VecDeque` preasignada de capacidad 64), con backpressure y orden de shutdown protegido, reclamación explícita de spans, pruebas reales de x87/MXCSR, DF y los 128 bytes del red zone, y el informe manual de unsafe/ABI.

La prueba de migración verifica que una misma rutina reanuda en varios workers nativos sin cambiar la dirección de una variable local del stack. El benchmark separa la primera entrada de los dispatches de reanudación, mide allocations por resume y publica p50/p95/p99 nearest-rank con el máximo observado separado. La matriz de cardinalidad incluye un millón de rutinas stackful suspendidas con stacks de prueba de 16 KiB.

**No aceptar todavía:** falta que el head final de esta rama complete CI y publique los artifacts crudos de yield/resume, cardinalidad de un millón y reclamación de memoria. Un run de un commit anterior o la inspección del código no satisface esta condición.

## Riesgos abiertos

- El puente TLS debe ser estrictamente transitorio y no dejar un puntero al worker anterior en una Routine suspendida.
- El contrato de referencias/recursos thread-affine de closures debe documentarse y probarse; `Send + 'static` por sí solo no demuestra seguridad semántica de migración.
- El protocolo de continuación debe preservar exactamente una notificación final y ownership de la entrada tras cualquier fallo de dispatch.
- El layout de contextos y trampoline sigue limitado a Linux x86_64/System V AMD64 hasta que exista un backend y validación por arquitectura.

## Seguimiento de memoria y reclamación

El seguimiento de memoria de F6.1 se implementa en [F6.1 stack memory reclamation](../benchmarks/f6-1-memory-reclamation.md) y en el PR de seguimiento #38.

- La API de producción expone el tamaño útil efectivo del stack, el objetivo de spans calientes retenidos, `trim`, ajuste explícito del objetivo y `purge` coordinado de cachés/spans inactivos.
- El benchmark de ciclos ejecuta tres secuencias de un millón de rutinas stackful sobre el backend Go-inspired persistente; cada ciclo verifica suspensión real, reanudación, shutdown, purge y contadores de memoria.
- La ausencia de fuga en el allocator se demuestra con contadores de ownership/reserva en cero después de cada purge. RSS residual y bytes por rutina se informan por separado y se contrastan entre ciclos; 19 B/rutina es un objetivo medido, no una aserción independiente del entorno.
- No se aplica `MADV_DONTNEED` a stacks suspendidos. `MADV_COLD`/`MADV_PAGEOUT` quedan como política opcional futura hasta demostrar preservación del contenido, exclusión durante Waiting, migración/reanudación y coste de page faults. El objetivo de 1–2 KiB/rutina no se considera demostrado sin esos artifacts.
