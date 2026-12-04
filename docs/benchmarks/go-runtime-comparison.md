# Comparación experimental: Rust GMP Runtime vs Go Runtime

## Propósito

Medir el scheduler implementado en Rust frente al runtime oficial de Go usando
goroutines reales. Esta primera iteración es una línea base acotada de despacho
de trabajo CPU-bound; no certifica paridad funcional ni superioridad general.

## Matriz

- Linux x86_64 en GitHub-hosted `ubuntu-24.04`.
- Rust 1.85.0 y la versión de Go preinstalada en la imagen (se registra en la
  salida); no se actualiza Go silenciosamente durante la ejecución.
- 1, 2 y 4 unidades de ejecución: workers del scheduler Rust y
  `GOMAXPROCS` de Go.
- 32, 128 y 512 tareas por muestra.
- 16 tareas de calentamiento y 10 muestras medidas por configuración:
  90 muestras y 9 resúmenes por motor.
- Cada tarea ejecuta el mismo kernel entero determinista de 64 iteraciones.
- CPU set idéntico para ambos procesos, fijado con `taskset`.

## Métricas

Rust: tiempo end-to-end, ns/tarea, tareas/s, latencias del cuerpo de tarea,
contabilidad de dispatch por worker y por fuente, fallos y métricas de colas
según el benchmark existente.

Go: tiempo end-to-end, ns/tarea, tareas/s, latencias del cuerpo, bytes
asignados, heap/sys observados y ciclos GC.

Las salidas brutas se conservan como artifact de Actions durante 90 días.
Los resúmenes estadísticos deben calcularse a partir de las muestras reales;
no se extrapolan resultados ni se fabrican percentiles agregados.

## Límites de comparabilidad

Esta primera comparación no es completamente equivalente en el coste de
ciclo de vida: Rust prepara rutinas, stacks y WorkItems antes del intervalo
medido; Go crea una goroutine por tarea dentro del intervalo. El tiempo Go
incluye creación de goroutines y espera del WaitGroup. La medición Rust usa
el límite temporal del benchmark de scheduler existente y no debe interpretarse
como coste de creación de una goroutine equivalente.

El scheduler Rust actual ejecuta WorkItems one-shot y no implementa todavía
yield, suspensión/reanudación, espera gestionada ni preemption de goroutines.
Por tanto, esta prueba compara despacho de tareas CPU-bound disponible hoy,
no la semántica completa de Go scheduler. No se comparan I/O, timers, canales,
select, bloqueo del SO, TLS ni migración de goroutines.

Los valores de latencia p95/p99 de cada muestra se calculan sobre las tareas
individuales, pero el número de tareas por muestra es pequeño; deben tratarse
como indicadores exploratorios, no como caracterización de colas a escala.
Los runners compartidos introducen ruido: no afirmar escalabilidad lineal ni
ganador universal a partir de una sola ejecución.

## Próximas extensiones después de revisar esta línea base

1. Añadir una frontera temporal común que incluya creación, ejecución y
   finalización de rutinas en ambos motores.
2. Ampliar cargas a 1k, 10k, 100k y más tareas, con límites de memoria.
3. Añadir workloads mixtos CPU-bound y de espera solo cuando Rust implemente
   suspensión/reanudación gestionada.
4. Ejecutar repeticiones en varias máquinas/arquitecturas y reportar
   dispersión entre ejecuciones.
5. Comparar consumo RSS/heap con metodología equivalente y documentar stacks
   reservados frente a memoria residente.

No se debe cambiar el scheduler ni los defaults de producción para mejorar
artificialmente este benchmark. Cualquier optimización requiere pruebas de
correctitud y mediciones independientes.
