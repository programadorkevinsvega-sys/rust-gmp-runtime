# F5.4 — Plan de aceptación final del Scheduler

## Estado

En implementación. Esta especificación no representa evidencia de que las
pruebas o benchmarks se hayan ejecutado. Los resultados se añadirán solo tras
ejecuciones verificadas.

## Alcance

F5.4 acepta el Scheduler one-shot actual sobre Linux x86_64. No amplía el
contrato ni adelanta F6. Quedan fuera yield, Running -> Runnable por cesión,
Waiting, suspensión/reanudación de G, wake-up de G, bloqueo cooperativo,
preemption, I/O y asignación dinámica M-P.

## Matriz de aceptación

| Área | Evidencia requerida | Estado |
|---|---|---|
| Modelo secuencial | Traza reproducible con semilla fija sobre local, injection, global y stealing; cada operación tiene completion y ejecución contabilizada | Aprobado en run #927; semilla fija, cola de referencia, completion y ejecución única verificados |
| Ejecución única | Contador por rutina igual a uno; reclamación concurrente de una G no permite doble dispatch | Regresiones F5.2 existentes; incluir en suite completa |
| Cuatro fuentes | Contadores de selección coinciden con las rutas esperadas; rotación no omite una fuente con trabajo disponible | Regresión F5.2 existente y modelo nuevo; run #927 aprobado |
| Admisión/overflow | Capacidad acotada; rechazo devuelve WorkItem intacto; cierre rechaza admisión | Regresiones F5.1/F5.2 |
| Stealing | Inspección acotada, movimiento de ownership y ejecución exactamente una vez | Regresión F5.2 y modelo nuevo; run #927 aprobado |
| Concurrencia | Productores concurrentes, reclamaciones competidoras y dispatch/shutdown sin pérdidas | Regresiones F5.2/F5.3; suite CI run #927 aprobada |
| Parking/wake-up | Publicación antes/durante espera, wake-up sin pérdida, retorno a idle y shutdown de pump bloqueado | Regresiones F5.3 |
| Ausencia de polling | Worker bloqueado por recepción y pump bloqueado por Condvar; no sleeps/spin/polling | Diseño y verificaciones arquitectónicas F5.3 |
| Métricas | Profundidad final cero; intentos = completados + fallidos; distribución por fuente/worker coherente | Regresiones F5.3 y benchmark |
| Fairness | Medición de rotación y declaración explícita de límites; no prometer fairness global estricta | Revisado: rotación de fuente y Processor acotada; stealing bounded; no se promete fairness global estricta; regresión F5.2 cubre local/injection/global/stealing |
| Rendimiento | Benchmark scheduler, 1/2/4 workers, cargas 32/128/512, warm-up, diez muestras, throughput y latencias | Ejecutado 9 configuraciones × 10 muestras en run #927; raw y análisis versionados; host dedicado controlado pendiente |
| Reproducibilidad | Commit, toolchain, CPU, kernel, governor, comandos y salida bruta persistidos | Metadatos, 90 muestras y raw persistidos para run #927; repetición en host de referencia controlado pendiente |
| CI | Formatting, forbidden patterns, límites arquitectónicos, Clippy, tests all-features, rustdoc, compilación y smoke execution del benchmark | Aprobado 8/8 en run #927 sobre el head validado; 142 passed, 0 failed, 2 ignored (VMA/allocator preexistentes) |

## Benchmark

Comando:

`RUSTUP_TOOLCHAIN=1.85.0 cargo bench --bench scheduler`

El target prepara trabajo antes de cronometrar, mide admisión, dispatch y
end-to-end y verifica la cantidad exacta de ejecuciones y completions. Los
resultados se guardan en `docs/benchmarks/results/<fecha>-<commit>-scheduler.txt`
y el análisis en el archivo Markdown correspondiente. Diez muestras permiten
informar mediana, máximo observado y dispersión; no justifican llamar p99 al
máximo. Los tiempos de CI compartido no se consideran benchmark de rendimiento.

## Criterio de cierre

F5.4 solo se cierra cuando cada fila de la matriz tiene evidencia verificable,
el benchmark se ejecutó y sus datos brutos/análisis están versionados, CI está
verde sobre el último commit, no hay defectos críticos y la documentación
describe fielmente las garantías y límites. Cualquier resultado fallido,
ignorado o no ejecutado debe quedar explícito. No se crea F5.5.

## Evidencia CI inicial

- PR: [#31](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/31).
- Workflow: [run #900](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47256829254).
- Head validado: `e704f344d7d3656d701a061288d9697b1206dc74`.
- Jobs: 7/7 aprobados (Formatting, Documentation, Clippy, Tests all-features,
  Architectural boundaries, Forbidden patterns y Scheduler benchmark build).
- Suite principal: 142 passed, 0 failed, 2 ignored. Los dos ignorados son
  pruebas manuales VMA/allocator que ya existían y no pertenecen a F5.4.
- La versión inicial de `seeded_sequential_model_preserves_every_routine_exactly_once`
  pasó en run #900; después se fortaleció para mantener un modelo de pendientes
  y verificar la profundidad de cola tras cada operación. Esa versión reforzada
  espera revalidación en run #919. El benchmark compiló y pasó Clippy en #900; se
  añadió un smoke execution job y su resultado está pendiente.

## Evidencia F5.4 — ejecución de aceptación CI

- Workflow: [run #927](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47258277813), commit medido `e5e60f2755ad15f156c299b5b9a4d7c81c4dfee2`.
- CI: 8/8 jobs aprobados: Formatting, Documentation, Clippy, Tests, Architectural boundaries, Forbidden patterns, Scheduler benchmark build y Scheduler benchmark execution.
- Suite: 142 passed, 0 failed, 2 ignored. Las dos ignoradas son las pruebas manuales VMA/allocator preexistentes, fuera del alcance de F5.4.
- Benchmark: ejecución real de las 9 combinaciones (1/2/4 workers × 32/128/512 tareas), 10 muestras por combinación, 90 muestras totales.
- Entorno: Linux x86_64, Rust 1.85.0, AMD EPYC 7763, kernel 7.0.0-1020-azure, governor no disponible, stack 32 KiB.
- Salida bruta: [2026-12-04-e5e60f2755ad15f-scheduler.txt](../benchmarks/results/2026-12-04-e5e60f2755ad15f-scheduler.txt).
- Análisis: [2026-12-04-438c70bdf2c1b47-scheduler.md](../benchmarks/results/2026-12-04-438c70bdf2c1b47-scheduler.md).
- Artifact workflow: conservado durante 90 días en run #927.
- Limitación: runner hospedado y governor desconocido; resultados diagnósticos, no baseline de rendimiento. Se requiere repetición en host dedicado y controlado para aceptar una línea base comparativa.
