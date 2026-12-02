# ADR 008: Separar la cola local de Processor de la política de Scheduler

- Estado: Aceptado para establecer la frontera arquitectónica; no implementa Scheduler.
- Fecha: 2026-12-02.

## Contexto

Processor ya posee una cola local en `src/processor/local_queue.rs`, junto con
su índice de identificadores y las operaciones de inserción, extracción y
consulta. `ProcessorBinding` ofrece acceso limitado a esas operaciones.
Los módulos de `src/scheduler` son scaffold y todavía no implementan una
política de planificación.

Sin una frontera explícita, la futura implementación podría mezclar el
almacenamiento de la cola con decisiones de selección de P, distribución,
balanceo o work stealing, o introducir una dependencia de Processor hacia
Scheduler.

## Decisión

- Processor conserva la propiedad del almacenamiento de su cola local y de
  sus invariantes: solo admite rutinas Runnable, evita duplicados y mantiene
  consistente el índice interno.
- Processor expone únicamente operaciones mecánicas sobre la cola a través
  de su binding. No selecciona destinos, no distribuye trabajo y no decide
  cuándo insertar o extraer elementos.
- Scheduler será propietario de la política: cuándo publicar/retirar trabajo,
  qué P seleccionar y cómo coordinar colas locales con colas globales o de
  inyección, balanceo y work stealing.
- La única dirección de dependencia permitida será Scheduler hacia la interfaz
  pública de Processor. Processor no importará ni consultará Scheduler.
- El almacenamiento y el índice de LocalQueue permanecen privados; Scheduler
  no obtiene acceso directo a sus estructuras internas.

## Fuera de alcance

Este cambio no implementa Scheduler, loops de workers, colas globales o de
inyección, balanceo, work stealing, prioridades, fairness, parking, wake-up,
suspensión/reanudación, ejecución G-M-P, timers, I/O ni networking. No cambia
el comportamiento de la cola ni introduce una API pública nueva.

## Consecuencias

Processor puede probarse y evolucionar sin conocer la política de planificación.
Scheduler podrá cambiar su política sin modificar el almacenamiento local de
Processor, siempre que respete el contrato acotado de su binding. La separación
es de ownership y dependencias; no añade por sí misma ejecución o concurrencia.

## Validación

- Mantener las pruebas existentes de binding, admisión Runnable, rechazo de
  duplicados, dequeue e invariantes de la cola.
- Añadir una comprobación estática que prohíba imports de Scheduler desde
  fuentes de producción de Processor, incluidos imports agrupados multilínea.
- Ejecutar `scripts/check.sh`; no se requieren benchmarks porque no cambia el
  algoritmo ni el comportamiento de ejecución.
