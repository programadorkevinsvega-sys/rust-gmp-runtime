# Go-inspired allocator cache fast path — 2026-12-04

- **Commit:** `170285a943dbc33fbde7d1206d346bdbd67f810a`
- **PR:** #36
- **Entorno:** Linux x86_64, Intel Xeon 6975P-C, runner GitHub-hosted.
- **Método:** tres repeticiones secuenciales; cada repetición ejecutó 1.000.000 ciclos de asignación/devolución.
- **Alcance:** llamada directa a `allocate_cached()` y `release_to_cache()`; no incluye el coste end-to-end de crear y ejecutar una Routine.

## Resultados

| Métrica | Mediana |
|---|---:|
| `allocate_cached()` | 16.495.820 calls/s |
| `release_to_cache()` | 17.458.724 calls/s |
| Llamadas API combinadas | 16.963.619 calls/s |
| Ciclos completos alloc + release | 8.481.809 cycles/s |

| Repetición | Allocate calls/s | Release calls/s | Ciclos completos/s |
|---:|---:|---:|---:|
| 1 | 16.495.820 | 17.458.724 | 8.481.809 |
| 2 | 16.535.600 | 17.853.200 | 8.584.600 |
| 3 | 12.336.200 | 13.044.400 | 6.340.200 |

Cada repetición verificó 1M allocations, 1M releases, 1M cache hits, cero misses/refills dentro de la región cronometrada y cero leases activos al finalizar.

## Interpretación y límites

- La mediana de ciclo completo es aproximadamente 8,48M ciclos alloc+release/s. No debe confundirse con 16,96M ciclos/s: este último número cuenta llamadas API individuales.
- La tercera repetición fue sensiblemente más lenta; la variación se conserva y no se descarta como outlier sin evidencia.
- El resultado es un microbenchmark de cache caliente, no throughput del scheduler ni de aplicaciones.
- El benchmark de integración de Routine es distinto y se informa por separado.

## Trazabilidad

La auditoría del commit verificó los artifacts de los workflows actuales de PR #36 (27/27 digests SHA-256 coincidentes con GitHub). El artifact de esta medición pertenece al workflow de comparación/allocator del PR; conservar el artifact original asociado al run para inspección de muestras brutas.
