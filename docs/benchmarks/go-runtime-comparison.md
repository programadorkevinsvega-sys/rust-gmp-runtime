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
aislamiento físico. Antes de aceptar una conclusión se requieren tres repeticiones independientes,
en jobs/runners GitHub-hosted separados, sobre el mismo merge SHA congelado y
con artifacts íntegros; se comparan la mediana de las tres medianas por
configuración y su dispersión. Las tres repeticiones pueden ejecutarse como una
matriz dentro de un único workflow run. No se afirmará ganador universal ni
escalabilidad lineal a partir de una sola ejecución. Para conclusiones fuertes
se requieren además varias máquinas/arquitecturas.

No cambiar el scheduler ni los defaults de producción para mejorar
artificialmente este benchmark. Toda optimización requiere pruebas de
correctitud y mediciones independientes.


## Validación reproducible (2026-12-04)

Las tres repeticiones siguientes se ejecutaron como jobs independientes en runners GitHub-hosted separados, sobre el mismo merge SHA `061880f9f4349ae5be00a508878ce8bcee2401db` (head del PR `04e209304e2623ab4214b47cab2ddd97b5638f7e`). Workflow run: `47278685126`. Cada motor produjo 90 muestras y 9 resúmenes por repetición. La tabla informa la mediana de las tres medianas por configuración; no representa una garantía de rendimiento fuera de este runner/workload.

| Workers | Tareas | Rust (µs) | Go (µs) | Rust / Go |
|---:|---:|---:|---:|---:|
| 1 | 32 | 326.3 | 19.6 | 16.65× |
| 1 | 128 | 1,500.6 | 92.9 | 16.15× |
| 1 | 512 | 7,325.8 | 230.6 | 31.76× |
| 2 | 32 | 480.5 | 24.7 | 19.44× |
| 2 | 128 | 2,406.6 | 55.5 | 43.35× |
| 2 | 512 | 7,536.1 | 200.7 | 37.54× |
| 4 | 32 | 739.9 | 23.0 | 32.18× |
| 4 | 128 | 1,832.7 | 60.5 | 30.32× |
| 4 | 512 | 7,400.5 | 199.2 | 37.14× |

En estas nueve configuraciones Go obtuvo menor mediana end-to-end que Rust. La dispersión entre repeticiones fue material, por lo que estos datos no deben presentarse como una comparación universal ni como evidencia de que el runtime Rust sea inferior en otros workloads. Sí identifican el coste de creación/preparación/dispatch/join del lote actual como prioridad de optimización. La semántica de ejecución sigue siendo distinta: Rust ejecuta WorkItems one-shot y no ofrece aún las capacidades completas de goroutines.

### Auditoría de artifacts y diagnósticos

Los tres artifacts del workflow `47278685126` se descargaron y verificaron localmente. Cada ZIP contiene exactamente 10 archivos esperados, su SHA-256 local coincide con el digest publicado por GitHub y el entorno registra el mismo merge SHA:

| Repetición | Artifact ID | SHA-256 |
|---:|---:|---|
| 1 | `15814173440` | `1c960f074cffaf2584b72627a38c3f96bdeb8e341b88896743f971017cb47f50` |
| 2 | `15813823818` | `ff182d8aa289fc1a5cae6ba2408011e6edbe1e641f9f77f8739f1c74031dcdd7` |
| 3 | `15813763801` | `929589359bdcef5f6346945180b0ece93faf08d15fd89136c3fa657db6a853f9` |

Conteos por repetición: Rust 90 muestras/9 resúmenes; Go 90/9; ciclo de vida 10; cambio de contexto 10; dispatch estabilizado 270; dispatch por etapas 30; memoria 20; work stealing 20; heap global 20; allocator high-cardinality 160 muestras y 16 resúmenes. La prueba de work stealing completó 256/256 tareas por muestra en ambos escenarios, con 192 robos y cero fallos.

La instrumentación global `GlobalAlloc` sobre `System` registró, en cada repetición, 10.000 allocs y 3.840.000 bytes asignados/liberados para crear/destruir rutinas; y 20.000 allocs y 8.960.000 bytes asignados/liberados para WorkItem + rutina. El delta de bytes vivos fue cero en ambos escenarios. Las métricas de stacks/mappings y RSS se reportan separadamente.

Los datos son diagnósticos del commit indicado. Cualquier modificación posterior del código o de la metodología exige ejecutar nuevamente CI y las tres repeticiones sobre el nuevo commit antes de considerar vigente esta tabla.
