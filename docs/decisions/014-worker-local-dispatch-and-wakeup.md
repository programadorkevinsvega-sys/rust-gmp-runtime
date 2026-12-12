# ADR 014 — Worker-local dispatch, bounded spinning and stackful resume latency

- **Estado:** En implementación parcial; decisión de colas std-only autorizada para PR #43. Aceptación y merge bloqueados hasta completar la validación descrita abajo.
- **Fecha:** 2026-12-09
- **Alcance:** backend Go-inspired de producción en Linux x86_64; Fixed Stack permanece disponible solo para comparación explícita.

## Contexto

La medición comunicada para suspensión y wake/resume es aproximadamente 5.825 µs + 7.141 µs por ciclo. Esa cifra es end-to-end y no atribuye el coste a una causa. El Scheduler actual mantiene colas locales por Processor, pero esas colas envuelven `WorkQueue` con `Mutex`, `VecDeque` y `HashSet`; además, el pump selecciona y despacha trabajo a los workers. El worker espera comandos por su canal y su control usa `Mutex + Condvar`. Por tanto, llamar a la cola actual «work-stealing local» no demuestra que el worker ejecute un fast path propietario ni que se haya eliminado la contención.

El backend Go-inspired ya posee spans, slots, cachés locales y globales, activación/release y sus propias métricas. Scheduler, Machine y Processor no deben asignar, cachear, reciclar ni liberar stacks. Una continuación stackful conserva su stack mientras está suspendida; reanudarla no debe volver a adquirir ni activar un stack.

## Decisión

### Actualización de PR #43

Esta decisión reemplaza para PR #43 el uso de `crossbeam-deque` y las referencias anteriores a runqueues de `DispatchTask`. Cada worker conserva una `VecDeque<WorkItem>` local exclusiva para el fast path sin `Mutex`; el worker hace selección, claim, ejecución y stealing. El pump central coordina esperas y resultados, pero no selecciona trabajo. Los productores publican en un shard de Injector exclusivo por worker; cada worker tiene permiso de escritura solo en su shard y acceso de lectura/drenaje a toda la topología. El cursor del consumidor rota entre shards, por lo que cualquier worker puede drenar el shard de cualquier peer y el destino de publicación funciona solo como wake hint, no como afinidad. Cada shard tiene su propio `Mutex<VecDeque<WorkItem>>`; no existe un Injector global ni un Mutex global de ingress. El almacenamiento stealable también se particiona por worker con `Mutex<VecDeque<WorkItem>>`. Los locks compartidos se reconocen explícitamente, no se presentan como lock-free y se validan con estrés de publicación, pop, steal, crecimiento, exactly-once y reclamación. El coste de lock wait y el rendimiento quedan pendientes de los benchmarks de GitHub Actions.

1. **Separación del trabajo por worker (G-P-M):** cada Machine worker posee una `VecDeque<WorkItem>` local que solo muta el thread propietario; ese pop no toma un `Mutex`. Los productores externos publican únicamente en el shard de Injector asignado al worker usado como referencia de publicación, respaldado explícitamente por `Mutex<VecDeque<WorkItem>>`; cada worker escribe solo en su propio shard y nunca escribe en una deque propietaria. Cada handle de worker puede drenar cualquier shard: inicia por su shard y rota el primer sondeo entre batches, de modo que el destino de publicación no fija afinidad. Cada shard tiene un Mutex independiente; no hay una cola global ni un lock global de ingreso. Cada runqueue tiene además un almacén stealable por worker, también `Mutex<VecDeque<WorkItem>>`, al que el propietario ofrece batches cuando drena trabajo externo y tiene backlog; cada worker dispone de handles Stealer para las runqueues de sus peers. El worker busca primero en su deque, luego en el Injector, después roba de forma rotativa y finalmente parks; al despertar repite la búsqueda. Toda oferta a su almacén stealable mantiene activo el retry/wake del propietario hasta que el batch se robe o se reclame localmente; notificar peers no sustituye esa garantía. El worker hace claim, selección y ejecución. No se afirma que Injector ni steals sean lock-free: el contrato es seguridad explícita con `Mutex`, propiedad exclusiva del fast path local y medición de lock wait. No se agrega código `unsafe` ni se implementa una deque Chase–Lev casera. La topología se construye antes de arrancar workers. El coste de locks, crecimiento de `VecDeque`, equidad y asignaciones debe pasar los benchmarks CI antes de aceptación. La admisión del Scheduler sigue siendo la primera barrera de backpressure y debe conservarse.
2. **Sincronización:** no se reemplazará un Mutex global por otro lock global; ingress y almacenes stealable se particionan por worker. Se medirá por separado el coste de push/pop del propietario, push remoto, steal, claim y envío al worker. Las colas mantendrán protección contra duplicados, capacidad, backpressure y devolución del WorkItem original ante rechazo.
3. **Park/unpark:** incorporar una política de espera configurable por worker con spin budget limitado (deshabilitado/0 por defecto hasta benchmark). El worker comprobará trabajo y stop durante el spin; agotado el presupuesto, bloqueará mediante el mecanismo existente. La notificación y la comprobación de cola deben compartir un protocolo que cierre wake-before-park y lost-wakeup. No se permite busy-spin ilimitado ni spinning global.
4. **Stacks:** conservar intacta la implementación y las políticas del Go-inspired allocator. El camino no terminal yield/resume debe mantener el mismo lease/contexto stackful y no invocar reserve/commit/protect/decommit, `mmap`, `mprotect` ni operaciones equivalentes. La prueba contará llamadas reales en el límite de memoria y fallará si aparece alguna en resume. La primera activación de un slot nuevo no se confunde con una reanudación.
5. **Instrumentación causal:** timestamps/contadores por worker y por etapa para:
   - cola: tiempo de espera de lock, duración push/pop/steal, contención, profundidad y transferencias;
   - worker: tiempo desde publicación hasta señal, park/unpark, duración de spin, spins sin trabajo, wakeups espurios y tiempo hasta comenzar dispatch;
   - publicación: transiciones de estado, operaciones atómicas por orden, claim, notificación y publicación de continuación;
   - stack: llamadas y duración de mmap/mprotect/protect/activate en create, first-run, yield, resume y terminal release.
   El camino caliente no añadirá una asignación ni un lock de instrumentación compartido; se usarán contadores atómicos por worker y buffers preasignados.
6. **Benchmark:** añadir ping-pong de dos rutinas stackful, carga equilibrada, ráfagas, worker ocioso→activo y migraciones repetidas. Comparar spin budgets 0, breve y configurable con mismo workload/afinidad/carga. Ejecutar como mínimo diez muestras por celda y tres procesos independientes; publicar throughput, tiempo total, p50/p95/p99, CPU-seconds, utilización, park/unpark, spin-waste, steal attempts/successes, asignaciones/bytes/reallocations y syscalls de memoria. En CI, cada comparación Rust-vs-Go emparejada se ejecuta en un job/VM independiente de las demás celdas y pruebas; Rust y Go corren secuencialmente dentro de esa VM para mantener el emparejamiento sin competir por recursos.
7. **Escala y seguridad:** validar 1k, 10k, 50k, 100k, 500k y 1M continuaciones realmente Waiting. Verificar cero asignaciones/reallocations/bytes en resume no terminal, cero syscalls de memoria en resume, y ausencia de pérdida, duplicación, doble claim, lost wakeup, carreras, starvation o migración con stack/contexto corrupto. Repetir pruebas de shutdown/cancel/panic.

   La atribución de contadores globales de asignación no es válida por resume
   cuando varias rutinas avanzan concurrentemente. El benchmark paralelo conserva
   esa carga para latencias, pero no usa esos deltas como gate. Los gates estrictos
   de asignación ejecutan el mismo número configurado de resumes sobre una sola
   continuación, con `RUST_GMP_YIELD_RESUME_SERIAL=1`, y exigen cero llamadas,
   bytes y reallocations no terminales.


## Estado de implementación (PR #41, 2026-12-09)

La implementación parcial en la rama `perf/f6-1-worker-wakeup-queues` ya introduce runqueues reales en la capa Machine: deques FIFO propietarias, Injector por worker, Stealers compartidos, notificación coalescida de workers y contadores por worker para pops locales, lotes inyectados, intentos y éxitos de robo. Se añadió una prueba de integración que satura un worker con tareas anidadas, exige ejecución por más de un worker y verifica que el total ejecutado coincide exactamente con el total publicado.

También se añadió un benchmark independiente para distribuciones p50/p95/p99 de suspensión, publicación de wake y reanudación.

Esto **no cierra** el ADR ni los objetivos F6.1. El Scheduler aún conserva la selección/pump centralizado; las colas `Processor::LocalWorkQueue` usadas por la admisión siguen respaldadas por `Mutex + VecDeque + HashSet`; el camino propietario de esas colas no ha sido reemplazado. La equidad bajo carga desigual aún no está aceptada, y las pruebas nuevas todavía deben compilar y ejecutarse en CI. No hay evidencia CI/artifacts confirmada para estos commits en este momento. No fusionar PR #41.

## Corrección del ingreso particionado (PR #43, 2026-12-11)

PR #43 elimina el Injector único que todos los workers clonaban. `MachineManager` construye exactamente un shard independiente por worker; el `Worker` conserva el handle de publicación de su shard, y los handles de todos los workers comparten únicamente la topología de referencias a shards separados. `WorkerInjector::push` bloquea solo el shard propio. `WorkerInjector::drain` inspecciona shards de forma rotativa y drena un batch de un único shard por selección, permitiendo que un worker consuma publicaciones destinadas inicialmente a cualquier peer. `is_empty` considera todos los shards para mantener el auto-wake y el protocolo de park; ante fallo de notificación, la limpieza elimina únicamente el WorkItem de esa rutina desde el shard que lo publicó. La notificación de publicación despierta tanto al worker de referencia como a un peer para que la topología no se convierta en afinidad práctica.

La validación incluye una prueba unitaria que comprueba el orden de drenaje de dos shards independientes y el consumo cruzado, y una prueba de integración que mantiene bloqueado al ejecutor inicial mientras un peer drena y ejecuta trabajo del shard publicado. Estas pruebas complementan —no sustituyen— los benchmarks de lock wait, distribución, stealing y latencia exigidos por el ADR.

## Alternativas consideradas

- **Una única cola global:** simple, pero centraliza el lock y el cache-line contention; no ofrece fast path de propietario.
- **Mantener las colas actuales sin worker ownership:** menor riesgo, pero no implementa el modelo G-P-M solicitado ni permite atribuir la latencia de wake/resume.
- **Deque lock-free Chase–Lev inmediata:** potencialmente menor contención, pero requiere resize/reclamation/ABA y unsafe; no se adopta sin un protocolo de memoria probado y evidencia. El usuario exige no sustituir Crossbeam por una imitación lock-free incorrecta.
- **Spinning ilimitado:** baja latencia a costa de consumir CPU cuando no hay trabajo; rechazado.
- **Reactivar stack en cada resume:** introduce protección/mapeo y viola la persistencia de stack/contexto; rechazado. El allocator Go-inspired no se modifica para resolver un problema de dispatch.

## Consecuencias

- Se mantiene el backend Go-inspired como producción y Fixed Stack como comparación.
- Se requiere una transición explícita desde el pump centralizado hacia worker-owned run queues, sin romper el contrato de Routine/ExecutionPermit ni la migración.
- El spin budget se mantiene configurable y no se convierte en default hasta demostrar una mejora de p95/p99 sin gasto excesivo de CPU.
- Ningún cambio se considera cerrado solo por CI verde: deben inspeccionarse artifacts, métricas completas y resultados de las tres ejecuciones.

## Riesgos y mitigaciones

- **Contención de los shards de Injector y almacenes stealable con `Mutex`:** medir lock wait/hold por shard, throughput, asignaciones y p50/p95/p99 en CI; mantener abierto el gate si empeora los límites existentes. No reintroducir un Injector global. El pop propietario debe continuar usando solo su `VecDeque` thread-local.
- **Crecimiento y reclamación de `VecDeque`:** el contenedor estándar protege la memoria bajo el lock compartido; probar crecimiento concurrente, drenado, stealing y drop/reclamación con productores/consumidores concurrentes.
- **Lost wakeup entre última comprobación y park:** protocolo de estado/notificación con prueba de carreras wake-before-park y shutdown.
- **Duplicación o pérdida durante steal/migración:** transferencia de WorkItem con ownership único y claim exclusivo; pruebas de modelo y estrés.
- **Starvation por colas locales:** robo acotado con política justa y métricas por worker.
- **Spin desperdiciado:** límite configurable, contador de spins sin trabajo y CPU-seconds.
- **Regresión de latencia por instrumentación:** comparar builds instrumentados y no instrumentados; contadores sin asignación y sin mutex compartido.
- **Syscalls accidentales al reanudar:** contadores en el boundary de memoria y aserción dura de cero llamadas durante resume no terminal.

## Validación de aceptación

- `cargo fmt --check`, `cargo doc --no-deps`, `cargo clippy --all-targets --all-features -- -D warnings`, suite completa y scripts de reglas.
- Pruebas unitarias, integración, error, modelo determinista de cola, stress de wake/park, migración y shutdown.
- Ping-pong, balanced, burst y migration benchmarks en tres procesos independientes, con al menos diez muestras por configuración.
- Matriz real de continuaciones Waiting de 1k a 1M.
- Cero allocs/bytes/reallocs no terminales y cero syscalls mmap/mprotect en resume.
- Publicar artifacts crudos y reporte con commit, CPU, kernel, rustc, governor y comandos exactos.
- Mantener el PR Draft y sin merge si falta cualquier evidencia o job.


## Gate adicional de aceptación — distribución y migración naturales (PR #43)

La instrumentación y las pruebas de F6.1 deben demostrar comportamiento real por worker, no una cifra agregada de migraciones:

- **Distribución:** registrar dispatches completados y tiempo efectivo de ejecución por worker, además de trabajo recibido/publicado y utilización.
- **Work stealing:** separar intentos, steals exitosos y fallidos, cantidad de WorkItem obtenidos y coste/tiempo de cada robo. El drenaje de Injector no se contabiliza como steal.
- **Migración:** registrar worker de origen y destino de cada continuación stackful en cada reanudación; construir la matriz origen→destino y contar solo cambios efectivos de worker, no wakeups ni notificaciones.
- **Balanceo:** medir desviación entre workers y evolución temporal de la profundidad/backlog de runqueues e Injectors; publicar dispersión, mínimos y máximos además de promedios.
- **Equidad:** demostrar progreso de todos los workers bajo backlog robable, midiendo tiempo ocioso, espera para obtener trabajo y starvation bajo carga sostenida.
- **Saturación:** ejecutar matrices separadas de carga equilibrada, skew 90/10 y ráfagas 100/0, conservando configuración, carga ofrecida, métricas por worker y artefactos de cada repetición.
- **Afinidad:** no forzar destinos mediante round-robin, alternancia, pinning ni umbrales manipulados. El destino de publicación/notificación solo puede actuar como wake hint. Cualquier worker disponible debe poder drenar publicaciones y ejecutar continuaciones; la migración debe surgir del comportamiento normal del scheduler.
- **Integridad:** validar stack, punteros, contexto de CPU, estado, lease/ownership y permiso exclusivo de ejecución después de migrar. El stack no se mueve ni reconstruye; una rutina nunca se ejecuta simultáneamente en dos workers. Incluir yield/wake/resume, panic y shutdown.

### Interpretación de los resultados

La tasa mínima de migración del test focalizado (12,5 %) es solo un gate puntual y no acredita por sí sola distribución, balanceo, equidad ni stealing. Debe analizarse junto con la matriz origen→destino, dispatches y tiempo por worker, profundidad de colas y steals reales. Una rutina que alterna entre dos workers mientras los demás permanecen inactivos no acredita balanceo. Un contador de steals tampoco acredita migración stackful si las continuaciones robadas no se reanudan en el worker que las obtuvo.

Los informes deben separar trabajo local, trabajo drenado desde Injector y trabajo obtenido por stealing. No se permite reducir umbrales, relajar escenarios, fabricar migraciones ni forzar destinos para obtener CI verde. Si el scheduler no distribuye naturalmente el trabajo o deja workers sin progreso mientras hay backlog robable, el gate falla y debe corregirse la implementación. La aceptación exige muestras crudas y artefactos CI auditables por SHA y repetición.
