# Go-inspired stack VMA fragmentation — 2026-12-04

- **Commit:** `170285a943dbc33fbde7d1206d346bdbd67f810a`
- **Benchmark:** `benches/vma_fragmentation.rs`
- **Matriz:** 16, 64 y 256 slots/span × 1k, 10k y 100k stacks.
- **Repeticiones:** tres por celda; 27 muestras.
- **Entorno:** Linux runner desechable; `vm.max_map_count` observado inicialmente en 262.144 y elevado a 4.194.304 solo para esta prueba.

## Resultado observado

| Stacks activos | Delta VMA | VMA adicionales/stack |
|---:|---:|---:|
| 1.000 | 2.000 | 2,0 |
| 10.000 | 20.000 | 2,0 |
| 100.000 | 200.000 | 2,0 |

Para 100k stacks y 64 slots/span, tiempos observados de asignación: 115,895 ms, 116,355 ms y 116,313 ms; mediana 116,313 ms.

Tras liberar spans vacíos, el recuento VMA regresó de aproximadamente 200.031 a 31. Los spans liberados para 100k stacks fueron 6.250 (16 slots), 1.563 (64) y 391 (256).

## Interpretación

- Variar slots/span cambia el número de spans, pero no eliminó el patrón aproximado de dos VMAs por stack.
- Reclamación de spans ociosos recupera mappings después de que queden vacíos; no elimina la fragmentación de stacks todavía activos.
- La configuración de sysctl se modificó únicamente en el runner desechable del workflow. El runtime no modifica sysctl y no requiere root.
- No se acepta como solución quitar guard pages.

## Decisión y seguimiento

ADR relacionado: [ADR 012 — Seguridad de guard pages y presión VMA](../../decisions/012-vma-guard-page-safety.md). La protección dinámica de guard pages queda como hipótesis experimental, pendiente de protocolo seguro ligado a transiciones reales de Machine, pruebas de migración/work stealing y benchmark comparativo.

## Artifacts y limitaciones

27 muestras en total. Artifacts del commit actual auditados en conjunto: 27/27 SHA-256 locales coinciden con los digests publicados por GitHub. Para reproducir, mantener mismo kernel, límites VMA, commit y clase de runner; registrar también carga concurrente y RSS.
