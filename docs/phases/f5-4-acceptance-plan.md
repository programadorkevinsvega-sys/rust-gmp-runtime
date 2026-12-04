# F5.4 — Plan de aceptación final del Scheduler

## Estado

F5.4 sigue abierta. La suite CI completa ya está aprobada sobre el HEAD
`3195e6cf710fc0a7ca42cc204191513247aa96dc` (run #953). El benchmark de CI
también ejecutó las nueve configuraciones y conservó sus 90 muestras, pero
corresponde a un runner hospedado compartido y es evidencia diagnóstica, no un
baseline de rendimiento controlado. Falta registrar/proveer el runner dedicado,
ejecutar allí el workflow manual sobre el HEAD definitivo y revisar esa evidencia.

## Alcance

F5.4 acepta el Scheduler one-shot actual sobre Linux x86_64. No amplía el
contrato ni adelanta F6. Quedan fuera yield, Running -> Runnable por cesión,
Waiting, suspensión/reanudación de G, wake-up de G, bloqueo cooperativo,
preemption, I/O y asignación dinámica M-P.

## Matriz de aceptación

| Área | Evidencia requerida | Estado |
|---|---|---|
| Modelo secuencial | Traza reproducible con semilla fija sobre local, injection, global y stealing; cada operación tiene completion y ejecución contabilizada | Aprobado: modelo con cola de referencia y validación de profundidad/completion en suite CI #953 |
| Ejecución única | Contador por rutina igual a uno; reclamación concurrente de una G no permite doble dispatch | Aprobado: regresiones de reclamación/ejecución única incluidas en suite CI #953 |
| Cuatro fuentes | Contadores de selección coinciden con las rutas esperadas; rotación no omite una fuente con trabajo disponible | Aprobado: regresión F5.2 y benchmark #953 muestran local/injection/global/steal en escenarios multi-worker |
| Admisión/overflow | Capacidad acotada; rechazo devuelve WorkItem intacto; cierre rechaza admisión | Aprobado por regresiones F5.1/F5.2 ejecutadas en suite CI #953 |
| Stealing | Inspección acotada, movimiento de ownership y ejecución exactamente una vez | Aprobado por regresiones F5.2 ejecutadas en suite CI #953; benchmark #953 contabiliza trabajo robado |
| Concurrencia | Productores concurrentes, reclamaciones competidoras y dispatch/shutdown sin pérdidas | Aprobado por regresiones F5.2/F5.3 ejecutadas en suite CI #953 |
| Parking/wake-up | Publicación antes/durante espera, wake-up sin pérdida, retorno a idle y shutdown de pump bloqueado | Aprobado por regresiones F5.3 ejecutadas en suite CI #953 |
| Ausencia de polling | Worker bloqueado por recepción y pump bloqueado por Condvar; no sleeps/spin/polling | Aprobado por diseño y verificaciones arquitectónicas de CI #953 |
| Métricas | Profundidad final cero; intentos = completados + fallidos; distribución por fuente/worker coherente | Suite y benchmark CI #953 aprobados; revisión de las 90 muestras y de la consistencia final pendiente con el host controlado |
| Fairness | Medición de rotación y declaración explícita de límites; no prometer fairness global estricta | Aprobado: rotación de fuente y Processor acotada; stealing bounded; no se promete fairness global estricta; regresión F5.2 cubre local/injection/global/stealing |
| Rendimiento | Benchmark scheduler, 1/2/4 workers, cargas 32/128/512, warm-up, diez muestras, throughput y latencias | 9 configuraciones × 10 muestras ejecutadas en CI #953; diagnóstico hospedado disponible. Aceptación del baseline controlado pendiente |
| Reproducibilidad | Commit, toolchain, CPU, kernel, governor, comandos y salida bruta persistidos | CI #953 conserva artifact y metadatos de Linux x86_64/Rust 1.85.0/AMD EPYC 7763/kernel 7.0.0-1020-azure; governor unavailable. Repetición dedicada pendiente |
| Runner controlado | Host dedicado Linux x86_64, mínimo 4 CPUs, governor performance, load/idle dentro de umbrales, etiqueta f5-benchmark | Pendiente: registrar/proveer runner dedicado y confirmar que cumple todas las puertas |
| CI | Formatting, forbidden patterns, límites arquitectónicos, Clippy, tests all-features, rustdoc, compilación y ejecución del benchmark | Aprobado 8/8 en run #953 sobre el HEAD actual; 142 passed, 0 failed, 2 ignored (pruebas manuales VMA/allocator preexistentes) |

## Benchmark

Benchmark estándar de CI:

`RUSTUP_TOOLCHAIN=1.85.0 cargo bench --bench scheduler`

El target prepara trabajo antes de cronometrar, mide admisión, dispatch y
end-to-end y verifica la cantidad exacta de ejecuciones y completions. Las
nueve configuraciones son 1/2/4 workers × 32/128/512 tareas, con diez muestras
por configuración. Diez muestras permiten informar mediana, máximo observado
y dispersión; no justifican llamar p99 al máximo.

Los tiempos de runners hospedados compartidos son diagnósticos y no se consideran
un baseline de rendimiento. El workflow controlado
`.github/workflows/f5-4-controlled-benchmark.yml` exige un runner self-hosted
con etiquetas `self-hosted`, `linux`, `x64`, `f5-benchmark`, governor
`performance`, carga baja e idle >=95% durante 15 segundos. Fija el benchmark
a cuatro CPUs permitidas y exige nueve resúmenes y 90 muestras. La guía de
provisión y ejecución está en
[`F5.4-CONTROLLED-RUNNER.md`](../benchmarks/F5.4-CONTROLLED-RUNNER.md).

## Criterio de cierre

F5.4 solo se cierra cuando cada fila de la matriz tiene evidencia verificable,
el benchmark controlado se ejecutó sobre el HEAD definitivo y sus datos
brutos/análisis y metadatos están versionados o preservados como artifact,
CI está verde sobre ese mismo HEAD, no hay defectos críticos y la documentación
describe fielmente las garantías y límites. Cualquier resultado fallido,
ignorado o no ejecutado debe quedar explícito. No se crea F5.5.

## Evidencia CI — run #953 (validación vigente)

- PR: [#31](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/31).
- Workflow: [run #953](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47260341950).
- HEAD validado: `3195e6cf710fc0a7ca42cc204191513247aa96dc`.
- Jobs: 8/8 aprobados: Formatting, Documentation, Clippy, Tests, Architectural boundaries, Forbidden patterns, Scheduler benchmark build y Scheduler benchmark execution.
- Suite principal: 142 passed, 0 failed, 2 ignored. Las dos ignoradas son pruebas manuales VMA/allocator preexistentes, fuera del alcance F5.4.
- Benchmark: 9 resúmenes y 90 muestras verificadas (10 por configuración); ejecución correcta y artifact preservado durante 90 días.
- Entorno de esa ejecución: Linux x86_64, Rust 1.85.0, AMD EPYC 7763, kernel 7.0.0-1020-azure, governor unavailable, stack 32 KiB.
- Artifact: [scheduler-benchmark-3195e6cf710fc0a7ca42cc204191513247aa96dc](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47260341950/artifacts/15805973374).
- Limitación: el runner hospedado y el governor desconocido impiden tratar estos tiempos como baseline controlado.

## Evidencia del benchmark controlado — pendiente

- Workflow: [run controlado #1](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47260336465). Estado observado: `queued`; no hay runner elegible `self-hosted/linux/x64/f5-benchmark` online, por lo que todavía no existen muestras ni artifact controlado.
- No se deben usar los tiempos de CI #953 como sustituto del benchmark controlado: ese runner hospedado no acredita governor `performance`.

## Evidencia histórica

- [Run #927](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47258277813), commit `e5e60f2755ad15f156c299b5b9a4d7c81c4dfee2`: 8/8 jobs aprobados, 142 passed, 0 failed y 2 ignored; nueve configuraciones y 90 muestras en runner hospedado. Se conserva como validación anterior, no sustituye la validación vigente #949 ni el benchmark controlado pendiente.
