# Stack backend integration: Fixed vs Go-inspired — 2026-12-04

- **Commit:** `170285a943dbc33fbde7d1206d346bdbd67f810a`
- **PR:** #36
- **Stack:** 8 KiB
- **Muestras:** 10 por configuración.
- **Workload:** integración de backend en el ciclo Routine/stack lease, no allocator-only.

## Latencia por operación

| Backend | Workers | p50 ns/op | p95 ns/op |
|---|---:|---:|---:|
| Fixed | 1 | 3.469 | 3.930 |
| Go-inspired | 1 | 409 | 504 |
| Fixed | 2 | 6.177 | 6.782 |
| Go-inspired | 2 | 536 | 555 |
| Fixed | 4 | 9.857 | 10.021 |
| Go-inspired | 4 | 420 | 434 |

## Contadores Go-inspired

| Workers | Allocations | Releases | Cache hits | Misses |
|---:|---:|---:|---:|---:|
| 1 | 20.000 | 20.000 | 19.990 | 10 |
| 2 | 40.000 | 40.000 | 39.980 | 20 |
| 4 | 80.000 | 80.000 | 79.960 | 40 |

La tasa de hits observada fue 99,95%; leases activos al final: cero.

## Interpretación

- El camino de integración utiliza el backend Go-inspired y sus APIs de cache; no es solo una selección nominal.
- Fixed continúa disponible y medido como backend alternativo.
- Los valores de esta prueba no son directamente comparables con el microbenchmark directo de cache, porque incluyen el ciclo de integración de Routine.
- No se concluye que Fixed deba eliminarse: el contrato arquitectónico mantiene ambos backends seleccionables.

## Trazabilidad y límites

Diez muestras por configuración. La suite CI del commit pasó; los artifacts del commit se verificaron en la auditoría global 27/27. Para cualquier cambio de backend, repetir con mismo stack size, workload, workers, muestras y entorno.
