# F5.4 — Plan de aceptación final del Scheduler

## Estado

F5.4 sigue abierta. El HEAD actual `6e3c0f15dbcfa676e508c90b5f788dd3bafd7abb` ya tiene CI verde en push (#962) y pull request (#963), ambos con 8/8 jobs aprobados. El workflow de benchmark GitHub-hosted (#6) también terminó correctamente sobre el mismo commit y conservó metadatos y salida bruta. La evidencia ya corresponde al HEAD actual; queda la revisión técnica de métricas y el resto de criterios de cierre.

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
| Modelo secuencial | Traza reproducible con semilla fija sobre local, injection, global y stealing; cada operación tiene completion y ejecución contabilizada | Aprobado en suite CI #953 sobre commit anterior; requiere CI verde en HEAD definitivo |
| Ejecución única | Contador por rutina igual a uno; reclamación concurrente de una G no permite doble dispatch | Aprobado en suite CI #953 sobre commit anterior; requiere CI verde en HEAD definitivo |
| Cuatro fuentes | Contadores de selección coinciden con las rutas esperadas; rotación no omite una fuente con trabajo disponible | Regresiones F5.2 y benchmark #953 cubren las cuatro fuentes en escenarios multi-worker; repetir CI/benchmark en HEAD |
| Admisión/overflow | Capacidad acotada; rechazo devuelve WorkItem intacto; cierre rechaza admisión | Regresiones F5.1/F5.2 aprobadas en CI #953; repetir CI en HEAD |
| Stealing | Inspección acotada, movimiento de ownership y ejecución exactamente una vez | Regresiones F5.2 aprobadas en CI #953; repetir CI en HEAD |
| Concurrencia | Productores concurrentes, reclamaciones competidoras y dispatch/shutdown sin pérdidas | Regresiones F5.2/F5.3 aprobadas en CI #953; repetir CI en HEAD |
| Parking/wake-up | Publicación antes/durante espera, wake-up sin pérdida, retorno a idle y shutdown de pump bloqueado | Regresiones F5.3 aprobadas en CI #953; repetir CI en HEAD |
| Ausencia de polling | Worker bloqueado por recepción y pump bloqueado por Condvar; no sleeps/spin/polling | Diseño y verificaciones arquitectónicas aprobadas en CI #953; repetir CI en HEAD |
| Métricas | Profundidad final cero; intentos = completados + fallidos; distribución por fuente/worker coherente | Revisadas estructuralmente en artifact #953; revisar de nuevo artifact del HEAD |
| Fairness | Medición de rotación y declaración explícita de límites; no prometer fairness global estricta | Rotación de fuente y Processor acotada; stealing bounded; no se promete fairness global estricta |
| Rendimiento | Benchmark scheduler, 1/2/4 workers, cargas 32/128/512, warm-up, diez muestras, throughput y latencias | Aprobada la ejecución: benchmark GitHub-hosted #6, 9 configuraciones × 10 muestras en el HEAD actual; análisis comparativo/variabilidad aún pendiente |
| Reproducibilidad | Commit, toolchain, CPU, kernel, runner, comandos y salida bruta persistidos | Artifact #953 contiene Linux x86_64/Rust 1.85.0/CPU/kernel; governor unavailable. Nuevo workflow registra metadatos completos y conserva salida bruta |
| Runner | VM hospedada por GitHub Actions, Linux x86_64, >=4 vCPU disponibles y evidencia de entorno | Aprobado: benchmark #6, Ubuntu 24.04, Linux x86_64, 4 vCPU, cpuset 0-3; metadatos preservados |
| CI | Formatting, forbidden patterns, límites arquitectónicos, Clippy, tests all-features, rustdoc, compilación y ejecución del benchmark | Aprobado en HEAD actual: push #962 y pull_request #963, ambos 8/8 jobs verdes |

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
