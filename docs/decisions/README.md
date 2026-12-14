# Registro de decisiones arquitectónicas

Los ADR son registros históricos: no se renombran ni reescriben para corregir numeración histórica porque pueden existir enlaces desde código, PRs y documentación. La identidad estable de cada decisión es su **ruta de archivo**, no el número del título.

## Registro actual

| Archivo | Tema |
|---|---|
| [001-context-routine-boundary](./001-context-routine-boundary.md) | Frontera de contexto y Routine |
| [001-gmp-model](./001-gmp-model.md) | Modelo GMP |
| [002-stack-strategy](./002-stack-strategy.md) | Estrategia de stacks |
| [003-context-switching](./003-context-switching.md) | Cambio de contexto |
| [004-scheduler-design](./004-scheduler-design.md) | Diseño del scheduler |
| [005-benchmark-diagnostics](./005-benchmark-diagnostics.md) | Diagnóstico de benchmarks |
| [005-memory-management](./005-memory-management.md) | Gestión de memoria |
| [006-platform-abstraction](./006-platform-abstraction.md) | Abstracción de plataforma |
| [007-routine-context-and-scheduling](./007-routine-context-and-scheduling.md) | Contexto y planificación de Routine |
| [008-processor-scheduler-boundary](./008-processor-scheduler-boundary.md) | Frontera Processor/Scheduler |
| [009-machine-processor-boundary](./009-machine-processor-boundary.md) | Frontera Machine/Processor |
| [010-routine-scheduler-boundary](./010-routine-scheduler-boundary.md) | Frontera Routine/Scheduler |
| [011-stack-backend-ownership](./011-stack-backend-ownership.md) | Ownership de backends de stack y default Go-inspired |
| [011-stack-platform-boundary](./011-stack-platform-boundary.md) | Frontera Stack/Platform |
| [012-vma-guard-page-safety](./012-vma-guard-page-safety.md) | Seguridad de guard pages y presión VMA |\n| [013-resumable-context-switching](./013-resumable-context-switching.md) | Contexto reanudable y suspensión stackful |

## Política de numeración

Los números 001, 005 y 011 tienen colisiones históricas. Se conservan los nombres existentes para no romper referencias ni alterar la historia. Desde este registro, cada nuevo ADR toma el siguiente número libre y su nombre de archivo debe ser único. Las referencias entre ADRs deben usar rutas relativas explícitas, no solo el número.

Antes de implementar una decisión que cambie estructura de datos, algoritmo, ownership, sincronización, API pública o invariante, crear el ADR y enlazarlo desde el PR. Si una decisión se reemplaza, marcar el documento anterior como superseded y crear un nuevo ADR; nunca sobrescribir su decisión histórica.

Reglas obligatorias: [agente_rules.d/60-adr.md](../../agente_rules.d/60-adr.md).
