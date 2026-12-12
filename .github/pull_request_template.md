## Fase y alcance

- Fase:
- Implementación:

## Checklist (todas obligatorias)

- [ ] ADR: #NNN — o motivo de que no aplique:
- [ ] `scripts/check.sh` en verde (adjunta salida)
- [ ] Pruebas unitarias, de error y de concurrencia
- [ ] Fuzzing/modelo: objetivo y semillas
- [ ] Benchmark reproducible contra threads nativos de Rust (cuando aplique; resultados reales y ruta del informe)
- [ ] Revisión de `unsafe` (`SAFETY` documentado)
- [ ] Sin TODO, sin `_` de descarte, sin errores silenciados
- [ ] Limitaciones conocidas documentadas

## Integración y dependencias

- Base prevista: `main` para PR independiente; rama exacta del PR padre para PR apilado.
- Dependencia (si aplica, formato obligatorio): `Depends on #123`
- SHA de base:
- SHA candidato:
- Commits y obligaciones transferidas:
- Tests, benchmarks, workflows y ADR afectados:
- Deuda diferida y PR destino:

## Evidencia sobre el SHA candidato

- [ ] CI requerido ejecutado sobre el SHA actual
- [ ] Pruebas y benchmarks requeridos ejecutados; sin reducción de umbrales
- [ ] Artefactos crudos inspeccionados y enlazados
- [ ] No se eliminaron ni deshabilitaron gates sin excepción aprobada

## Approved removals

Completar únicamente si se solicita la etiqueta `policy-exception-approved`. Justificar cada eliminación/desactivación de tests, benchmarks, workflows, scripts o ADR y enlazar su reemplazo o exclusión aprobada.
