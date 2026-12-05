# Scheduler cardinality — 2026-12-04

- **Commit probado:** `170285a943dbc33fbde7d1206d346bdbd67f810a`
- **PR:** #36, branch `feat/go-inspired-production-default`
- **Workflow:** Cardinality #11, run [47392920774](https://github.com/actions/runs/47392920774)
- **Toolchain:** Rust 1.85.0
- **Runner:** Intel Xeon 6975P-C, 4 CPU asignadas, 15 GiB RAM, 0 swap, Linux 7.0.0-1018-aws
- **Matriz:** 1k, 10k, 100k, 500k y 1M rutinas × 1, 2 y 4 workers.
- **Muestras:** 45 (3 repeticiones por cada una de las 15 configuraciones).

## Resultados

Throughput en rutinas completadas por segundo; RSS máximo agregado por cardinalidad.

| Rutinas | 1 worker | 2 workers | 4 workers | Peak RSS |
|---:|---:|---:|---:|---:|
| 1k | 114.636 | 121.716 | 232.587 | 9,4 MiB |
| 10k | 120.621 | 127.195 | 229.308 | 67,9 MiB |
| 100k | 123.471 | 106.558 | 214.531 | 656,8 MiB |
| 500k | 114.505 | 122.760 | 177.299 | 3,18 GiB |
| 1M | 112.120 | 118.197 | 177.070 | 6,38 GiB |

Para 1M y 4 workers: 177.070 rutinas/s, aproximadamente 5.647 ns/rutina, 5,647 s end-to-end y 6.685.624 KiB de peak RSS.

## Interpretación

- La matriz llegó a ejecutar 1M de rutinas en el runner documentado.
- Cuatro workers obtuvieron el mayor throughput en cada cardinalidad de esta matriz, sin escalar linealmente.
- El consumo de memoria creció hasta aproximadamente 6,38 GiB para 1M.
- El límite anterior de 10k observado en otro torneo procedía de la variable de configuración `RUST_GMP_TOURNAMENT_SCALE_POINTS=1000,10000`; no era un límite codificado del runtime.
- La ejecución de escala tuvo headroom VMA específico en el runner; no implica que cualquier host admita 1M stacks con sus límites predeterminados.

## Reproducibilidad y artifacts

El workflow produjo 45 muestras y 15 resúmenes. El artifact de cardinalidad fue descargado y su SHA-256 local se verificó contra el digest publicado por GitHub. La auditoría conjunta de PR #36 verificó 27/27 artifacts de los tres workflows del commit actual.

**Limitaciones:** este es un runner virtualizado de 4 CPU y 15 GiB. No extrapolar throughput ni capacidad máxima a otros hosts. Para comparar cambios futuros, repetir la matriz en el mismo tipo de runner y conservar los datos por repetición.
