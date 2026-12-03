# Informe de etapa 3 — Desacoplamiento Machine ↔ Processor

**Estado:** implementación y validación técnica completadas; pendiente de aprobación humana y merge.
**PR:** [#18](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/18) (borrador).
**Rama:** `stage-3/machine-processor-boundary`.
**HEAD final auditado:** `48fabd78caa86064a7093b074ddcce8a4a4a1b30` (incluye el commit de código validado y las actualizaciones documentales finales).
**Base:** `main` en `c748583049dee40ef9b77a0042fc473ac274badc`.

## 1. Objetivo y decisión

Separar el ownership del ciclo de vida de los threads Machine de la administración de Processor, preservando la asociación uno-a-uno establecida por F4. La asociación queda en una capa de composición explícita; no se implementa Scheduler ni se cambia el dispatch one-shot.

## 2. Arquitectura implementada

- `machine::MachineManager` administra cardinalidad explícita de workers, threads nativos, canales de comandos, snapshots, dispatch dirigido, stop, join y rollback. No importa ni almacena `ProcessorPool`, `ProcessorId` o `ProcessorBinding`.
- `MachineWorkerBootstrap` permite adquirir recursos locales dentro del thread worker. `MachineWorkerLease` no exige `Send`; el lease se adquiere y se destruye en el mismo thread.
- `Worker`, `WorkerControl`, `MachineSnapshot` y `MachineError` ya no contienen referencias al dominio Processor.
- `runtime::MachineProcessorManager` posee la composición M-P, crea un worker por Processor y expone `MachineProcessorSnapshot` para representar la relación sin contaminar el snapshot de Machine.
- Processor mantiene su API, cola local y binding exclusivo. El dominio Processor no importa Machine.

## 3. Archivos y migración

Se añadieron `src/machine/bootstrap.rs` y la composición en `src/runtime/mod.rs`. Se adaptaron `src/machine/{mod.rs,thread_manager.rs,worker.rs,worker/control.rs,worker/execution.rs,machine.rs,error.rs}`, tests de Machine/dispatch/stress y benchmarks `machine_dispatch` y `machine_dispatch_stabilized`.

Se incorporó `scripts/check-machine-processor-boundary.py` y se integró en `scripts/check-architecture-boundaries.sh`, dentro del job de fronteras arquitectónicas de CI. El guard verifica dependencias en ambas direcciones y contiene fixtures para imports simples, agrupados, alias, rutas y falsos positivos de comentarios/literales.

## 4. Pruebas y CI

- Tests de composición: asociación M-P, identidad TLS, propiedad del binding por el thread worker, liberación en shutdown y rollback de startup ante un Processor ya asociado.
- Test unitario nuevo: `MachineManager` inicia workers con bootstrap no-op, despacha una rutina directamente y los termina sin construir ni importar Processor.
- Regresiones de dispatch: concurrencia acotada, exactly-once, panic recuperable, rechazo tras shutdown y destino Machine desconocido.
- Stress existente: 128, 1.000 y 10.000 rutinas con 1, 2 y 4 Machines.
- Benchmarks integrados migrados a `MachineProcessorManager`; el benchmark aislado de Processor permanece independiente.

**Evidencia CI sobre el commit exacto indicado:**

| Evento | Run | Resultado |
|---|---:|---|
| push | #289 — 47059960253 | 6/6 exitosos |\n| pull_request | #290 — 47059965133 | 6/6 exitosos |

Los seis controles: Tests, Formatting, Documentation, Architectural boundaries, Clippy y Forbidden patterns.

## 5. Seguridad, memoria y rendimiento

- El contrato thread-bound se conserva: el lease no es `Send`, se adquiere dentro del worker y su RAII lo libera antes de finalizar el thread.
- Los fallos de bootstrap se reflejan en el estado Failed; el startup espera el resultado y revierte workers iniciados, conservando el protocolo de rollback.
- La capa de composición conserva un `Arc<ProcessorPool>`; no se añade una dependencia externa ni una nueva primitiva `unsafe`.
- No se ejecutó una nueva campaña de benchmarks ni se atribuye mejora de rendimiento a esta etapa. Solo se migraron los harnesses para usar la fachada nueva.

## 6. Límites y fuera de alcance

Scheduler real, scheduler loop, consumo de la cola Processor por el dispatch one-shot, Global/Injection Queue, Work Stealing, fairness, parking/unparking, yield/reanudación, preemption, timers, I/O, asignación dinámica M-P y cambio de topología siguen fuera de alcance. La asociación uno-a-uno de F4 se preserva.

## 7. Estado de cierre

- [x] Separación de ownership Machine/Processor.
- [x] Composición M-P explícita en runtime.
- [x] Tests, benchmarks y documentación migrados.
- [x] Guard arquitectónico bidireccional integrado a CI.
- [x] CI push y pull_request 6/6 verde en el HEAD final auditado.
- [x] CI final push #289 y pull_request #290 completados 6/6 sobre el HEAD final.\n- [ ] Aprobación humana para retirar el borrador y autorizar merge.

**No se ha fusionado el PR.** Este informe acredita el cierre técnico, no sustituye la aprobación humana.
