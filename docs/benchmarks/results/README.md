# Índice de resultados de benchmarks

Los informes de esta carpeta son registros inmutables de mediciones asociadas a un commit. No sustituyen los artifacts brutos de CI. Cada informe debe distinguir resultados medidos, inferencias, limitaciones y trabajo pendiente.

## PR #36 — commit `170285a943dbc33fbde7d1206d346bdbd67f810a` (2026-12-04)

| Informe | Alcance | Estado de evidencia |
|---|---|---|
| [Scheduler cardinality](./2026-12-04-170285a-scheduler-cardinality.md) | 1k–1M rutinas, 1/2/4 workers | 45 muestras, 15 resúmenes, tres repeticiones |
| [Allocator cache fast path](./2026-12-04-170285a-allocator-cache.md) | `allocate_cached` / `release_to_cache` | Tres repeticiones de 1M ciclos |
| [Stack backend integration](./2026-12-04-170285a-stack-backend-integration.md) | Fixed vs Go-inspired | Integración del ciclo real y contadores de cache |
| [VMA fragmentation](./2026-12-04-170285a-vma-fragmentation.md) | VMA, spans y slots | 27 muestras, tres repeticiones por celda |
| [Scheduler diagnostics](./2026-12-04-170285a-scheduler-diagnostics.md) | Lifecycle, context, dispatch, stealing, memoria y heap | Diagnósticos separados; dispersión reportada |
| [Rust vs Go](./2026-12-04-170285a-rust-vs-go.md) | Comparación end-to-end | Tres repeticiones; instrumentación de latencia no homogénea |

## Reglas de mantenimiento

- No sobrescribir informes de commits anteriores; crear un informe nuevo por commit/ejecución.
- Conservar artifacts y logs brutos; registrar run IDs y SHA-256 publicados/verificados.
- No llamar p99 al máximo de diez observaciones; indicar explícitamente el estimador usado.
- No comparar métricas de memoria que representen magnitudes diferentes (por ejemplo RSS frente a heap del runtime).
- No convertir una correlación de benchmark en una decisión de arquitectura sin ADR cuando aplique.
- Toda afirmación debe poder rastrearse a código, comando, entorno y artifact.
