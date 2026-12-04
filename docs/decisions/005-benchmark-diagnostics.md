# ADR 005 — Diagnóstico de rendimiento sin cambios en producción

- **Estado:** Aceptado para la instrumentación de PR #32.
- **Contexto:** La comparación end-to-end muestra un coste alto en despacho, pero no atribuye causalidad a selección, robo, transporte, ejecución, finalización o join. Los benchmarks existentes miden algunas etapas aisladas, pero no ejercitan una cola local fuertemente desequilibrada.
- **Decisión:** Añadir benchmarks ejecutables sin modificar el algoritmo ni los defaults del scheduler. La prueba de work stealing concentrará tareas en uno o dos Processors y medirá los contadores públicos de selección/dispatch antes y después de cada lote. Los resultados diagnósticos se mantendrán separados del benchmark de comparación Rust/Go.
- **Alternativas (con su coste):
  - Modificar el scheduler para exponer eventos por tarea: añade overhead al camino crítico y requiere una decisión de instrumentación en producción.
  - Inferir stealing desde throughput: no distingue robos exitosos de trabajo procedente de otras colas.
  - Usar solo pruebas unitarias: valida correctitud, pero no cuantifica comportamiento bajo carga.
- **Consecuencias:** Se reutilizan métricas acumuladas ya expuestas por Scheduler; no se añade sincronización ni instrumentación por tarea. Los resultados miden el comportamiento observado del algoritmo actual y no implican que stealing mejore el throughput.
- **Riesgos:** La rotación de fuentes y el tamaño del lote afectan cuántos robos se observan; el runner compartido introduce ruido. La prueba debe verificar contabilidad exacta y reportar robos por separado del tiempo total.
- **Validación:** cargo bench --bench work_stealing; CI completo; diez muestras por escenario; contabilidad de tareas ejecutadas, despachadas y robadas; repetir el commit congelado en tres runs independientes antes de aceptar conclusiones.