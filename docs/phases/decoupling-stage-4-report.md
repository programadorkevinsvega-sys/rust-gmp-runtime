# Informe de desacoplamiento — Etapa 4: Stack ↔ Platform

- Estado: cerrada e integrada en main mediante PR #23.
- Merge commit: `0849aaf7066713a91898aed4bd5d3c18410efd7e`.
- Fecha: 2026-12-03.
- Frontera: Stack → Platform, sin dependencia inversa.
- Plataforma soportada: Linux x86_64.

## Objetivo

Separar la política de gestión de stacks de los mecanismos dependientes del
sistema operativo, sin cambiar la estrategia de reserva, protección,
liberación, admisión VMA, contabilidad ni ciclo de vida.

## Cambios

- `src/platform/memory.rs`: fachada interna neutral para consulta de página,
  reserva, protección, liberación y descarte de páginas.
- `src/platform/memory/linux.rs`: declaraciones ABI y syscalls Linux
  (`sysconf`, `mmap`, `mprotect`, `munmap`, `madvise`).
- `src/platform/procfs.rs`: acceso a `/proc/sys/vm/max_map_count`,
  `/proc/self/maps` y `/proc/self/statm`.
- `src/stack/protection/dispatch.rs`: traducción de errores Platform a los
  errores del allocator.
- `src/stack/vma.rs` y `process_metrics.rs`: consumen observaciones por
  Platform; Stack conserva la validación y la política de admisión.
- Los caminos fixed, Go-inspired y block-experimental utilizan la fachada
  Platform; no quedan llamadas FFI de memoria dentro de Stack.
- `scripts/check-stack-platform-boundary.py` y
  `scripts/check-architecture-boundaries.sh`: guard con fixtures positivos y
  negativos ejecutado por el CI de arquitectura.
- CI amplía la cobertura con `cargo clippy --lib --all-features` y
  `cargo test --lib --all-features` para compilar y probar los allocators
  feature-gated.

## Ownership preservado

**Stack** conserva tamaño usable, alineación y layout, guard pages, límites,
admisión VMA, métricas del allocator, contabilidad, ownership RAII y lifecycle.

**Platform** conserva los mecanismos OS y los detalles ABI. No conoce tipos,
errores ni políticas de Stack.

No se habilitaron otros backends ni se cambió el comportamiento funcional.

## Validación CI

PR #23, workflow run #407:

- Formatting: aprobado.
- Documentation: aprobado.
- Clippy: aprobado.
- Tests: aprobado.
- Architectural boundaries: aprobado.
- Forbidden patterns: aprobado.
- Stack feature coverage (Clippy + tests con all-features): aprobado.

**Resultado PR: 7/7 jobs aprobados.**

CI post-merge sobre `0849aaf7066713a91898aed4bd5d3c18410efd7e`, run #417:
[workflow run #417](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/47109281748).
**Resultado post-merge: 7/7 jobs aprobados.**

## Límites y pendientes

- La compatibilidad sigue limitada a Linux x86_64.
- No se implementó F5 ni F6.
- No se inició la etapa 5 Runtime ↔ componentes.
- No se cambió la política del allocator ni la topología M-P.

## Criterio de salida

La etapa 4 cumple la dirección Stack → Platform, elimina FFI/syscalls y acceso
procfs directos del código productivo de Stack, conserva ownership y políticas,
y queda protegida por guards y pruebas CI.
