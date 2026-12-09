# ADR 014 — Worker-local dispatch, bounded spinning and stackful resume latency

- **Estado:** Propuesto para implementación y validación en F6.1; no habilita merge por sí solo.
- **Fecha:** 2026-12-09
- **Alcance:** backend Go-inspired de producción en Linux x86_64; Fixed Stack permanece disponible solo para comparación explícita.

## Contexto

La medición comunicada para suspensión y wake/resume es aproximadamente 5.825 µs + 7.141 µs por ciclo. Esa cifra es end-to-end y no atribuye el coste a una causa. El Scheduler actual mantiene colas locales por Processor, pero esas colas envuelven `WorkQueue` con `Mutex`, `VecDeque` y `HashSet`; además, el pump selecciona y despacha trabajo a los workers. El worker espera comandos por su canal y su control usa `Mutex + Condvar`. Por tanto, llamar a la cola actual «work-stealing local» no demuestra que el worker ejecute un fast path propietario ni que se haya eliminado la contención.

El backend Go-inspired ya posee spans, slots, cachés locales y globales, activación/release y sus propias métricas. Scheduler, Machine y Processor no deben asignar, cachear, reciclar ni liberar stacks. Una continuación stackful conserva su stack mientras está suspendida; reanudarla no debe volver a adquirir ni activar un stack.

## Decisión

1. **Separación del trabajo por worker (G-P-M):** cada worker tendrá una cola local acotada y un camino de propietario para consumir su trabajo. La publicación externa/injection y el robo serán caminos remotos diferenciados. El robo será acotado, medible y transferirá la propiedad del WorkItem antes del claim exclusivo de Routine. La implementación inicial priorizará Rust seguro y ownership explícito; no se introducirá una deque lock-free con `unsafe` ni dependencia nueva sin ADR y pruebas de modelo específicas.
2. **Sincronización:** no se reemplazará un Mutex global por otro lock global. Se medirá por separado el coste de push/pop del propietario, push remoto, steal, claim y envío al worker. Las colas mantendrán protección contra duplicados, capacidad, backpressure y devolución del WorkItem original ante rechazo.
3. **Park/unpark:** incorporar una política de espera configurable por worker con spin budget limitado (deshabilitado/0 por defecto hasta benchmark). El worker comprobará trabajo y stop durante el spin; agotado el presupuesto, bloqueará mediante el mecanismo existente. La notificación y la comprobación de cola deben compartir un protocolo que cierre wake-before-park y lost-wakeup. No se permite busy-spin ilimitado ni spinning global.
4. **Stacks:** conservar intacta la implementación y las políticas del Go-inspired allocator. El camino no terminal yield/resume debe mantener el mismo lease/contexto stackful y no invocar reserve/commit/protect/decommit, `mmap`, `mprotect` ni operaciones equivalentes. La prueba contará llamadas reales en el límite de memoria y fallará si aparece alguna en resume. La primera activación de un slot nuevo no se confunde con una reanudación.
5. **Instrumentación causal:** timestamps/contadores por worker y por etapa para:
   - cola: tiempo de espera de lock, duración push/pop/steal, contención, profundidad y transferencias;
   - worker: tiempo desde publicación hasta señal, park/unpark, duración de spin, spins sin trabajo, wakeups espurios y tiempo hasta comenzar dispatch;
   - publicación: transiciones de estado, operaciones atómicas por orden, claim, notificación y publicación de continuación;
   - stack: llamadas y duración de mmap/mprotect/protect/activate en create, first-run, yield, resume y terminal release.
   El camino caliente no añadirá una asignación ni un lock de instrumentación compartido; se usarán contadores atómicos por worker y buffers preasignados.
6. **Benchmark:** añadir ping-pong de dos rutinas stackful, carga equilibrada, ráfagas, worker ocioso→activo y migraciones repetidas. Comparar spin budgets 0, breve y configurable con mismo workload/afinidad/carga. Ejecutar como mínimo diez muestras por celda y tres procesos independientes; publicar throughput, tiempo total, p50/p95/p99, CPU-seconds, utilización, park/unpark, spin-waste, steal attempts/successes, asignaciones/bytes/reallocations y syscalls de memoria.
7. **Escala y seguridad:** validar 1k, 10k, 50k, 100k, 500k y 1M continuaciones realmente Waiting. Verificar cero asignaciones/reallocations/bytes en resume no terminal, cero syscalls de memoria en resume, y ausencia de pérdida, duplicación, doble claim, lost wakeup, carreras, starvation o migración con stack/contexto corrupto. Repetir pruebas de shutdown/cancel/panic.

## Alternativas consideradas

- **Una única cola global:** simple, pero centraliza el lock y el cache-line contention; no ofrece fast path de propietario.
- **Mantener las colas actuales sin worker ownership:** menor riesgo, pero no implementa el modelo G-P-M solicitado ni permite atribuir la latencia de wake/resume.
- **Deque lock-free Chase–Lev inmediata:** potencialmente menor contención, pero requiere resize/reclamation/ABA y unsafe; no se adopta sin prueba de modelo y evidencia de que el lock por worker sigue siendo el cuello de botella.
- **Spinning ilimitado:** baja latencia a costa de consumir CPU cuando no hay trabajo; rechazado.
- **Reactivar stack en cada resume:** introduce protección/mapeo y viola la persistencia de stack/contexto; rechazado. El allocator Go-inspired no se modifica para resolver un problema de dispatch.

## Consecuencias

- Se mantiene el backend Go-inspired como producción y Fixed Stack como comparación.
- Se requiere una transición explícita desde el pump centralizado hacia worker-owned run queues, sin romper el contrato de Routine/ExecutionPermit ni la migración.
- El spin budget se mantiene configurable y no se convierte en default hasta demostrar una mejora de p95/p99 sin gasto excesivo de CPU.
- Ningún cambio se considera cerrado solo por CI verde: deben inspeccionarse artifacts, métricas completas y resultados de las tres ejecuciones.

## Riesgos y mitigaciones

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
