# Estado del proyecto

**Estado funcional:** F1-F4.3 cerradas e integradas en main. F4.3 se integró
mediante [PR #9](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/9).

**Desacoplamiento:** etapa 1 cerrada mediante
[PR #11](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/11).
Etapa 2 cerrada mediante
[PR #17](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/17),
merge commit 5a7c69aa5a79a23d87eab902d8c32e50585a113c. Etapa 3 —Machine ↔
Processor— cerrada e integrada mediante
[PR #18](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/18),
merge commit 5e422823a3a45cafacbb9ad39ebc0f442cb14cfd. CI post-merge sobre ese
commit: [run #311, 6/6](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47071349474). Etapa 4 — Stack ↔ Platform — cerrada mediante PR #23, merge commit 0849aaf7066713a91898aed4bd5d3c18410efd7e. CI post-merge run #417: 7/7 jobs, incluida cobertura all-features.

## Fase funcional actual

- **F1-F4.3:** cerradas e integradas en main. F4.1 aporta Processor pool,
  colas locales y binding exclusivo; F4.2 añade worker por P, registro M en TLS,
  rollback de startup y shutdown/join; F4.3 integra dispatch one-shot de G,
  context switching y resultado observable mediante join.
- **F5 — Scheduler G-M-P:** F5.1 y F5.2 implementadas en la rama del PR #28,
  aún no integradas en main. F5.2 incluye admisión acotada, selección rotativa,
  stealing, claim exclusivo, dispatch one-shot, pump finito y shutdown coordinado.
  F5.3 (parking/unparking coordinado y métricas iniciales) y F5.4 (aceptación y
  benchmark reproducible) siguen pendientes.

## Etapas de desacoplamiento

- **Etapa 1 — Context ↔ Routine:** cerrada e integrada en main (PR #11).
- **Etapa 2 — Processor ↔ Scheduler / Machine routing:** cerrada e integrada
  (PR #17). Processor admite publicación sincronizada desde otros threads;
  binding conserva consumo ligado al owner y MachineManager usa MachineId
  explícito sin política de selección.
- **Etapa 3 — Machine ↔ Processor:** cerrada e integrada (PR #18). MachineManager
  administra threads/transporte sin importar Processor; Runtime conserva
  composición M-P. CI post-merge: run #311, 6/6.
- **Contrato Routine ↔ Scheduler / límites F5-F6:** documentado en ADR 010,
  PHASES.md y docs/scheduler.md. La implementación F5.2 está en revisión en
  [PR #28](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/28);
  no se declara integrada hasta confirmar el merge.

## Estado de implementación

- En Linux x86_64, cada worker ejecuta una G una sola vez en stack alternativo,
  retorna al stack del worker y entrega resultado/panic por join handle.
- MachineManager transporta a MachineId explícito y no selecciona destino.
  Scheduler F5.2 aporta selección acotada, dispatch y balanceo mediante stealing
  en PR #28; todavía no hay scheduler autónomo, yield/reanudación ni runtime M:N
  funcional completo.
- Context switching específico de Linux x86_64/System V AMD64; no se declara
  soporte para otras plataformas.
- Los archivos Rust de scaffold con comentarios no implementan funcionalidades.
  No hay dependencias externas.

## Verificación de etapa 3

CI post-merge sobre 5e422823a3a45cafacbb9ad39ebc0f442cb14cfd: run #311, 6/6:
Tests, Formatting, Documentation, Architectural boundaries, Clippy y Forbidden
patterns. Evidencia: [workflow run #311](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47071349474).

## Verificación de etapa 4

PR #23 integrado en main mediante merge commit
0849aaf7066713a91898aed4bd5d3c18410efd7e. CI post-merge run #417, 7/7:
Formatting, Documentation, Clippy, Tests, Architectural boundaries, Forbidden
patterns y Stack feature coverage (Clippy y pruebas con todas las features).
Evidencia: [workflow run #417](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47109281748).

## Documentos de referencia

- [SPEC.md](./SPEC.md): especificación técnica.
- [PHASES.md](./PHASES.md): roadmap y criterios por fase.
- [Informe de F1](./docs/phases/phase-1-report.md).
- [Informe de etapa 2](./docs/phases/decoupling-stage-2-report.md).
- [Informe de etapa 3](./docs/phases/decoupling-stage-3-report.md).
- [Informe de etapa 4](./docs/phases/decoupling-stage-4-report.md).
- [ADR 004](./docs/decisions/004-scheduler-design.md).
- [ADR 008](./docs/decisions/008-processor-scheduler-boundary.md).
- [ADR 009](./docs/decisions/009-machine-processor-boundary.md).
- [ADR 010](./docs/decisions/010-routine-scheduler-boundary.md).
- [Metodología de benchmarks](./docs/benchmarks/methodology.md).
