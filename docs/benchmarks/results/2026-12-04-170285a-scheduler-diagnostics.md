# Scheduler diagnostics — 2026-12-04

- **Commit:** `170285a943dbc33fbde7d1206d346bdbd67f810a`
- **PR:** #36
- **Toolchain:** Rust 1.85.0
- **Ejecución:** tres repeticiones donde se indica; resultados diagnósticos por subsistema.

Este informe agrupa diagnósticos ejecutados sobre el mismo commit. No deben sumarse sus tiempos para inferir el end-to-end: son workloads independientes.

## Context switching

Tres repeticiones, diez muestras por repetición:
- llamada directa p50 por repetición: 2 ns, 5 ns y 6 ns; mediana entre repeticiones: 5 ns.
- `run_once` p50: 154 ns, 155 ns y 159 ns; mediana: 155 ns.
- `run_once` incluye trampoline, `catch_unwind`, lifecycle y primer toque del stack. No es una medición pura de cambio de contexto.

## Routine lifecycle

Lotes de 64 rutinas, diez muestras por repetición y tres repeticiones:
- medianas de lote: 31,319 µs, 27,881 µs y 27,688 µs.
- mediana de las tres medianas: 27,881 µs.
- baseline de native thread: 4,744 ms, 3,112 ms y 1,670 ms; mediana: 3,112 ms.

No interpretar esta comparación como equivalencia semántica entre una Routine y un thread nativo.

## Machine dispatch stabilized

30 muestras por configuración, batches de 128 tareas, workers 1/2/4 y kernels noop, CPU-light y CPU-moderate. Mediana de las tres medianas end-to-end:

| Workers | Noop | CPU light | CPU moderate |
|---:|---:|---:|---:|
| 1 | 287,398 µs | 287,606 µs | 287,730 µs |
| 2 | 226,200 µs | 230,723 µs | 226,875 µs |
| 4 | 258,985 µs | 250,094 µs | 266,526 µs |

Descomposición interna (mediana de medianas):
- publish: 5,243 µs
- processor_queue_roundtrip: 29,143 µs
- permit_claim_yield: 13,088 µs
- terminal_lifecycle: 12,731 µs
- one_shot_context: 18,801 µs
- caller_target_selection: 845 ns
- cross_thread_channel_roundtrip: 33,440 µs

Los microbenchmarks de fases son diagnósticos independientes, no sumandos garantizados del end-to-end.

## Work stealing y migración

Cuatro workers, 256 tareas, diez muestras por escenario/repetición y tres repeticiones. En cada muestra se completaron 256/256 tareas, con 192 steals y 192 migraciones; 64 dispatches por worker y 1.920 steals acumulados por escenario/repetición.

Medianas run-level:
- single victim: 2.515.569 ns, 889.863 ns y 1.896.633 ns; mediana 1.896.633 ns.
- skew 90/10: 1.704.026 ns, 853.751 ns y 1.914.233 ns; mediana 1.704.026 ns.

La contabilidad prueba que la ruta de stealing/migración se ejecuta. La dispersión de tiempos es material; no se afirma que más steals mejoren throughput por sí mismos.

## Memory benchmark

Tres repeticiones, diez muestras, lotes de 64:
- stack batch: mediana de medianas 113,010 ns.
- native thread batch: 1.211.738 ns.
- una repetición fue más lenta: 448.736 ns y 2.811.966 ns respectivamente.
- stack mapping: 4 MiB accesibles, ~4,25 MiB reservados, 158 VMAs y RSS ~2,1–2,2 MiB.
- native threads: 349 VMAs, virtual size ~2,2 GiB y RSS ~3,1–3,3 MiB.

Estas medidas representan distintos modelos de memoria y no prueban equivalencia de consumo entre stacks y threads.

## Heap allocations

Tres repeticiones, diez muestras por escenario y 10k operaciones por muestra:
- Routine create/discard/drop: mediana 20k allocs, 3,88 MB asignados/liberados, 20k deallocs; cero reallocations; delta live normalmente cero.
- WorkItem create/drop: 30k allocs, 9 MB asignados/liberados, 30k deallocs; cero reallocations y delta live cero.
- mediana run-level: Routine 3,024 ms; WorkItem 3,71 ms.

## Límites de interpretación

- Los tiempos son sensibles al runner y muestran dispersión entre repeticiones.
- No combinar microbenchmarks aislados para fabricar un modelo end-to-end.
- No llamar p99 al máximo observado cuando la muestra no lo respalda.
- La instrumentación de heap y contadores puede añadir overhead; separar diagnósticos instrumentados de throughput no instrumentado.
- Los resultados son líneas base diagnósticas para este commit, no garantía de rendimiento en producción.
