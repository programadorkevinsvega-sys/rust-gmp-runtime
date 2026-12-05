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

Los workers Machine esperan comandos con recepción bloqueante en su canal
nativo; el envío de Run/Stop es la notificación que los despierta, sin polling,
spin ni sleeps artificiales. F5.3 añade además `run_until_shutdown()`: el hilo
caller actúa como pump y duerme en una Condvar cuando las colas están vacías.
La publicación exitosa en local/global/injection notifica ese pump; el mutex
del lifecycle coordina la comprobación de colas y la publicación para impedir
despertares perdidos. El pump no crea un thread coordinador adicional y retorna
cuando shutdown cierra la admisión. Las métricas iniciales exponen snapshots
de colas, selección por fuente, resultados de dispatch, actividad M y
transiciones acumuladas de parking/wake. Los snapshots de colas y workers son
observaciones independientes, no una transacción global atómica. El drenaje
integral de Runtime no se declara implementado por F5.2. **En F5.4:** se está incorporando una suite de aceptación integral con modelo
secuencial determinista y un benchmark reproducible de throughput/latencia.
Las pruebas de F5.2/F5.3 son regresiones de subfase y no sustituyen la puerta
final. El benchmark F5 prepara cada Routine y su stack mediante el backend de
producción Go-inspired antes de admitirla; por eso `prepare_ns` y
`end_to_end_ns` incluyen creación/adquisición del stack, mientras `submit_ns` y
`dispatch_ns` separan las otras etapas instrumentadas. Es una medición
end-to-end del flujo F5 con su backend real, no una medición aislada del coste
interno del scheduler ni un sustituto de los benchmarks específicos del
allocator. Las mediciones históricas de Machine dispatch y allocator no se
presentan como rendimiento aislado del Scheduler. F5 no implementa yield, Waiting, suspensión/reanudación,
wake-up de G, bloqueo cooperativo ni preemption; esos mecanismos corresponden
a F6.

Cambios de ownership, firmas de interfaces existentes o dirección de
dependencias requieren revisión arquitectónica y ADR antes de tocar código.

## Capacidad de workers y escalabilidad

`Scheduler::new(workers, local_capacity, global_capacity, injection_capacity)` conserva el control explícito. `Scheduler::for_host(local_capacity, global_capacity, injection_capacity)` detecta
`std::thread::available_parallelism()` y crea un Machine nativo por cada CPU
lógico que reporte la plataforma como disponible. Es la detección estándar de
Rust y no un límite fijo; las cuotas/afinidades especiales del entorno pueden
no reflejarse por igual en todas las plataformas, por lo que `Scheduler::new`
sigue disponible para fijar explícitamente el número de workers. `worker_count()`
permite inspeccionar la topología resultante. No existe un límite global fijo
de cuatro workers.

Las capacidades de colas siguen siendo explícitas y configurables; no se
confunden con un máximo de rutinas del runtime. Cuando una cola alcanza su
capacidad, devuelve el WorkItem intacto para que el productor aplique
backpressure, reintente o gestione overflow. Para cargas de alta cardinalidad,
el productor debe dimensionar las colas según su presupuesto de memoria y no
asumir que una cola acotada equivale a un límite de rutinas total. El Scheduler
no reserva memoria de stacks ni cambia la política de Go-inspired.

El benchmark `scheduler` barre potencias de dos hasta el paralelismo visible y
añade el valor exacto del host; no prueba workers por encima del número de
rutinas de cada carga. Para activar la matriz de cardinalidad se define
`RUST_GMP_RUN_SCHEDULER_SCALE=1`: 1k, 10k, 100k, 500k y 1M rutinas, con
tres muestras por celda. Esta matriz es opt-in porque el coste de stacks,
metadatos y colas puede exceder la memoria/espacio virtual del runner. Deben
registrarse el tamaño realmente completado y los fallos; no se declara soporte
de un millón solo por compilar el benchmark o crear estructuras vacías.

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
  no promete fairness global estricta. La regresión F5.2 verifica rotación básica
  entre las cuatro fuentes; las garantías y mediciones adicionales quedan para
  la validación y benchmark de F5.4.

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

## Estado y validación por subfase

- **F5.1 — colas/admisión:** implementada en la base F5.1.
- **F5.2 — selección/dispatch/balanceo:** implementada en este PR; incluye
  selección rotativa de las cuatro fuentes, stealing acotado, reclamación
  exclusiva, dispatch one-shot, pump finito caller-driven y shutdown coordinado.
- **F5.3 — parking/unparking y métricas iniciales:** implementada en esta rama;
  incluye pump bloqueante caller-driven, notificación de publicación coordinada,
  recepción bloqueante en M, contadores de transición y snapshots de diagnóstico.
  Su puerta final depende de pruebas y CI completos.
- **F5.4 — aceptación y benchmark:** en implementación en la rama
  `phase/f5-4-acceptance-benchmarks`. Incluye modelo secuencial con semilla fija,
  aceptación de las cuatro fuentes y benchmark dedicado de throughput/latencia.
  No se cierra hasta ejecutar y documentar las mediciones, completar CI y auditar
  la matriz de aceptación.

La validación de F5 cubre publicación concurrente, colas vacías/llenas,
overflow, selección local, stealing, rotación básica de fuentes, shutdown
concurrente con dispatch/admisión, entradas duplicadas y carreras de reclamación
de una misma G desde varios P/M. Los stress tests complementan, pero no prueban
por sí solos, ausencia de carreras.

## Límite F5 / F6

F5 planifica G runnable y ejecuta la ruta one-shot hasta finalización. No
implementa yield_now, cesión Running -> Runnable, Waiting, suspensión,
reanudación, wake-up de G, bloqueo cooperativo ni preemption. Corresponden a F6.


## Límite obligatorio: Scheduler y stack backends

El Scheduler no es un gestor de memoria y no participa en el ciclo de vida
interno de los stacks. Sus responsabilidades terminan en admisión, política de
selección, distribución y coordinación del trabajo. No solicita liberaciones,
no administra caches, no inspecciona allocators ni decide cuándo reciclar
stacks.

- Routine conserva el lease nativo durante su ciclo de vida.
- Fixed Stack conserva mappings individuales, guard pages, VMA
  admission/preflight, accounting y release.
- Go-inspired conserva spans, slots, pools, caches locales propias, accounting,
  sincronización y release.
- Machine gestiona workers y ejecución; Processor gestiona colas y coordinación
  de ejecución. Ninguno de ellos administra memoria de stacks.
- La integración común solo solicita un stack al backend seleccionado, lee los
  límites validados para el contexto y conserva el lease nativo.
- Las caches pertenecen al backend. El adaptador selecciona una cache local por
  hilo y usa allocate_cached()/release_to_cache(). Los leases migrados se
  reciclan en el hilo que los libera, sin afinidad ni restricciones de work
  stealing; si falla la ruta local, se usa el Drop/pool global nativo.
- No añadir locks, allocations, cache lookups ni dispatch de backend a hot
  paths de scheduler/dispatch/context switch sin benchmark que demuestre
  necesidad y beneficio.

Este límite es transversal a F5 y a todas las fases posteriores. La especificación
normativa está en [SPEC Parte XXIII](../SPEC.md), las reglas en
[55-stack-backends](../agente_rules.d/55-stack-backends.md), y la decisión
arquitectónica en [ADR 011](./decisions/011-stack-backend-ownership.md).
