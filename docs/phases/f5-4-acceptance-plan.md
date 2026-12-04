# F5.4 — Plan de aceptación final del Scheduler

## Estado

F5.4 sigue abierta mientras se actualiza esta documentación y se repite la validación sobre el nuevo commit documental. El candidato funcional `47a687fd2cee4dd1c1c29082798103cba2de1e1e` ya tiene CI pull_request #1027 y CI push #1026 aprobados (8/8 jobs cada uno), además del benchmark GitHub-hosted #44 aprobado. El artifact #44 fue descargado y auditado: 9 resúmenes, 90 muestras (10 por configuración), contabilidad íntegra y SHA-256 coincidente con GitHub. La documentación no debe declarar el cierre hasta que CI y benchmark vuelvan a pasar sobre el commit que incluya esta actualización.

Se eliminó la dependencia de un runner self-hosted. El workflow F5.4 ahora usa
una VM hospedada por GitHub Actions (`ubuntu-24.04`), verifica Linux x86_64 y
al menos cuatro vCPU disponibles, fija el benchmark a cuatro CPUs permitidas,
registra metadatos y conserva las 90 muestras/9 resúmenes como artifact. La
VM hospedada permite ejecutar el benchmark sin provisionar ni registrar un
servidor externo. Sus tiempos siguen sujetos a variación de virtualización y
contención; no se presentarán como baseline de hardware dedicado.

## Alcance

F5.4 acepta el Scheduler one-shot actual sobre Linux x86_64. No amplía el
contrato ni adelanta F6. Quedan fuera yield, Running -> Runnable por cesión,
Waiting, suspensión/reanudación de G, wake-up de G, bloqueo cooperativo,
preemption, I/O y asignación dinámica M-P.

## Matriz de aceptación

| Área | Evidencia requerida | Estado |
|---|---|---|
| Modelo secuencial | Traza reproducible con semilla fija sobre local, injection, global y stealing; cada operación tiene completion y ejecución contabilizada | Suite CI #1027 aprobada en candidato 47a687fd; 142 passed, 0 failed; repetir sobre commit documental |
| Ejecución única | Contador por rutina igual a uno; reclamación concurrente de una G no permite doble dispatch | Suite CI #1027 aprobada en candidato 47a687fd; repetir sobre commit documental |
| Cuatro fuentes | Contadores de selección coinciden con las rutas esperadas; rotación no omite una fuente con trabajo disponible | CI #1027 y benchmark #44 aprobados; artifact confirma contabilidad de local/injection/global/steal; repetir sobre commit documental |
| Admisión/overflow | Capacidad acotada; rechazo devuelve WorkItem intacto; cierre rechaza admisión | Suite CI #1027 aprobada (142 passed, 0 failed); repetir sobre commit documental |
| Stealing | Inspección acotada, movimiento de ownership y ejecución exactamente una vez | CI #1027 y benchmark #44 aprobados; sumas por worker/fuente consistentes en las 90 muestras |
| Concurrencia | Productores concurrentes, reclamaciones competidoras y dispatch/shutdown sin pérdidas | Suite CI #1027 aprobada; 142 passed, 0 failed; repetir sobre commit documental |
| Parking/wake-up | Publicación antes/durante espera, wake-up sin pérdida, retorno a idle y shutdown de pump bloqueado | Suite CI #1027 aprobada; 142 passed, 0 failed; repetir sobre commit documental |
| Ausencia de polling | Worker bloqueado por recepción y pump bloqueado por Condvar; no sleeps/spin/polling | Job Architectural boundaries #1027 aprobado; repetir sobre commit documental |
| Métricas | Profundidad final cero; intentos = completados + fallidos; distribución por fuente/worker coherente | Artifact #44 auditado: 90/90 muestras, 9/9 resúmenes, 0 errores de suma fuente/worker; ZIP SHA-256 verificado |
| Fairness | Medición de rotación y declaración explícita de límites; no prometer fairness global estricta | Rotación de fuente y Processor acotada; stealing bounded; no se promete fairness global estricta |
| Rendimiento | Benchmark scheduler, 1/2/4 workers, cargas 32/128/512, warm-up, diez muestras, throughput y latencias | Benchmark #44 aprobado: 9 configuraciones × 10 muestras; mediana, máximo observado y dispersión disponibles; no se afirma p99 a partir de 10 muestras |
| Reproducibilidad | Commit, toolchain, CPU, kernel, runner, comandos y salida bruta persistidos | Artifact #44 conserva commit, Rust 1.85.0, Linux x86_64, kernel, CPU, vCPU, cpuset, carga y salida bruta; governor unavailable |
| Runner | VM hospedada por GitHub Actions, Linux x86_64, >=4 vCPU disponibles y evidencia de entorno | Aprobado: benchmark #44, Linux x86_64, 4 vCPU, cpuset 0-3; metadatos preservados |
| CI | Formatting, forbidden patterns, límites arquitectónicos, Clippy, tests all-features, rustdoc, compilación y ejecución del benchmark | Candidato 47a687fd: push #1026 y pull_request #1027, ambos 8/8 jobs verdes; tests 142 passed, 0 failed, 2 ignored (pruebas manuales VMA). Repetir en commit documental |

## Benchmark

El workflow
`.github/workflows/f5-4-controlled-benchmark.yml` usa
`runs-on: ubuntu-24.04` y no requiere runner self-hosted. Instala Rust
1.85.0, verifica al menos cuatro vCPU disponibles, registra entorno y fija el
benchmark a cuatro CPUs del cpuset permitido. Ejecuta:

`taskset -c <four-allowed-vCPUs> cargo bench --bench scheduler`

El target prepara trabajo antes de cronometrar, mide admisión, dispatch y
end-to-end y verifica cantidad exacta de ejecuciones y completions. Las nueve
configuraciones son 1/2/4 workers × 32/128/512 tareas, con diez muestras por
configuración. Diez muestras permiten informar mediana, máximo observado y
dispersión; no justifican llamar p99 al máximo.

GitHub-hosted es una VM efímera compartida a nivel de infraestructura. El
workflow registra CPU, kernel, vCPU, cpuset, carga y governor cuando está
disponible. La ausencia de governor no invalida la ejecución, porque GitHub no
expone control garantizado sobre la frecuencia física. Los tiempos son
diagnósticos de ese entorno, no una garantía de rendimiento ni un baseline
bare-metal aislado.

La guía está en
[`F5.4-CONTROLLED-RUNNER.md`](../benchmarks/F5.4-CONTROLLED-RUNNER.md).

## Criterio de cierre

F5.4 solo se cierra cuando cada fila de la matriz tiene evidencia verificable,
el benchmark GitHub-hosted se ejecutó sobre el HEAD definitivo y sus datos
brutos/análisis y metadatos están preservados como artifact, CI está verde
sobre ese mismo HEAD, no hay defectos críticos y la documentación describe
fielmente las garantías y límites. Cualquier resultado fallido, ignorado o no
ejecutado debe quedar explícito. No se crea F5.5.

## Evidencia histórica CI #953

- PR: [#31](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/31).
- Workflow: [run #953](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47260341950).
- Commit validado: `3195e6cf710fc0a7ca42cc204191513247aa96dc` (no es el HEAD actual).
- Jobs: 8/8 aprobados; 142 passed, 0 failed, 2 ignored (pruebas manuales VMA/allocator preexistentes).
- Benchmark: 9 resúmenes y 90 muestras; artifact preservado 90 días.
- Entorno: Linux x86_64, Rust 1.85.0, AMD EPYC 7763, kernel 7.0.0-1020-azure, governor unavailable.
- Artifact: [scheduler-benchmark-3195e6cf](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47260341950/artifacts/15805973374).
- Limitación: runner hospedado compartido; datos diagnósticos, no baseline de hardware dedicado.

## Ejecuciones actuales — HEAD 6e3c0f15

- [CI push #962](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47263302521): completado con éxito, 8/8 jobs; incluye formatting, forbidden patterns, arquitectura, Clippy, tests all-features, rustdoc, benchmark build y benchmark execution.
- [CI pull_request #963](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47263307159): completado con éxito, 8/8 jobs.
- [Benchmark GitHub-hosted #6](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47263302081): completado con éxito en VM Ubuntu 24.04; 4 vCPU, CPU Intel Xeon Platinum 8573C, kernel 7.0.0-1020-azure, cpuset 0-3, governor schedutil; 90 muestras y 9 resúmenes.
- Artifact benchmark hospedado: [f5-4-github-hosted-scheduler-6e3c0f15](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47263302081/artifacts/15807764633). Contiene metadatos y salida cruda.
- Artifact benchmark de CI: [scheduler-benchmark-6e3c0f15](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47263302521/artifacts/15806788865), también con 90 muestras y 9 resúmenes.
- El benchmark GitHub-hosted registra governor `schedutil`; esto se conserva como dato del entorno, no se fuerza a `performance`. La VM sigue siendo virtualizada y no ofrece aislamiento bare-metal.
- Las dos rutas CI validan el mismo SHA que el benchmark. La fase permanece abierta hasta completar revisión de métricas y todos los criterios funcionales/documentales.

## Evidencia histórica

- [Run #927](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47258277813), commit `e5e60f2755ad15f156c299b5b9a4d7c81c4dfee2`: 8/8 jobs aprobados, 142 passed, 0 failed y 2 ignored; nueve configuraciones y 90 muestras en runner hospedado. Es validación histórica, no sustituye CI sobre HEAD.


## Auditoría final del candidato 47a687fd

- Commit candidato: `47a687fd2cee4dd1c1c29082798103cba2de1e1e`.
- [CI push #1026](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47270309798): completado, 8/8 jobs aprobados.
- [CI pull_request #1027](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47270316355): completado, 8/8 jobs aprobados.
- La suite de tests del CI PR reportó 142 passed, 0 failed y 2 ignored: `stack::performance_scale_tests::high_vma_preflight_costs` (comparación manual de alto VMA/allocator) y `stack::performance_tests::vma_preflight_component_costs` (benchmark manual de componentes VMA). No son fallos ni pruebas funcionales omitidas del scheduler.
- [Benchmark GitHub-hosted #44](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47270309764): completado y aprobado en Linux x86_64, Intel Xeon 6975P-C, 4 vCPU, cpuset 0-3, Rust 1.85.0; governor `unavailable`.
- Artifact [f5-4-github-hosted-scheduler-47a687fd](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47270309764/artifacts/15810128052), ID `15810128052`, tamaño 7,735 bytes, retención hasta 2027-03-04.
- SHA-256 del ZIP verificado localmente y coincidente con el digest de GitHub: `507a3f202f9d619b43a8537023b4f04f9cb1420a5ee946acfb03c31f1aefa79c`.
- Contenido: `hosted-benchmark-environment.txt` (3,776 bytes) y `scheduler-benchmark-hosted-raw.txt` (80,500 bytes); el test de integridad ZIP no reportó errores.
- Auditoría de datos: exactamente 90 líneas `scheduler sample`, 9 líneas `scheduler summary`, nueve configuraciones esperadas (1/2/4 workers × low/medium/high = 32/128/512 tasks), diez muestras por configuración. Todas las sumas de selección por fuente y distribución por worker igualan el total de tareas de cada muestra; no se detectaron discrepancias.
- Los nueve resúmenes incluyen mediana de submit/dispatch/end-to-end, ns por tarea, throughput, CPU ticks, RSS máximo observado, máximo end-to-end y dispersión. Diez muestras no permiten presentar el máximo como p99.
- Este benchmark es diagnóstico de una VM virtualizada compartida; no representa un baseline bare-metal ni una garantía de rendimiento.

### Resumen de métricas del benchmark #44

| Workers | Carga | Tareas | Mediana end-to-end | Mediana ns/tarea | Mediana tareas/s | RSS máximo KiB |
|---:|---|---:|---:|---:|---:|---:|
| 1 | low | 32 | 362,431 ns | 11,325 | 88,292.67 | 2,796 |
| 1 | medium | 128 | 1,332,493 ns | 10,410 | 96,060.54 | 3,184 |
| 1 | high | 512 | 3,842,884 ns | 7,505 | 133,233.27 | 4,252 |
| 2 | low | 32 | 296,669 ns | 9,270 | 107,864.32 | 4,252 |
| 2 | medium | 128 | 1,613,316 ns | 12,604 | 79,339.70 | 4,252 |
| 2 | high | 512 | 6,147,487 ns | 12,006 | 83,286.06 | 4,252 |
| 4 | low | 32 | 294,923 ns | 9,216 | 108,502.90 | 4,252 |
| 4 | medium | 128 | 1,583,390 ns | 12,370 | 80,839.21 | 4,252 |
| 4 | high | 512 | 5,744,176 ns | 11,219 | 89,133.76 | 4,328 |

La diferencia de throughput entre configuraciones se conserva como resultado medido, no se interpreta como una mejora lineal al aumentar workers. Debe compararse considerando la carga y la variabilidad registrada.

### Validación posterior a esta actualización documental

La edición de este archivo genera un nuevo HEAD. Por tanto, los resultados #1026, #1027 y #44 son evidencia válida del candidato `47a687fd`, pero no sustituyen la validación final del commit documental. Se requiere que CI push, CI pull_request y benchmark GitHub-hosted terminen aprobados sobre el mismo nuevo SHA y que se audite el artifact de ese SHA antes de cerrar F5.4.
