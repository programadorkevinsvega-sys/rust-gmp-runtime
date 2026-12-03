# Plan de auditoría y cierre del desacoplamiento — Phase 0

- Estado: auditoría actualizada con etapas 1–4 cerradas e integradas en main.
- Autoridad: `main`, `PHASES.md`, `STATUS.md`, ADR vigentes y reglas del agente.
- Propósito: registrar criterios verificables para revisar las fronteras sin
  adelantar implementación ni sustituir el roadmap funcional.
- Restricción: este documento no autoriza iniciar la etapa 5 ni implementar F5/F6.

## 1. Estado confirmado en main

| Etapa | Frontera | Estado |
|---|---|---|
| 1 | Context ↔ Routine | Cerrada e integrada mediante PR #11 |
| 2 | Processor ↔ Scheduler / Machine routing | Cerrada e integrada mediante PR #17 |
| 3 | Machine ↔ Processor | Cerrada e integrada mediante PR #18 |
| 4 | Stack ↔ Platform | Cerrada e integrada mediante PR #23; CI 7/7, incluida cobertura all-features |
| 5 | Runtime ↔ componentes internos | Posterior; no iniciar ni convertir placeholders en implementación |

La etapa 2 conserva en Processor el almacenamiento/invariantes de la cola y
retira de MachineManager la selección de destino. La etapa 3 separa el lifecycle
de threads de Machine de la capacidad/colas de Processor y mantiene en Runtime
la composición M-P establecida por F4. Las etapas 1–3 no deben reabrirse por
cambios documentales de este plan; solo evidencia nueva de regresión justificaría
una revisión.

## 2. Criterios transversales de cierre

Una frontera solo puede declararse cerrada cuando se demuestre todo lo siguiente:

1. Inventario de dependencias directas e indirectas: imports, reexports, aliases,
   rutas `super::`, tipos compartidos, callbacks, campos, firmas y acceso a estado.
2. Ownership de recursos, invariantes y transiciones en el componente responsable.
3. Dirección de dependencia explícita, estrecha y sin ciclos ni dependencias
   inversas.
4. Pruebas de comportamiento preservado y guards arquitectónicos con fixtures
   negativos y positivos representativos.
5. Validación automatizada en CI: format, documentación, Clippy, tests,
   patrones prohibidos y guards arquitectónicos.
6. Auditoría del diff completo que descarte funcionalidades fuera de alcance.
7. Registro de commit/SHA, resultados reales, excepciones justificadas y deuda.

Una búsqueda textual o un CI verde aislado no demuestra por sí solo una frontera.
Si algún criterio no puede demostrarse, el estado permanece abierto.

## 3. Etapas cerradas: evidencia que debe preservarse

### Etapa 1 — Context ↔ Routine

PR #11 es la integración de referencia. Preservar la separación del mecanismo
de contexto frente a identidad, lifecycle, ownership y permisos de Routine.
No reintroducir tipos de Routine en Context ni mover el lifecycle fuera de Routine.

### Etapa 2 — Processor ↔ Scheduler / Machine routing

PR #17 y ADR 008 son la autoridad vigente. Processor conserva LocalQueue,
índice, admisión Runnable y operaciones mecánicas. Machine transporta a un
MachineId explícito y no selecciona destinos. Scheduler será dueño de política
cuando se implemente, no en esta etapa documental.

### Etapa 3 — Machine ↔ Processor

PR #18 y ADR 009 son la autoridad vigente. Machine administra threads, workers,
comandos, estado, dispatch dirigido y join. Processor administra capacidad,
binding y cola local. Runtime conserva la composición M-P actual sin convertirse
en Scheduler ni cambiar la topología aceptada por F4.

## 4. Etapa 4 — Stack ↔ Platform (cerrada)

La etapa 4 quedó implementada mediante PR #23.

- FFI y syscalls de memoria virtual (`sysconf`, `mmap`, `mprotect`,
  `munmap`, `madvise`) están aisladas en Platform.
- Las lecturas procfs de límite VMA, mapas del proceso y métricas `statm`
  pasan por `src/platform/procfs.rs`.
- Los allocators fijo, Go-inspired y block-experimental consumen la fachada
  Platform; Stack conserva layout, tamaño usable, guardias, admisión,
  contabilidad, ownership RAII y lifecycle.
- Platform no importa Stack. El guard arquitectónico verifica ambas direcciones
  y bloquea FFI/syscalls/procfs directos dentro del código productivo de Stack.
- No se modificó la política de asignación, la estrategia de reservas, ni la
  semántica de ejecución. No se añadió soporte fuera de Linux x86_64.
- CI PR #23, run #407: 7/7 jobs aprobados, incluidos formato, documentación,
  Clippy, pruebas, guards y Clippy/tests de biblioteca con todas las features.

Evidencia detallada: [informe de etapa 4](./phases/decoupling-stage-4-report.md).
La etapa 5 sigue separada y no se inicia por el cierre de esta frontera.

## 5. Etapa 5 — Runtime ↔ componentes (posterior)

No iniciar como parte de este plan. Runtime conserva composición y topología M-P;
cada componente conserva recursos, invariantes, políticas y lifecycle local.
No habilitar dependencias de componentes hacia Runtime ni abrir módulos privados
para facilitar composición. Cualquier trabajo futuro requiere alcance y
autorización separados, además de evidencia de necesidad.

## 6. Límites funcionales F5/F6

Este plan no cambia `PHASES.md`, `STATUS.md`, ni el alcance de F5/F6.

- F5: planificación one-shot de G runnable hasta finalización y parking de
  workers M ociosos, según ADR 010 y `docs/scheduler.md`.
- F6: yield/cesión de G, Waiting, suspensión/reanudación, wake-up de G,
  bloqueo cooperativo y preemption.
- Routine (G) conserva autoridad sobre identidad, estado, contexto, stack,
  lifecycle, finalización y exclusión de ejecución.
- Scheduler posee política de planificación y selección.
- Processor administra colas y binding mecánico; las colas no adquieren
  ownership de Routine ni permiso de ejecución.
- Machine administra el thread nativo; Runtime conserva composición y topología
  M-P. No introducir dependencias inversas.

## 7. Protocolo para una frontera autorizada

1. Confirmar autorización explícita y estado de la frontera en `STATUS.md`.
2. Publicar inventario de dependencias y ownership antes de modificar código.
3. Clasificar hallazgos como bloqueantes, deuda futura o no-problemas justificados.
4. Cambiar únicamente la frontera autorizada y añadir pruebas/guards.
5. Ejecutar validaciones localmente como diagnóstico y exigir los jobs de CI
   para la aceptación; no sustituir CI por declaraciones manuales.
6. Revisar diff, referencias cruzadas, ADR y documentos afectados.
7. Registrar SHA y evidencia real; no marcar la etapa siguiente como iniciada
   ni cerrada automáticamente.

**Criterio rector:** demostrar primero quién posee cada recurso, política e
invariante; después modificar únicamente el contrato autorizado.
