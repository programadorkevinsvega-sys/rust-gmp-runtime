# Scheduler

## Alcance y estado de implementación

Este documento define la arquitectura y el alcance de F5. El núcleo de
planificación F5.2 implementa admisión acotada, selección entre colas locales,
global e injection, reclamación exclusiva mediante Routine, dispatch one-shot,
work stealing acotado y cierre coordinado. El pump público
`run_until_idle(max_dispatches)` ejecuta un presupuesto finito de selecciones,
enviando trabajo a los workers Machine sin esperar cada finalización antes del
siguiente dispatch. Mantiene como máximo un conjunto de joins pendientes acotado
por el número de Machines y los completa antes de retornar. No es todavía un
servicio autónomo de scheduling en segundo plano.

Los workers Machine esperan comandos en su canal nativo cuando están ociosos.
Ese parking de M no suspende ni reanuda G. La política de parking/notificación
de un scheduler autónomo y el drenaje integral de Runtime se mantienen como
trabajo de la siguiente etapa F5 cuando corresponda. F5 no implementa yield,
Waiting, suspensión/reanudación, wake-up de G, bloqueo cooperativo ni
preemption; esos mecanismos corresponden a F6.

Cambios de ownership, firmas de interfaces existentes o dirección de
dependencias requieren revisión arquitectónica y ADR antes de tocar código.

## Responsabilidades y ownership

- **Routine (G):** autoridad única sobre identidad, estado, contexto, stack,
  ciclo de vida, finalización y exclusión de ejecución. Solo Routine valida
  reclamaciones/transiciones; Scheduler no modifica su estado interno.
- **Scheduler:** posee la política: admite/publica trabajo, selecciona G runnable
  y P, solicita reclamación validada por Routine y dirige el dispatch. No crea,
  destruye ni finaliza G directamente.
- **Processor (P):** posee su cola local y sus invariantes. Enqueue/dequeue/steal
  son operaciones mecánicas; no decide política global ni fairness.
- **Machine (M):** posee thread nativo y ejecuta trabajo recibido por transporte.
  No elige G/P ni implementa balanceo.
- **Runtime:** compone Machine y Processor y conserva la topología M-P de F4.

## Dependencias permitidas

Scheduler -> Routine, Processor y Machine/Runtime. Routine, Processor y Machine
no dependen de Scheduler. Runtime compone dominios sin absorber política. F5
conserva la topología M-P estable; no introduce asignación dinámica M-P.

## Reclamación y ejecución única

1. Las colas transportan WorkItem, que mantiene ownership de Routine, closure
   one-shot y canal de completion; la cola no concede permiso de ejecución.
2. La selección retira el WorkItem y libera el índice de duplicados de esa cola.
   La misma Routine puede aparecer por error en colas distintas; por eso la
   deduplicación local no sustituye la reclamación exclusiva.
3. Antes del dispatch, Scheduler solicita `Routine::try_start()`. Solo el
   permiso consumible resultante autoriza a Runtime/Machine a ejecutar.
4. Entradas obsoletas, Routine terminada o reclamaciones perdedoras no ejecutan
   su closure. El resultado se publica por el canal one-shot del WorkItem.
5. Si el transporte falla después de reclamar, el permiso consumido no se
   reutiliza: la ruta de fallo de Machine abandona la ejecución y reporta error.
   No se reencola un closure FnOnce que pudo haber sido transferido.
6. Ningún lock de colas ni del lifecycle del Scheduler se mantiene durante
   reclamación Routine, dispatch Machine o espera de completion.

## Colas y selección

- **Local run queue:** Scheduler inspecciona primero la cola local del P elegido.
- **Global run queue:** publicación interna compartida y acotada.
- **Injection queue:** publicación externa compartida y acotada.
- **Work stealing:** si no hay trabajo local, injection ni global, Scheduler
  inspecciona cada P víctima como máximo una vez por selección y roba como
  máximo un elemento del extremo opuesto de la cola. El robo mueve ownership
  del WorkItem; nunca duplica la entrada ni el permiso.
- **Overflow:** las colas rechazan y devuelven el WorkItem original. No descartan
  silenciosamente closures ni Routine.
- **Fairness:** el orden local/injection/global/steal es una política inicial;
  no promete fairness global estricta. Requiere medición y benchmarks F5.4.

Se usa Mutex/std convencional. No introducir lock-free ni spinlocks sin ADR
nuevo y revisión de ABA, memoria, reclamación y carreras.

## Cierre y sincronización

La admisión y el cierre comparten el gate del lifecycle: una vez cerrado, submit,
publish y enqueue_local rechazan el WorkItem intacto. Cada dispatch incrementa
un contador de operaciones activas; shutdown cierra admisión, espera a que esas
operaciones terminen, drena las colas y cancela cada WorkItem pendiente mediante
Routine::discard con resultado de completion explícito, y después solicita
stop/join a todos los workers Machine.
No se mantiene el lock de lifecycle durante el dispatch ni el join de rutina.

## Validación F5

Las pruebas deben cubrir publicación concurrente, colas vacías/llenas,
overflow, selección local, stealing, fairness, shutdown concurrente con
dispatch/admisión, entradas duplicadas entre colas y carreras de reclamación
de una misma G desde varios P/M. Los stress tests complementan, pero no prueban
por sí solos, ausencia de carreras.

## Límite F5 / F6

F5 planifica G runnable y ejecuta la ruta one-shot hasta finalización. No
implementa yield_now, cesión Running -> Runnable, Waiting, suspensión,
reanudación, wake-up de G, bloqueo cooperativo ni preemption. Corresponden a F6.
