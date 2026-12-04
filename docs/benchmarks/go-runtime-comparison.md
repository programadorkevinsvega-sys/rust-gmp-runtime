# Comparación experimental: Rust GMP Runtime vs Go Runtime

## Propósito y frontera temporal

Comparar el coste observable de procesar un lote CPU-bound en Linux x86_64,
usando el mismo kernel entero determinista de 64 iteraciones, el mismo número
de tareas y el mismo conjunto de CPUs. Esta prueba no certifica paridad
funcional completa entre el scheduler Rust one-shot y el runtime de Go.

**La frontera cronometrada es equivalente a nivel de lote:** comienza antes
de crear/preparar las unidades de trabajo y termina después de que todas hayan
finalizado y el coordinador haya recuperado el control.

- Rust incluye creación de rutinas, preparación/reserva de stacks y WorkItems,
  admisión a colas, despacho, ejecución y join de todos los handles.
- Go incluye asignación de estructuras de observación, creación de una
  goroutine por tarea, ejecución y espera de todas mediante WaitGroup.
- Verificación de resultados y cálculo de percentiles ocurren después del
  cronómetro en ambos motores.
- La recolección explícita de Go ocurre antes de la medición; no se fuerza GC
  durante el lote medido.
- El warmup contiene 16 tareas por configuración en ambos motores.

Rust registra por separado `prepare_ns`, `submit_ns` y `dispatch_ns`.
La métrica principal comparable es `end_to_end_ns`, que incluye creación/
preparación, admisión, ejecución y finalización.

## Matriz y controles

- Linux x86_64 en GitHub-hosted `ubuntu-24.04`.
- Rust 1.85.0 y versión Go instalada en la imagen, registrada exactamente.
- 1, 2 y 4 workers Rust frente a `GOMAXPROCS=1,2,4` en Go.
- 32, 128 y 512 tareas por muestra.
- 16 tareas de warmup y 10 muestras medidas por configuración: 90 muestras
  y 9 resúmenes por motor.
- Mismo CPU set de cuatro CPUs para ambos procesos mediante `taskset`.
- Ambos procesos usan el mismo runner; se registra CPU, kernel, cpuset y carga.

## Métricas y límites de equivalencia

Rust: preparación, admisión, despacho, tiempo end-to-end, ns/tarea, tareas/s,
latencias internas de tarea, contabilidad por fuente/worker, fallos, CPU ticks
y peak RSS del proceso.

Go: tiempo end-to-end, ns/tarea, tareas/s, latencias de tarea, bytes asignados,
heap/sys y ciclos GC.

Las métricas de memoria no son intercambiables: Rust informa peak RSS del
proceso y Go contadores del runtime. Son diagnósticos propios, no una
comparación equivalente de consumo. Las latencias por tarea también incluyen
instrumentación diferente (Mutex en Rust y escrituras por índice en Go);
deben tratarse como exploratorias. El tiempo end-to-end de lote es la métrica
principal de comparación.

El scheduler Rust ejecuta WorkItems one-shot y aún no implementa yield,
suspensión/reanudación, espera gestionada ni preemption de goroutines. No se
comparan I/O, timers, canales, select, bloqueo del SO, TLS ni migración.

Los runners compartidos introducen ruido y no garantizan frecuencia fija ni
aislamiento físico. Antes de aceptar una conclusión se requieren al menos dos
runs independientes del workflow con artifacts íntegros; se compararán medianas
y dispersión entre runs por configuración. No se afirmará ganador universal ni
escalabilidad lineal a partir de una sola ejecución. Para conclusiones fuertes
se requieren además varias máquinas/arquitecturas.

No cambiar el scheduler ni los defaults de producción para mejorar
artificialmente este benchmark. Toda optimización requiere pruebas de
correctitud y mediciones independientes.
