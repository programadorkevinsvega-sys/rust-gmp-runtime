# ADR 012: Seguridad de guard pages y presión de VMA

- **Estado:** Aceptado como restricción de diseño; cualquier implementación futura sigue pendiente.
- **Fecha:** 2026-12-04.
- **Ámbito:** Stack memory/allocator, Platform y transiciones de ejecución.
- **Relacionado:** ADR 011 (ownership de backends), `docs/vma-fragmentation.md`.

## Contexto

La medición de fragmentación VMA del commit `170285a943dbc33fbde7d1206d346bdbd67f810a` observó aproximadamente dos VMAs adicionales por stack activado en Linux. La causa es el modelo actual: spans inicialmente `PROT_NONE`, slots habilitados mediante `mprotect` y guard pages que permanecen inaccesibles. Los slots devueltos al pool siguen habilitados y conservan sus regiones de protección.

La presión VMA es real y puede limitar la cardinalidad antes de agotar RAM. Sin embargo, quitar guard pages o relajar su protección para mejorar la escala sacrificaría una propiedad de seguridad del stack. El ciclo de vida de un lease del allocator tampoco equivale al ciclo de vida de un stack actualmente activo en una Machine.

## Decisión

1. No eliminar, reducir ni desactivar guard pages como optimización de rendimiento o cardinalidad.
2. No modificar `vm.max_map_count` desde el runtime, no exigir privilegios root y no alterar sysctl del host.
3. El subsistema Stack memory/allocator conserva ownership de admisión VMA, sizing, retención, cachés y recuperación de spans. Scheduler, Processor y Machine no mantienen políticas de memoria paralelas.
4. Una eventual protección dinámica de guard pages solo puede evaluarse como estrategia experimental opt-in. Requiere un protocolo explícito de activación/desactivación asociado a transiciones reales de Machine, incluyendo ejecución concurrente, migración y work stealing.
5. Ninguna estrategia experimental se convierte en default hasta superar pruebas de seguridad, fallos de protección, concurrencia, migración y benchmarks comparables de VMA, RSS, latencia de activación y throughput.

## Alternativas consideradas

- **Eliminar guard pages:** descartada; mejora potencial de VMA a costa de perder la barrera de protección.
- **Cambiar únicamente slots por span:** insuficiente; las mediciones muestran aproximadamente dos VMAs por stack, independientemente de la cardinalidad de slots probada.
- **Reducir retención de spans:** útil para recuperar mappings completamente ociosos, pero no reduce la fragmentación mientras los stacks siguen habilitados.
- **Activación dinámica de protección:** candidata experimental; exige coordinación segura con el stack realmente en ejecución y no puede inferirse desde alloc/release del cache.

## Consecuencias

- La seguridad actual prevalece sobre una mejora no demostrada de cardinalidad.
- La presión VMA debe tratarse mediante admisión preventiva y reclamación de spans ociosos propiedad del allocator.
- Los resultados de CI que elevan `vm.max_map_count` solo son válidos para el runner desechable del experimento; no describen un cambio de configuración del runtime.
- No se afirma todavía que exista una solución de producción para escalar VMA.

## Riesgos y validación requerida

- Probar guard-page fault en cada estrategia.
- Inyectar fallos en mmap/mprotect/munmap y comprobar rollback y contabilidad.
- Probar transiciones concurrentes y migración entre workers sin afinidad artificial.
- Confirmar que ningún stack activo pierde protección y que no se cambia protección de un stack mientras otra Machine lo usa.
- Medir al menos tres repeticiones sobre el mismo commit, conservando datos brutos, entorno y artifacts.
- Revisar `docs/vma-fragmentation.md` y el informe de resultados asociado antes de cualquier cambio.

## Evidencia de partida

- Commit: `170285a943dbc33fbde7d1206d346bdbd67f810a`.
- Benchmark: `benches/vma_fragmentation.rs`.
- Informe: `docs/benchmarks/results/2026-12-04-170285a-vma-fragmentation.md`.
- Tres repeticiones por combinación; cardinalidades 1k, 10k y 100k; 16, 64 y 256 slots/span.
- Resultado observado: delta aproximado de 2.000, 20.000 y 200.000 VMAs para 1k, 10k y 100k stacks; la liberación de spans vacíos recuperó mappings.
- El límite kernel se elevó solo dentro del runner descartable para poder ejecutar el experimento.
