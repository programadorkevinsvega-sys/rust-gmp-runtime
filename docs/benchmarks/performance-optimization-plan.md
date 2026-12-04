# Plan de diagnóstico y optimización de rendimiento

Estado: propuesta técnica basada en la primera comparación corregida. No autoriza todavía cambios en los defaults de producción ni afirma paridad con Go.

## 1. Evidencia de partida

Fuente: artifact de comparación `15812400763`, SHA-256 `f6902a6e281ac86bc0b58c80cbb2ce7ecd616b91475a22de6413f8e863655fe0`, workflow run `47273032440`, PR #32 head `2eb532c74a522b227fe46cc45c659c4003521513`. El entorno del artifact registra el merge commit `850ab2252c2894ba8437c7e6d0c85c4bba4a68a1`; conservar esta distinción al asociar resultados con commits.

Runner: Linux x86_64, Intel Xeon Platinum 8573C virtualizado, 4 CPU visibles, kernel 7.0.0-1020-azure, Rust 1.85.0 y Go 1.26.11. Nueve configuraciones (1/2/4 workers × 32/128/512 tareas), diez muestras por configuración.

| Workers | Tareas | Rust end-to-end | Go end-to-end | Go/Rust |
|---:|---:|---:|---:|---:|
| 1 | 32 | 0.969 ms | 0.021 ms | 45.1× |
| 1 | 128 | 4.078 ms | 0.079 ms | 51.9× |
| 1 | 512 | 15.706 ms | 0.247 ms | 63.6× |
| 2 | 32 | 0.957 ms | 0.024 ms | 40.1× |
| 2 | 128 | 3.101 ms | 0.075 ms | 41.2× |
| 2 | 512 | 11.605 ms | 0.263 ms | 44.1× |
| 4 | 32 | 0.624 ms | 0.025 ms | 24.6× |
| 4 | 128 | 2.698 ms | 0.068 ms | 39.8× |
| 4 | 512 | 9.963 ms | 0.233 ms | 42.8× |

Estas cifras sustituyen cualquier extrapolación de ejecuciones anteriores solo para este artifact/configuración. Son una línea base de un runner compartido, no una afirmación de rendimiento universal.

### Descomposición ya disponible

Medianas de las diez muestras del mismo artifact:

| Configuración | Preparación | Admisión | Despacho + ejecución + join | End-to-end |
|---|---:|---:|---:|---:|
| 1 worker / 512 | 1.718 ms (10.9%) | 0.136 ms (0.9%) | 13.906 ms (88.5%) | 15.706 ms |
| 4 workers / 512 | 1.549 ms (15.5%) | 0.137 ms (1.4%) | 8.015 ms (80.4%) | 9.963 ms |

La señal principal es que el bloque de despacho/ejecución/join domina el tiempo observado. La preparación también es material. La métrica actual no permite atribuir todavía ese coste a un único mecanismo.

## 2. Qué sabemos y qué no

- **Creación/destrucción:** `prepare_work` crea una Routine por tarea, publica su estado, crea un WorkItem y un handle de finalización. La Routine necesita un stack administrado. La preparación cuesta aproximadamente 1.5–1.7 ms por lote de 512 en esta ejecución. Falta separar asignación de stack, metadatos, closures, canales y destrucción/retorno de recursos.
- **Scheduler/planificación:** el tramo `dispatch_ns` incluye selección de cola, reclamación de Routine, envío al worker, ejecución y espera de joins. En 512 tareas consume 80–89% del total. Hace falta temporización por subfase.
- **Context switching:** el backend ejecuta la rutina sobre su stack y vuelve al stack del scheduler. El benchmark de lote no separa el coste de esos dos cambios de contexto por rutina. Los benchmarks de contexto existentes deben ejecutarse y correlacionarse con un benchmark de rutina no-op.
- **Work stealing:** la muestra de 4 workers demuestra que la ruta de stealing se activa, pero la carga actual se reparte deliberadamente entre local, injection y global. No es una prueba de desequilibrio severo ni mide eficiencia del robo. En 1 worker no puede existir stealing.
- **Sincronización:** en la muestra inspeccionada los locks de las colas no registraron adquisiciones contenciosas. Esto no descarta costes de locks no instrumentados, canales MPSC, lifecycle, estado de Routine o joins.
- **Memoria:** Rust registra peak RSS, mientras Go registra estadísticas del heap/runtime. No son magnitudes equivalentes. No tenemos aún asignaciones/bytes por tarea ni coste separado de mmap/mprotect.
- **Latencia/throughput:** el end-to-end de lote sí es comparable según la frontera documentada. La latencia interna actual se mide dentro del cuerpo de la tarea y usa instrumentación distinta; no representa el tiempo de cola enqueue-to-start ni debe usarse como latencia de scheduling comparable.

## 3. Plan de diagnóstico, antes de optimizar

### D0 — Congelar y reproducir la línea base

1. Conservar los artifacts originales, hashes, commit probado, entorno y comandos.
2. Ejecutar al menos tres runs independientes del workflow en el mismo tipo de runner; mantener diez muestras por celda como mínimo y reportar mediana, p95/p99 cuando el tamaño muestral lo permita, MAD/dispersión y rango.
3. No mezclar datos del merge commit con datos del head commit sin etiquetarlos.
4. Separar el benchmark de diagnóstico del benchmark de aceptación, para que la instrumentación no se convierta en el resultado de rendimiento.

### D1 — Aislar el coste de crear y destruir tareas

Crear microbenchmarks sin frameworks externos para medir por separado:
- creación de Routine sin ejecución;
- reserva/activación/liberación de stack, incluyendo número y coste de mmap/mprotect;
- creación de WorkItem, closure y completion handle;
- publicación y destrucción/retorno de recursos;
- lote completo de creación y teardown.

Registrar ns/tarea, allocs/tarea, bytes asignados/tarea, mappings por tarea, peak RSS y fallos. Comparar stack nuevo frente a reutilización solo como variantes experimentales, preservando guard pages, límites, aislamiento y limpieza.

### D2 — Aislar scheduler y planificación

Ejecutar tareas no-op, kernel de 64 iteraciones y kernels más largos (por ejemplo 1K y 64K iteraciones). Esto separa overhead fijo de planificación del tiempo útil.

Añadir timestamps o contadores por fase: enqueue, dequeue/selección, claim, envío al worker, comienzo de ejecución, fin de ejecución, notificación de finalización y join. Medir la instrumentación por separado y usar muestreo o contadores agregados para evitar un mutex por tarea.

Medir coste por tarea, tareas/s, ciclos/instrucciones por tarea, utilización de workers, trabajo pendiente y tiempo ocioso.

### D3 — Aislar context switching

Ejecutar el benchmark existente `context_switch` y `context_switching`, revisar que midan transferencias reales y contar explícitamente switches por tarea. Añadir un benchmark de Routine no-op que incluya el ciclo scheduler→routine→scheduler, sin kernel de trabajo.

Reportar ns por transferencia y ns por round-trip; no confundirlos con el coste de crear un stack o una Routine.

### D4 — Aislar work stealing

Usar escenarios reproducibles: carga uniforme, un Processor sobrecargado, workers inicialmente ociosos, ráfagas y productores concurrentes. Registrar intentos, robos exitosos/fallidos, items por robo, distancia entre victim/owner, tiempo hasta primer trabajo y utilización por worker.

La métrica de éxito será throughput y cola/latencia bajo desequilibrio, no simplemente aumentar el número de steals.

### D5 — Aislar sincronización

Instrumentar por separado locks de colas, lifecycle, claims/estado de Routine, transporte al worker y joins. Registrar adquisiciones, contención, espera total y máxima, y operaciones por tarea. Comparar 1/2/4 workers y productores concurrentes.

No reemplazar Mutex por lock-free por intuición. Cualquier cambio de estructura de sincronización requiere ADR, análisis de memoria/ABA/ownership, pruebas de estrés/modelo y benchmark equivalente.

### D6 — Medir memoria, latencia y throughput correctamente

- Memoria Rust: alloc/dealloc y bytes solicitados mediante instrumentación de benchmark separada; stack mappings y tamaños; RSS/peak RSS como dato del proceso. Cuantificar el overhead del allocator de conteo.
- Memoria Go: conservar allocs/bytes/heap/GC como métricas propias de Go; no presentarlas como equivalentes directas a RSS Rust.
- Latencia: medir enqueue→start, ejecución, finish→join y end-to-end; publicar p50/p95/p99 y máximos con el mismo criterio de percentil.
- Throughput: tareas completadas por segundo y CPU-seconds por tarea; probar varios tamaños de kernel para evitar conclusiones basadas en un único workload diminuto.
- Cuando el runner lo permita, recopilar `perf stat` (cycles, instructions, cache misses, context switches, migrations y page faults). Marcarlo como diagnóstico opcional si el entorno virtualizado no expone contadores.

## 4. Orden de prioridad

| Prioridad | Área | Motivo | Qué debe demostrar el diagnóstico |
|---|---|---|---|
| P0 | Calidad de medición y perfiles por fase | Sin esto no se puede atribuir causalidad | Tres runs independientes y breakdown por fase |
| P1 | Despacho/ejecución/join | Es 80–89% del lote de 512 | Coste por operación de selección, envío, switch, finalización y join |
| P1 | Creación/stack allocation | Es 11–16% del lote de 512 | Coste separado de mmap/mprotect, Routine, WorkItem y teardown |
| P2 | Context switching | Forma parte del camino de cada Routine | ns/round-trip y switches por tarea |
| P2 | Sincronización/transporte | Puede estar dentro del bloque dominante aunque las colas no muestren contención | Contención y espera de todos los mecanismos, no solo locks de colas |
| P2 | Work stealing | Necesario para escalabilidad con cargas desbalanceadas | Robo útil, coste de intento y mejora de utilización |
| P3 | Memoria/allocator | RSS actual no explica asignaciones ni coste por tarea | allocs/bytes/mappings y coste de retención/reutilización |

## 5. Objetivos medibles por iteración

Los siguientes son objetivos iniciales de ingeniería para el mismo runner, workload y commit base; no son promesas de paridad con Go:

1. **Medición:** tres ejecuciones independientes, 9 configuraciones por ejecución, al menos 10 muestras por configuración, sin pérdida/duplicación de tareas; publicar medianas y dispersión. Toda métrica de latencia debe tener una definición explícita.
2. **Primera reducción end-to-end:** para 512 tareas, llevar la mediana de 1 worker de 15.706 ms a ≤7.9 ms y la de 4 workers de 9.963 ms a ≤5.0 ms. Es un objetivo de reducción aproximada a la mitad, no una meta de superar Go.
3. **Preparación:** reducir el coste mediano de preparación del lote de 512 al menos 30% (1.718 ms → ≤1.20 ms en 1 worker; 1.549 ms → ≤1.09 ms en 4 workers), sin debilitar la protección ni el ciclo de vida de stacks.
4. **Despacho:** reducir al menos 40% el tramo despacho+ejecución+join de 512 tareas (13.906 ms → ≤8.34 ms en 1 worker; 8.015 ms → ≤4.81 ms en 4 workers), manteniendo contabilidad exacta y sin aumentar fallos.
5. **Regresiones:** no aceptar una optimización si degrada más de 5% el end-to-end de 32 tareas o las latencias p95/p99 una vez que estas estén medidas correctamente, salvo decisión documentada y justificada.
6. **Correctitud/seguridad:** CI completo, tests deterministas, stress/model tests aplicables, shutdown y cancelación correctos, cero doble ejecución/pérdida, invariantes de ownership y ninguna relajación de guard pages o seguridad para ganar velocidad.
7. **Reproducibilidad:** cada mejora debe superar la línea base en al menos dos runs independientes y conservar el artifact bruto. Si la dispersión del runner impide distinguir la mejora, no se declara ganancia.

## 6. Secuencia de implementación propuesta

1. Añadir microbenchmarks y medición por subfase sin cambiar comportamiento de producción.
2. Analizar perfiles y seleccionar un único cuello de botella dominante.
3. Escribir ADR antes de cada cambio de diseño que afecte scheduler, colas, sincronización, contexto o stacks.
4. Implementar una optimización por PR/commit atómico con pruebas y benchmark antes/después.
5. Repetir las tres ejecuciones independientes, auditar artifacts y documentar efectos secundarios.
6. Repetir hasta que las mejoras marginales sean pequeñas o el siguiente coste dominante cambie.

## 7. Guardrails

- No cambiar el scheduler ni los defaults de producción para favorecer artificialmente el benchmark.
- No afirmar que el runtime es equivalente a Go: el scheduler actual es one-shot y no implementa todavía yield, suspensión/reanudación, espera gestionada ni preemption.
- No adoptar colas lock-free, pooling/reutilización de stacks ni batching de finalización sin ADR, pruebas de seguridad/ownership y evidencia de perfil.
- Mantener las comparaciones con threads nativos de Rust exigidas por las reglas de benchmark del proyecto, además de Go.
- PR #32 continúa abierto y Draft hasta completar la repetición independiente y la revisión técnica; este plan no es autorización de merge.
