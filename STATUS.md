# Estado del proyecto

**Rama principal:** `main`.

## Estado funcional

- **F1-F4.3:** cerradas e integradas.
- **F5.1 — WorkItem, admisión y colas:** cerrada e integrada.
- **F5.2 — selección, dispatch y stealing:** cerrada e integrada.
- **F5.3 — parking, wake-up, shutdown y métricas iniciales:** cerrada e integrada mediante [PR #30](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/30), merge commit `6ae042e2fd2a8033e6ef36259e86e4ab4357db74`.
- **F5.4 — aceptación final y benchmarks reproducibles:** en implementación en `phase/f5-4-acceptance-benchmarks` (PR #31). CI inicial aprobado 7/7; 142 pruebas pasaron, 0 fallaron y 2 pruebas manuales preexistentes de VMA/allocator siguen ignoradas. El benchmark se ejecutó en CI: 9 configuraciones, 10 muestras cada una; salida bruta y análisis versionados. La medición en runner hospedado es diagnóstica; falta repetición en host dedicado/controlado antes de fijar baseline de rendimiento. Todavía no se declara cerrada.

PR #30 cerró F5.3 con CI completo: 6/6 jobs aprobados; 141 pruebas pasaron, 0 fallaron y 2 pruebas manuales preexistentes quedaron ignoradas (diagnóstico de VMA/allocator, fuera del alcance F5.3).

## Alcance actual de F5

El Scheduler implementa admisión acotada, selección rotativa de local/injection/global/stealing, reclamación exclusiva por Routine, dispatch one-shot, pump finito caller-driven, parking del caller mediante Condvar, notificación coordinada, shutdown y métricas diagnósticas. No es un servicio autónomo en segundo plano.

F5 no implementa yield, transición Running -> Runnable por cesión, Waiting, suspensión/reanudación de G, wake-up de G, bloqueo cooperativo ni preemption. Esos mecanismos pertenecen a F6.

## F5.4 en curso

- Modelo secuencial determinista con semilla fija y trazas para las cuatro fuentes; versión reforzada aprobada en run #927.
- Matriz integral de aceptación: ejecución única, ausencia de pérdidas/duplicados, stealing, reclamación concurrente, publicación, parking/wake-up, shutdown y consistencia de métricas.
- Benchmark del Scheduler para cargas baja/media/alta y 1/2/4 workers, con throughput, latencia, distribución por fuente/worker y diez repeticiones; 9 configuraciones × 10 muestras ejecutadas; raw y análisis versionados; repetición en host dedicado/controlado pendiente.
- Compilación del benchmark en CI aprobada. Workflow [run #900](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47256829254): 7/7 jobs aprobados; suite principal 142/0/2 (passed/failed/ignored). Run #927 ejecutó el benchmark completo en runner Linux x86_64 con Rust 1.85.0; 90 muestras, metadatos y salida bruta versionados. Por ser runner hospedado y tener governor no disponible, sus tiempos son diagnósticos, no baseline. Repetición dedicada/controlada pendiente.
- Informe final con evidencia, limitaciones y decisión de aceptación.

El último workflow del head actual, [run #919](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47257284528), está pendiente de iniciar jobs; el baseline anterior no sustituye esa revalidación. Run #927 aprobó 8/8 jobs; suite 142 passed, 0 failed, 2 ignored (pruebas manuales VMA/allocator preexistentes). La ejecución del benchmark y sus resultados están versionados. El cierre aún requiere repetición en host dedicado/controlado y revisión final de la matriz de aceptación.

## Etapas de desacoplamiento

- Etapa 1 — Context ↔ Routine: cerrada e integrada (PR #11).
- Etapa 2 — Processor ↔ Scheduler / Machine routing: cerrada e integrada (PR #17).
- Etapa 3 — Machine ↔ Processor: cerrada e integrada (PR #18).
- Etapa 4 — Stack ↔ Platform: cerrada e integrada (PR #23).

## Evidencia histórica de integración

- Etapa 1 — Context ↔ Routine: [PR #11](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/11).
- Etapa 2 — Processor ↔ Scheduler / Machine routing: [PR #17](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/17), merge commit `5a7c69aa5a79a23d87eab902d8c32e50585a113c`.
- Etapa 3 — Machine ↔ Processor: [PR #18](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/18), merge commit `5e422823a3a45cafacbb9ad39ebc0f442cb14cfd`; CI post-merge run #311, 6/6 jobs.
- Etapa 4 — Stack ↔ Platform: [PR #23](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/23), merge commit `0849aaf7066713a91898aed4bd5d3c18410efd7e`; CI post-merge run #417, 7/7 jobs.
- F5.3: [PR #30](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/30), merge commit `6ae042e2fd2a8033e6ef36259e86e4ab4357db74`; CI 6/6 jobs, 141 passed, 0 failed, 2 ignored.

## Estado de implementación y plataforma

- En Linux x86_64, cada worker ejecuta una G una sola vez en stack alternativo, retorna al stack del worker y entrega resultado/panic mediante join handle.
- MachineManager transporta a MachineId explícito y no selecciona destino. Scheduler aporta selección acotada, dispatch y stealing.
- Context switching específico de Linux x86_64/System V AMD64. No se declara soporte para otras plataformas.
- No hay dependencias externas directas ni transitivas permitidas por el diseño.

## Documentos de referencia

- [SPEC.md](./SPEC.md): especificación técnica.
- [PHASES.md](./PHASES.md): roadmap, alcance y puertas de salida.
- [Scheduler](./docs/scheduler.md): ownership, política, selección y límites F5/F6.
- [Auditoría de entrada F5](./docs/phases/phase-5-entry-audit.md).
- [Diseño F5.3](./docs/phases/f5-3-parking-metrics-design.md).
- [Metodología de benchmarks](./docs/benchmarks/methodology.md).
- [ADR 004](./docs/decisions/004-scheduler-design.md), [ADR 008](./docs/decisions/008-processor-scheduler-boundary.md), [ADR 009](./docs/decisions/009-machine-processor-boundary.md) y [ADR 010](./docs/decisions/010-routine-scheduler-boundary.md).


## Restricción arquitectónica vigente: stack backends

El desacoplamiento de Fixed Stack y Go-inspired está en desarrollo en el
[PR #35](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/35).
La integración debe compartir solo un contrato mínimo y conservar las
implementaciones y políticas nativas de cada motor. Scheduler, Machine y
Processor no asumen responsabilidades de allocators o memoria de stacks;
Routine conserva el lease. El PR permanece sujeto a CI y aceptación: no se
declara integrado ni aprobado hasta completar esas verificaciones.

Referencia normativa: [SPEC Parte XXIII](./SPEC.md),
[reglas de backends](./agente_rules.d/55-stack-backends.md) y
[documentación de integración](./docs/architecture/stack-backend-integration.md).

### Integración de cachés Go-inspired en PR #35

- El adaptador del backend conecta el ciclo de vida de `Routine` con las APIs
  nativas `allocate_cached()` y `release_to_cache()`; no modifica algoritmos
  internos del motor.
- Cada hilo nativo usa su propia `ProcessorStackCache`, propiedad privada del
  adaptador. Los leases migrados se devuelven a la caché del hilo que los libera,
  sin afinidad ni cambios en Scheduler/Processor. Los workers vacían su caché al
  salir; los hilos de aplicación de larga duración pueden llamar
  `StackBackend::flush_current_thread_cache()`.
- Se añadieron pruebas de concurrencia, migración entre hilos y work stealing
  real mediante Scheduler, verificando reutilización de la caché receptora.
- El benchmark `stack_backend_integration` compara Fixed y Go-inspired mediante
  ejecución stackful de Routine, stacks de 8 KiB, 1/2/4 workers, warmup, 10 muestras de 2.000 operaciones por worker, throughput,
  latencia p50/p95, asignaciones/liberaciones y contadores de caché. CI conserva
  el output crudo como artifact. El workflow también ejecuta el torneo nativo
  original Fixed/Go-inspired con 10 repeticiones y conserva su artifact.
- **Pendiente:** CI del HEAD actual, auditoría del artifact y comparación medida
  contra la referencia histórica superior a 1 millón de operaciones/s. No se
  declara preservado ese rendimiento hasta medirlo en condiciones equivalentes.


## Roadmap modular (planificado; no implementado)

Se añadió a [PHASES.md](./PHASES.md) el objetivo de workspace con cuatro crates independientes:
`core-runtime`, `actors`, `web` y `cloud`. El grafo permite únicamente
`actors -> core-runtime`, `web -> core-runtime` y
`cloud -> core-runtime`, con `cloud/actors` como dependencia opcional.
Se especifican APIs síncronas, cero crates externos, fases A/W/C/M/X,
matriz de combinaciones, pruebas de panic/Drop y benchmarks.

**Importante:** esta actualización es planificación arquitectónica. No afirma
que los crates/API/HTTP/OTP/RPC estén implementados ni cambia el estado de
F6.1 o de las fases existentes. La extracción del paquete actual a
`crates/core-runtime` queda condicionada a sus propias pruebas y CI.
