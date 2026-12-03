# Estado del proyecto

**Estado funcional:** F1-F4.3 cerradas e integradas en `main`. F4.3 —ciclo mínimo de ejecución— se integró mediante el [PR #9](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/9).

**Estado del desacoplamiento:** etapa 1 cerrada e integrada mediante el [PR #11](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/11). Etapa 2 cerrada e integrada mediante el [PR #17](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/17), merge commit `5a7c69aa5a79a23d87eab902d8c32e50585a113c`. La etapa 3 —Machine ↔ Processor— tiene implementación y validación técnica completas en la rama `stage-3/machine-processor-boundary`, mediante el [PR #18](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/18). El PR permanece abierto, en borrador y sin fusionar; el cierre administrativo requiere aprobación humana explícita. La evidencia vigente corresponde al HEAD `b8070c8d894bad097eab61aeafea11d43677644c`, con CI push #287 y pull_request #288, ambos 6/6. Ver plan, informe y ADR 009. La fase funcional F5 sigue bloqueada hasta completar y aprobar las etapas de desacoplamiento. El informe técnico de etapa 3 registra alcance, seguridad, limitaciones y evidencia CI; el PR permanece sin fusionar hasta aprobación humana. Ver [plan de etapa 3](./docs/phases/decoupling-stage-3-plan.md) y [ADR 009](./docs/decisions/009-machine-processor-boundary.md). La fase funcional F5 sigue bloqueada hasta completar las etapas de desacoplamiento requeridas.

## Fase funcional actual

- **F1-F4.3:** cerradas e integradas en `main`. F4.1 aporta Processor pool, colas locales y binding exclusivo; F4.2 añade un worker por P, registro M en TLS, rollback de startup y shutdown/join; F4.3 integra dispatch one-shot de G, context switching y un resultado observable mediante join.
- La F4.3 incluye pruebas de concurrencia acotada, panic, rechazo posterior a shutdown y drenaje de trabajos aceptados. La estabilización valida 128/1k/10k G con 1/2/4 M y conserva una línea base de 30 muestras y costes por componente en [el informe F4.3](./docs/benchmarks/results/2026-11-14-f4-3-stabilization-a32c69a.md).
- **F5 — Scheduler G-M-P:** no iniciada. Su implementación depende del cierre de las etapas de desacoplamiento previas.

## Etapas de desacoplamiento

- **Etapa 1 — Context ↔ Routine:** cerrada e integrada en `main`; [PR #11](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/11).
- **Etapa 2 — Processor ↔ Scheduler / Machine routing:** cerrada e integrada en `main` mediante [PR #17](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/17). El Processor admite publicación sincronizada desde otros threads, el binding conserva el consumo ligado al propietario y MachineManager transporta trabajo a un MachineId explícito sin política de selección. No se implementa Scheduler.
- **Etapa 3 — Machine ↔ Processor:** autorizada e iniciada en `stage-3/machine-processor-boundary`; auditoría y planificación en curso. El plan y ADR 009 definen la capa de composición que preserva la asociación M-P de F4 mientras separa los managers.

## Estado de implementación

- En Linux x86_64, cada worker ejecuta una G una sola vez en su stack alternativo, retorna al stack del worker y entrega resultado o panic por un join handle. El permiso de G se adquiere antes de publicar M como `Running`.
- `MachineManager` transporta cada rutina a un `MachineId` explícito y no selecciona el destino; la política de distribución pertenece al caller. El número de threads sigue limitado por los M creados. No existe aún yield/reanudación, scheduler general, balanceo ni runtime M:N funcional.
- La implementación de cambio de contexto es específica de Linux x86_64/System V AMD64. No se declara soporte para otras plataformas.
- El repositorio conserva 76 archivos `.rs` de scaffold que contienen solo comentarios de módulo, para mantener el árbol planificado. No están declarados/compilados como módulos ni implementan las funcionalidades que nombran. No hay archivos vacíos de cero bytes ni directorios vacíos.
- No hay dependencias externas.

## Verificación más reciente

- La etapa 2 se integró tras CI 6/6 verde en push (run #243) y pull_request (run #244) sobre el HEAD `8afc9d6ffd6cc6b461f2d80a0e9d542d4ff2c5ba`: Tests, Formatting, Documentation, Architectural boundaries, Clippy y Forbidden patterns.
- Las pruebas concurrentes ejecutan exactamente una vez 128, 1.000 y 10.000 G con 1, 2 y 4 M; cada entrada observa `Running`, y después del join cada G es terminal y cada P queda desasociado.
- `cargo bench --bench context_switching`: línea base F3.3 con diez muestras Linux x86_64; mediana `run_once` de 1.210 ns por rutina. Incluye trampoline, `catch_unwind`, lifecycle y primer toque del stack; no es una medición de scheduler ni de un cambio aislado. Datos y entorno en [la línea base F3.3](./docs/benchmarks/results/2026-11-14-f3-3-2978272.md).
- `cargo bench --bench machine_dispatch`: línea base histórica de diez muestras Linux x86_64; throughput mediano de 194.715, 184.537 y 124.379 rutinas/s con 1, 2 y 4 workers, respectivamente. La carga corta no demuestra escalabilidad; entorno y resultados brutos en [línea base F4.3](./docs/benchmarks/results/2026-11-14-f4-3-bcb3a89.md).
- `RUSTUP_TOOLCHAIN=1.85.0 cargo bench --bench machine_dispatch_stabilized`: línea base histórica de 30 muestras, warm-up y orden rotativo. Mediana end-to-end no-op para 1/2/4 M: 675.917/559.990/811.167 ns por batch de 128 G. El microbenchmark aislado `run_once` midió 183.293 µs por batch de 128; resultado completo y salida bruta en [el informe de estabilización](./docs/benchmarks/results/2026-11-14-f4-3-stabilization-a32c69a.md). Estos valores no son una comparación de rendimiento de la etapa 2.
- El límite de 200 líneas aplica a archivos de código, no a Markdown. El verificador reportó cero archivos `.rs`/`.sh` por encima del límite y cero archivos/directorios vacíos en la verificación histórica correspondiente.

## Documentos de referencia

- [SPEC.md](./SPEC.md): especificación técnica.
- [PHASES.md](./PHASES.md): roadmap y criterios por fase.
- [Informe de F1](./docs/phases/phase-1-report.md): decisiones, verificaciones y limitaciones de la fase.
- [Informe de etapa 2](./docs/phases/decoupling-stage-2-report.md): alcance, arquitectura y evidencia del desacoplamiento Processor/Machine.
- [ADR 008](./docs/decisions/008-processor-scheduler-boundary.md): frontera Processor, Scheduler y Machine.
- [Metodología de benchmarks](./docs/benchmarks/methodology.md): procedimientos y límites de interpretación.
