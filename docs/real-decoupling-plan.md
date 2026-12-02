# Plan de desacoplamiento real — Phase 0

- Estado: plan de trabajo propuesto; este documento no cierra ninguna frontera.
- Alcance: completar separaciones arquitectónicas mediante cambios mínimos en código y pruebas.
- Regla de avance: auditar, corregir, validar y aceptar cada frontera antes de comenzar la siguiente.
- Restricción: no implementar funcionalidades de runtime pertenecientes a fases posteriores.

## 1. Definición de terminado

Una frontera solo se considera cerrada cuando:
1. Se auditan dependencias directas e indirectas relevantes: imports, reexports, aliases, rutas `super::`, tipos compartidos, callbacks y acceso a estado.
2. El ownership de recursos, invariantes y transiciones reside en el componente responsable.
3. Ningún componente ejecuta políticas o mecanismos asignados a otro.
4. Las dependencias permitidas usan contratos explícitos y estrechos.
5. Existen pruebas de comportamiento preservado y checks que detectan regresiones de la frontera.
6. `./scripts/check.sh`, tests, Clippy y documentación pasan en el commit candidato.
7. La revisión del diff confirma que no se añadieron funcionalidades fuera de alcance.
8. El cierre registra evidencia, excepciones justificadas y deuda restante.

Si un criterio no puede demostrarse, la frontera permanece **abierta**. ADR, documentación o CI verde por sí solos no prueban desacoplamiento real.

## 2. Secuencia obligatoria

| Orden | Frontera | Estado inicial conocido | Resultado requerido |
|---|---|---|---|
| 1 | Context ↔ Routine | Separación parcial; requiere auditoría integral | Contexto/mecanismo aislados del lifecycle y ownership de Routine |
| 2 | Processor ↔ Scheduler | Processor conserva la cola; despacho/política aún aparece en Machine | Processor ofrece mecanismos locales; Scheduler será dueño de política cuando se implemente |
| 3 | Machine ↔ Processor | Separación de ownership/interfaz parece estable; requiere auditoría integral | Machine administra workers; Processor administra capacidad, binding y colas |
| 4 | Stack ↔ Platform | Frontera documentada, pero operaciones de OS siguen dentro de Stack | Stack consume contratos Platform; FFI y detalles OS residen en Platform |
| 5 | Runtime ↔ componentes | Frontera documentada; Runtime no está integrado como módulo operativo | Runtime compone mediante interfaces públicas sin absorber ownership/políticas |

No se inicia una fila posterior hasta que la anterior tenga evidencia de cierre y aceptación explícita.

## 3. Etapa 1 — Context ↔ Routine

**Auditoría**
- Inspeccionar el diff completo y módulos relacionados con Context, Routine, Stack y permisos.
- Trazar quién crea, conserva, consume y destruye contexto de máquina, stack pointer inicial, stack y permiso de ejecución.
- Verificar que Context no conoce Routine, RoutineError ni el lifecycle de Routine.
- Verificar que Routine no depende de detalles privados/ABI del backend más allá del contrato necesario.
- Revisar ejecución única, consumo de entry/closures, rutas de error y transiciones ante éxito o fallo.
- Buscar dependencias indirectas: imports agrupados, aliases, reexports, `super::`, tipos anidados, campos y firmas.

**Cambios permitidos:** solo correcciones de ownership, contratos o dependencias detectadas en esta frontera. Preservar `Routine::run_once` y el comportamiento observable salvo defecto demostrado.

**Aceptación**
- Context compila y se prueba sin importar ni nombrar tipos de Routine.
- Lifecycle y propiedad de stack/permisos permanecen en Routine según contrato.
- Tests cubren creación, transferencia/consumo de contexto, ejecución única y errores.
- El check detecta dependencias prohibidas representativas y no depende solo de búsquedas textuales frágiles.

## 4. Etapa 2 — Processor ↔ Scheduler

**Auditoría**
- Inventariar enqueue/dequeue, selección, claim/start, dispatch y coordinación de colas.
- Revisar especialmente `src/machine/worker/execution.rs`, `dispatch.rs` y la selección de workers de `MachineManager`.
- Separar almacenamiento/invariantes de Processor (cola local, binding, capacidad, duplicados, admisión) de política de planificación.
- Identificar responsabilidades de dispatch alojadas en Machine y definir el contrato mínimo que Scheduler necesitará.

**Cambios permitidos:** corregir acoplamientos y delimitar interfaces. Mover responsabilidades solo si están implementadas en el componente equivocado y sin introducir un Scheduler funcional antes de la fase autorizada. Registrar deuda que deba esperar.

**Fuera de alcance:** Scheduler real, selección G/P nueva, colas globales/injection, work stealing, balanceo, fairness, prioridades, workers/loops, timers, parking/wakeup, suspensión/reanudación y cambios de comportamiento de ejecución.

**Aceptación**
- Processor no importa ni consulta Scheduler.
- Processor conserva almacenamiento e invariantes locales; no decide política global.
- Machine no se presenta como propietario de política que corresponda a Scheduler; dispatch temporal restante está identificado y justificado.
- Tests preservan invariantes de cola y admisión existentes.

## 5. Etapa 3 — Machine ↔ Processor

**Auditoría**
- Revisar imports, tipos, firmas, campos y llamadas en ambas direcciones.
- Confirmar que Machine consume interfaces públicas de Processor y Processor no conoce Machine, MachineManager ni identificadores propios de Machine.
- Verificar que tipos compartidos neutrales no escondan dependencia semántica.
- Trazar ownership de worker/thread, binding, capacidad y almacenamiento de cola.

**Cambios permitidos:** contratos, tipos neutrales o ubicación de responsabilidades necesarios para mantener dirección de dependencia y ownership. No cambiar el modelo de ejecución.

**Aceptación**
- Processor compila y se prueba sin dependencia de Machine.
- Machine usa solo contratos públicos requeridos.
- No hay ownership duplicado ni acceso de Machine a estructuras privadas de Processor.
- Tests cubren binding, capacidad y lifecycle del worker sin alterar semántica.

## 6. Etapa 4 — Stack ↔ Platform

**Auditoría**
- Localizar FFI/syscalls y constantes dependientes del OS dentro de Stack.
- Revisar `src/stack/protection.rs`: `mmap`, `mprotect`, `munmap`, `sysconf`.
- Localizar lecturas procfs y otras observaciones del OS en diagnósticos de Stack.
- Inspeccionar `src/platform/` y definir contratos por operación, errores y garantías.
- Revisar plataformas soportadas y configuraciones condicionales.

**Cambios permitidos:** extraer mecanismos OS a implementaciones Platform detrás de una fachada; hacer que Stack dependa de contratos neutrales. Stack conserva layout, admisión, ownership RAII, contabilidad y lifecycle de Stack.

**Aceptación**
- Stack no contiene FFI/syscalls ni accede directamente a procfs.
- Stack no importa backends concretos de Platform.
- Platform contiene la implementación dependiente del OS y expone contratos mínimos suficientes.
- Tests cubren reserva, protección, liberación y errores; pruebas OS están condicionadas correctamente.
- Plataformas soportadas compilan o sus limitaciones quedan documentadas con precisión.

## 7. Etapa 5 — Runtime ↔ componentes internos

**Auditoría**
- Confirmar estado real de `src/runtime/` y sus declaraciones/reexports en `src/lib.rs`.
- Inventariar interfaces públicas existentes de Routine, Scheduler, Machine, Processor, Stack, Context y Platform.
- Identificar dependencias de componentes hacia Runtime, builder, handles o estado global.
- Verificar privacidad de submódulos; no abrir módulos internos para facilitar composición.

**Cambios permitidos:** integrar Runtime solo cuando interfaces requeridas estén cerradas y exista necesidad concreta. Runtime coordina configuración/lifecycle global; cada componente conserva recursos, invariantes, políticas y cierre local.

**Fuera de alcance:** spawn, Scheduler funcional, ejecución G-M-P, drenaje/shutdown operativo, workers o API especulativa como parte de esta auditoría. Si la integración excede Phase 0, tratarla como etapa de implementación separada.

**Aceptación**
- Runtime depende solo de interfaces públicas.
- Ningún componente depende de Runtime ni de su estado global.
- Runtime no accede a módulos privados ni manipula directamente colas, stacks, contextos o workers.
- Privacidad del lenguaje y pruebas de compilación verifican límites.
- El estado se describe con precisión: diseñado, integrado parcialmente u operativo.

## 8. Verificación transversal

Los checks actuales son útiles, pero una búsqueda textual no demuestra ausencia total de dependencias. Para cada frontera:
- Preferir verificaciones estructurales/AST o pruebas de compilación cuando sean viables.
- Añadir fixtures negativos: una dependencia prohibida debe hacer fallar el check.
- Añadir fixtures positivos para imports válidos, comentarios y nombres que no deben producir falsos positivos.
- Cubrir aliases, reexports, imports multilínea, `crate::`, `super::` y rutas equivalentes.
- Mantener checks deterministas y ejecutables mediante `./scripts/check.sh`.
- No excluir silenciosamente módulos productivos para hacer pasar el check.

Justificar la herramienta por su cobertura real; no afirmar que analiza sintaxis que no reconoce.

## 9. Protocolo por frontera

Cada frontera tendrá su propio PR de implementación/corrección, separado de este PR de planificación:
1. Publicar inventario de dependencias y ownership antes del cambio.
2. Clasificar hallazgos como bloqueantes, deuda futura o no-problemas justificados.
3. Implementar únicamente correcciones de la frontera actual.
4. Añadir pruebas de comportamiento y arquitectura.
5. Ejecutar y registrar comandos y resultados reales.
6. Auditar diff completo y dependencias adyacentes.
7. Actualizar este plan con evidencia y SHA auditado.
8. Solicitar aceptación explícita antes de abrir la siguiente frontera.

No cerrar un PR ni marcar etapa como completada solo porque documentación, comentarios o CI estén verdes.

## 10. Deuda inicial registrada

- **Processor/Scheduler:** despacho observado en Machine y selección round-robin de workers requieren resolución o clasificación explícita en etapa 2.
- **Stack/Platform:** FFI de protección de memoria y lecturas procfs dentro de Stack son extracción real pendiente de etapa 4.
- **Runtime:** `src/runtime/` no está integrado como módulo operativo; ADR/documentación y placeholders no equivalen a desacoplamiento implementado.
- **Checks:** scripts actuales usan análisis textual; evaluar falsos negativos/positivos antes de considerarlos enforcement suficiente.
- **Context/Routine y Machine/Processor:** separación parcial/parece estable, pero no hay cierre hasta auditoría integral y evidencia.

## 11. No objetivos globales

Este plan no autoriza Scheduler, workers, loops, ejecución G-M-P, suspensión/reanudación, timers, I/O, networking, work stealing, balanceo, fairness, prioridades, parking/wakeup ni otras funcionalidades de runtime. Tampoco autoriza cambios de rendimiento o comportamiento no imprescindibles para corregir una frontera demostrada.

**Criterio rector:** primero demostrar quién posee cada recurso, política e invariante; después mover o estrechar el contrato.