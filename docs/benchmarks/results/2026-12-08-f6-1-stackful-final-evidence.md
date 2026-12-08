# F6.1 — evidencia final stackful, memoria, allocations y ABI

**Commit validado:** `dff0ef9fc00c26ca838824d6269a2eff049d329f`  
**Backend medido:** Go-inspired (producción)  
**Plataforma:** Linux x86_64  
**Estado:** implementación y validación técnica completadas en este candidato; PRs permanecen sin merge.

## 1. CI del commit

| Workflow | Run | Resultado |
|---|---:|---|
| Runtime CI | [47968893922](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47968893922) | success |
| Runtime CI — PR event | [47968893922](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47968893922) | success |
| Rust vs Go diagnostics | [47968894031](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47968894031) | success |
| Scheduler cardinality audit | [47968893911](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47968893911) | success |

Los artifacts están publicados y no expirados. La comparación Rust/Go es diagnóstica: los workloads de scheduler y microbenchmark Go no son suficientemente equivalentes para declarar superioridad global de throughput.

## 2. Benchmark stackful yield/resume

Benchmark: `benches/stackful_yield_resume.rs`.

Cada muestra ejecuta 1.024 rutinas Go-inspired, 32 yields por rutina y 4 workers:

- 1.024 dispatches iniciales.
- 32.768 reanudaciones.
- 33.792 dispatches totales.
- Warm-up fuera del intervalo medido.
- Separación de dispatch inicial, reanudación no terminal y finalización terminal.

### 2.1 Tres muestras instrumentadas con llamadas y bytes simultáneos

Cada muestra fue un proceso independiente y usó `allocation-instrumentation` con `RUST_GMP_COUNT_ALLOCATION_BYTES=1`.

| Métrica | Muestra 1 | Muestra 2 | Muestra 3 |
|---|---:|---:|---:|
| Rutinas | 1.024 | 1.024 | 1.024 |
| Yields por rutina | 32 | 32 | 32 |
| Dispatches | 33.792 | 33.792 | 33.792 |
| Allocation calls totales | 4.125 | 4.125 | 4.125 |
| Bytes solicitados totales | 2.021.528 | 2.021.528 | 2.021.528 |
| Reallocations totales | 12 | 12 | 12 |
| Calls no terminales | **0** | **0** | **0** |
| Bytes no terminales | **0** | **0** | **0** |
| Reallocations no terminales | **0** | **0** | **0** |
| Stacks activos al terminar | 0 | 0 | 0 |

Las allocations restantes están clasificadas fuera de las reanudaciones no terminales:

- 2.065 llamadas de asignación inicial por muestra.
- 2.060 llamadas en dispatches terminales por muestra.
- 1.567.632 bytes en dispatches terminales.
- 4 reallocations terminales.
- 0 allocations no clasificadas.
- El total de 12 reallocations incluye las fases inicial/terminal; el contador no terminal es cero.

La distribución por worker/etapa deja `outcome_publication`, construcción/envío de eventos, liberación del permit, Drop de la tarea y liberación del entry sin allocations no terminales. El gate del benchmark falla si cualquier reanudación no terminal registra una llamada, bytes o reallocation.

Artifacts:
- [Sample 1](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47968893922)
- [Sample 2](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47968893922)
- [Sample 3](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47968893922)

## 3. Latencia yield/resume

La matriz del workflow ejecutó 101 muestras batch: diez shards con 10 muestras y un shard con 1 muestra. No son 110; el total reproducible es **101**.

Cada muestra mide 32.768 reanudaciones stackful. Distribución de las 101 medias de lote (ns por resume), calculada sobre los artifacts:

| Métrica | Resultado |
|---|---:|
| p50 | 18.558 ns |
| p95 | 28.526 ns |
| p99 | 29.586 ns |
| Mínimo | 5.035 ns |
| Máximo | 32.367 ns |
| Media aritmética | 16.871,18 ns |

Los runners compartidos no garantizan CPU idéntica entre shards. Estas estadísticas son evidencia diagnóstica, no una comparación controlada de rendimiento entre versiones. Cada shard también conserva una distribución de latencia individual para su primera muestra; no se debe mezclar el máximo observado con p99.

## 4. Cardinalidad de continuaciones stackful suspendidas

Benchmark: `benches/stackful_suspension_scale.rs`.

Matriz completada en Go-inspired: 1.000, 10.000, 50.000, 100.000 y **1.000.000** continuaciones stackful. El job de 1M terminó con 1.000.000 en Waiting y luego 1.000.000 reanudadas, usando 4 workers.

### 4.1 Medición de 1.000.000

| Métrica | Resultado |
|---|---:|
| Continuaciones realmente suspendidas | 1.000.000 |
| Dispatches de suspensión | 1.000.000 |
| Tiempo de creación + suspensión | 5.583.668.282 ns |
| Tiempo por suspensión | 5.583 ns |
| Stack size configurable | 16.384 bytes |
| Reserva virtual por rutina (guard + usable/stride) | 20.480 bytes |
| Reserva virtual total | 20.480.000.000 bytes |
| Bytes accesibles totales | 16.384.000.000 bytes |
| RSS mientras Waiting | 5.495.428 KiB |
| PSS mientras Waiting | 5.493.704 KiB |
| Anonymous mientras Waiting | 5.493.016 KiB |
| Private dirty mientras Waiting | 5.493.640 KiB |
| Shared clean mientras Waiting | 1.788 KiB |
| Swap mientras Waiting | 0 KiB |
| VmSize mientras Waiting | 21.769.912 KiB |
| Dispatches de reanudación | 1.000.000 |
| Tiempo wake + resume | 6.339.196.363 ns |
| Tiempo wake + resume por rutina | 6.339 ns |
| Workers utilizados | 4 |
| Active stacks tras completar | 0 |

### 4.2 Memoria durante teardown y purge

| Fase | Reserva stack virtual | Slots libres | RSS KiB | PSS KiB | Anonymous KiB | VmSize KiB |
|---|---:|---:|---:|---:|---:|---:|
| Waiting | 20.480.000.000 B | 0 | 5.495.428 | 5.493.704 | 5.493.016 | 21.769.912 |
| Tras completar, antes de teardown workers | 20.480.000.000 B | 1.000.000 | 5.658.788 | 5.657.064 | 5.656.376 | 21.937.064 |
| Tras shutdown workers | 1.310.720 B | 64 | 1.200.328 | 1.198.482 | 1.197.788 | 1.473.364 |
| Tras trim por defecto | 1.310.720 B | 64 | 1.200.328 | 1.198.482 | 1.197.788 | 1.473.364 |
| Tras pressure trim | **0 B** | **0** | 1.200.072 | 1.198.226 | 1.197.532 | 1.472.084 |
| Tras `malloc_trim(0)` | **0 B** | **0** | **18.632** | **16.786** | **16.092** | **1.471.956** |

No quedan stacks activos, reserva virtual del allocator ni slots libres después del pressure trim. El RSS residual de aproximadamente 1,20 GiB no corresponde a stacks todavía mapeados: el pressure trim ya redujo a cero la reserva y los slots. La caída a 18.632 KiB tras `malloc_trim(0)` demuestra retención de páginas en el heap/arenas del allocator de proceso. No se introduce `malloc_trim` en cada yield/resume ni como operación automática de producción: es una operación global del proceso y debe mantenerse explícita, fuera del camino caliente, bajo política de presión/shutdown.

## 5. Auditoría ABI AMD64, unsafe y migración

Documento revisado: `docs/audits/f6-1-resumable-abi-unsafe-audit.md`.

La auditoría manual cubre los bloques unsafe, FFI y `unsafe impl Send` alcanzables desde la ruta F6.1:

- MachineContext: 80 bytes, alineación 16, offsets comprobados en compilación.
- Guardado/restauración de RSP, RIP/continuación, RBX, RBP y R12–R15.
- Control x87 y bits de control MXCSR.
- Alineación SysV AMD64 y limpieza DF mediante `cld`.
- Integridad de los 128 bytes del red zone mediante probe ensamblador en switch resumible real.
- Ownership estable por Arc/Pin, exclusión durante la ventana de transferencia y limpieza RAII de TLS transitorio.
- Ownership del stack y permiso exclusivo de ejecución; no se implementa Sync para el stack.
- Revisión de FFI, rangos de mprotect/munmap y límites de reserva.
- Migración de 256 suspensiones entre al menos dos workers nativos conservando la dirección de una variable local.
- Pruebas reales de restauración x87/MXCSR, DF y red zone.
- Pruebas de panic, shutdown, wake races y publicación exactamente una vez.

El alcance de la auditoría está limitado a la ruta stackful Linux/AMD64 de F6.1; no certifica subsistemas ni arquitecturas ajenas a ese alcance. TLS de aplicaciones ligado a un worker no se promete a través de migraciones.

## 6. Corrección de allocations

El baseline identificó una asignación de 39 bytes en `DispatchTask::drop`: el mensaje de error de worker se construía incondicionalmente aun cuando el dispatch había terminado correctamente.

La primera corrección eliminó esa asignación, pero la instrumentación de mayor cardinalidad encontró una liberación de la referencia Routine después de publicar el outcome. El arreglo final transfiere el ownership de Routine directamente a los eventos Yielded/Waiting y libera la referencia antes de publicar completion/failure. La mutación permanece confinada a cada DispatchTask; no se comparten referencias mutables entre workers.

También se extrajeron los módulos de outcome y Drop y `dispatch.rs` quedó por debajo del límite de 200 líneas.

## 7. Decisión para ADR 013

La implementación stackful y sus criterios de aceptación funcionales quedan respaldados por el commit y los artifacts citados. El ADR puede pasar a **Accepted for F6.1 on Linux x86_64**, con estas limitaciones explícitas:

1. La validación ABI no se extiende a otras arquitecturas.
2. Las cifras Rust/Go de este workflow son diagnósticas y no permiten una afirmación global de superioridad.
3. El RSS post-shutdown se explica por retención del heap/arenas del allocator de proceso; los mappings/slots del stack allocator sí se liberan. `malloc_trim` devuelve el RSS cerca del baseline, pero no se invoca automáticamente en el camino de producción.
4. MADV_COLD y MADV_PAGEOUT siguen deshabilitados; MADV_DONTNEED sigue prohibido para continuaciones vivas.

**No se mergeó ningún PR en esta validación.** La aprobación de CI y el cierre de ADR no autorizan por sí solos el merge de PR #37, #38 o #39; se mantienen separados hasta revisar sus bases, diffs y dependencias.
