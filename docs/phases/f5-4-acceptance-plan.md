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
| Modelo secuencial | Traza reproducible con semilla fija sobre local, injection, global y stealing; cada operación tiene completion y ejecución contabilizada | Versión reforzada añadida; revalidación pendiente (run #919) |
| Ejecución única | Contador por rutina igual a uno; reclamación concurrente de una G no permite doble dispatch | Regresiones F5.2 existentes; incluir en suite completa |
| Cuatro fuentes | Contadores de selección coinciden con las rutas esperadas; rotación no omite una fuente con trabajo disponible | Regresión F5.2 existente y modelo nuevo |
| Admisión/overflow | Capacidad acotada; rechazo devuelve WorkItem intacto; cierre rechaza admisión | Regresiones F5.1/F5.2 |
| Stealing | Inspección acotada, movimiento de ownership y ejecución exactamente una vez | Regresión F5.2 y modelo nuevo |
| Concurrencia | Productores concurrentes, reclamaciones competidoras y dispatch/shutdown sin pérdidas | Regresiones F5.2/F5.3; CI pendiente |
| Parking/wake-up | Publicación antes/durante espera, wake-up sin pérdida, retorno a idle y shutdown de pump bloqueado | Regresiones F5.3 |
| Ausencia de polling | Worker bloqueado por recepción y pump bloqueado por Condvar; no sleeps/spin/polling | Diseño y verificaciones arquitectónicas F5.3 |
| Métricas | Profundidad final cero; intentos = completados + fallidos; distribución por fuente/worker coherente | Regresiones F5.3 y benchmark |
| Fairness | Medición de rotación y declaración explícita de límites; no prometer fairness global estricta | Revisión/documentación pendiente |
| Rendimiento | Benchmark scheduler, 1/2/4 workers, cargas 32/128/512, warm-up, diez muestras, throughput y latencias | Target compila y pasa Clippy; smoke execution de CI añadido, ejecución dedicada pendiente |
| Reproducibilidad | Commit, toolchain, CPU, kernel, governor, comandos y salida bruta persistidos | Pendiente de ejecución en host de referencia |
| CI | Formatting, forbidden patterns, límites arquitectónicos, Clippy, tests all-features, rustdoc, compilación y smoke execution del benchmark | Baseline anterior: 7/7 en run #900; head actual: run #919 pendiente |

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
