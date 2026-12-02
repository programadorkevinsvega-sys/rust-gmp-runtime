# ADR 009: Separar Machine de Processor

- Estado: Aceptado para establecer la frontera arquitectónica; conserva la asociación actual.
- Fecha: 2026-12-02.

## Contexto

La implementación ya mantiene responsabilidades distintas, pero `Machine` y
`Processor` están conectados directamente por la asociación de cada worker con
un Processor. `MachineManager` crea threads nativos, asigna un Processor a cada
worker y espera su inicialización. El worker registra su identidad en TLS y
obtiene un `ProcessorBinding` mediante la interfaz pública de Processor.

Processor mantiene su identidad de pool, el binding exclusivo al thread actual
y el almacenamiento/invariantes de su cola local. No necesita conocer Machine,
MachineId, TLS ni el ciclo de vida del worker.

Sin una frontera explícita, cambios futuros podrían introducir dependencias
desde Processor hacia Machine o hacer que Machine acceda a los detalles
internos de Processor.

## Decisión

- **Machine** es propietario del ciclo de vida del thread nativo: creación,
  comandos del worker, registro TLS, estado del worker, dispatch y join.
- **Processor** es propietario de la capacidad lógica: identidad dentro del
  pool, estado de asociación al thread, binding exclusivo y mecanismos de cola
  local.
- **MachineManager** coordina la asociación actual entre cada worker y un
  Processor. Esa coordinación no transfiere a Machine la propiedad del estado
  interno ni del almacenamiento de Processor.
- La dependencia permitida es **Machine -> interfaz pública de Processor**.
  Machine puede usar ProcessorPool, ProcessorId, Processor y ProcessorBinding;
  no puede acceder a LocalQueue ni a otros detalles privados.
- La dependencia inversa está prohibida: Processor no importa, almacena ni
  consulta tipos o servicios de Machine. Processor expresa la asociación con
  el identificador neutral del thread del sistema operativo, no con MachineId.
- La asociación actual de un worker con un Processor se conserva sin cambios.
  Esta decisión no define handoff, migración, reasignación dinámica ni política
  de planificación.

## Fuera de alcance

No se mueve LocalQueue, no se cambia la asociación uno-a-uno actual, no se
introduce una API pública nueva y no se altera el despacho. No se implementan
Scheduler, loops nuevos, ejecución G-M-P, suspensión/reanudación, timers, I/O,
networking, work stealing, balanceo, fairness, parking ni wake-up.

## Consecuencias

Machine puede cambiar su implementación de threads y ciclo de vida sin
redefinir la cola local de Processor. Processor puede cambiar sus invariantes
internas sin conocer workers ni TLS de Machine. El punto de integración queda
limitado a la interfaz pública de Processor y a la asociación coordinada por
MachineManager.

La frontera es direccional: Machine conoce la interfaz de Processor, pero
Processor permanece independiente de Machine.

## Validación

- Mantener las pruebas existentes de asociación worker-Processor, ownership del
  binding, liberación al shutdown y dispatch.
- Añadir una comprobación estática que prohíba imports de Machine desde fuentes
  de producción de Processor, incluidos imports agrupados multilínea.
- Ejecutar `scripts/check.sh`; no se requieren benchmarks porque no cambia el
  comportamiento ni el algoritmo de ejecución.
