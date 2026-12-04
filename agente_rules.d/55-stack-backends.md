# Reglas obligatorias: independencia de stack backends

Estas reglas son transversales a todas las fases. Se aplican a código,
documentación, tests, benchmarks, refactors y futuras optimizaciones.

- **R-551 — Propiedad nativa:** cada backend es propietario de asignación,
  layout, protección, accounting, sincronización, reutilización y reclamación
  de sus stacks. El lease conserva ownership y siempre vuelve por su backend.
- **R-552 — Scheduler sin memoria:** Scheduler planifica, selecciona y
  distribuye trabajo. No asigna, reserva, cachea, recicla, contabiliza ni
  libera stacks; tampoco inspecciona tipos o estructuras internas de allocators.
- **R-553 — Machine sin memoria:** Machine administra workers y ejecución,
  nunca allocators ni ciclo de vida de memoria de stacks.
- **R-554 — Processor sin memoria:** Processor coordina colas y ejecución,
  nunca asignación, cache, reciclaje, accounting o liberación de stacks.
- **R-555 — Routine ownership:** Routine conserva el lease durante su ciclo de
  vida. Context setup consume solo límites validados; no absorbe política de
  memoria.
- **R-556 — Fixed Stack intacto:** conservar asignaciones individuales,
  mappings, guard pages, VMA admission/preflight, accounting y release.
- **R-557 — Go-inspired intacto:** conservar spans, slots, pools, caches
  locales propias, accounting, sincronización y release. No forzar al motor a
  depender del Scheduler para cachear o liberar.
- **R-558 — Contrato mínimo:** la interfaz compartida solo permite solicitar
  stack, consultar límites necesarios y conservar/devolver el lease nativo.
  No compartir implementaciones, políticas, caches o algoritmos.
- **R-559 — Cache y migración:** las caches locales pertenecen al backend y se
  seleccionan por hilo nativo. El adaptador usa allocate_cached() y
  release_to_cache(); un lease migrado vuelve a la cache del hilo que lo libera.
  No imponer afinidad ni restringir work stealing. Si la ruta local falla, usar
  el Drop/pool global nativo.
- **R-560 — Hot paths:** no añadir locks, allocations, cache lookups,
  sincronización ni backend dispatch a context-switch/dispatch hot paths sin
  evidencia de necesidad y beneficio obtenida con benchmarks reproducibles.
- **R-561 — Compatibilidad:** preservar APIs, ownership, lifecycle y garantías
  F3/F4. Un tercer backend debe integrarse sin modificar Scheduler, Machine,
  Processor ni los motores existentes.
- **R-562 — Rendimiento:** mantener benchmarks originales de cada motor.
  Comparar con las mismas cargas, tamaños de stack, workers, operaciones,
  warmups, repeticiones y máquina; conservar raw samples, throughput y
  distribuciones de latencia. Resolver regresiones antes de aceptación.

Si una implementación viola una regla, detener el cambio y corregir el diseño
antes de añadir más funcionalidad. Una justificación de rendimiento no autoriza
a saltarse ownership, seguridad o límites de responsabilidad.
