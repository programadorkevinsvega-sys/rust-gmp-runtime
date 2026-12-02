# Arquitectura general

## Alcance

Diseñar un runtime propio M:N stackful con modelo G-M-P. Este documento describe límites y decisiones iniciales; no afirma que el runtime esté implementado. La plataforma objetivo inicial es Linux x86_64 y el proyecto no añadirá crates externos.

## Archivos principales

```text
rust-gmp-runtime/
├── Cargo.toml
├── LICENSE-APACHE
├── LICENSE-MIT
├── README.md
├── SPEC.md
├── PHASES.md
├── docs/
│   └── phases/phase-1-report.md
└── src/
```

## API prevista y límites

La API inicial prevista es un `Runtime` configurable, `spawn` para closures
`FnOnce + Send + 'static`, un handle de finalización/resultado y una operación
de drenaje/shutdown. `spawn` debe informar el rechazo si el runtime ya no acepta
trabajo. El runtime conserva ownership de las tareas aceptadas hasta que
terminen; el handle observa el resultado y no controla directamente el stack.
La firma pública y los tipos concretos de error se fijarán al implementar la
API. No se ofrece `scope`, captura de referencias prestadas, semántica task-local
ni afinidad a M en la API inicial.

El runtime no intercepta automáticamente llamadas bloqueantes de Rust ni puede
detectar el uso de TLS o recursos ligados a un thread dentro de una closure.
Solo las operaciones que exponga explícitamente como cooperativas podrán
suspender G y realizar handoff de P.

## Componentes y ownership

- **G (rutina):** unidad de ejecución, estado, closure/resultado, contexto y
  stack de dirección estable. La transición exclusiva a `Running` da a una
  sola M derecho de ejecución.
- **M (machine):** thread del sistema operativo creado y administrado con
  `std::thread`. Ejecuta G, conserva su propio TLS y nunca transfiere ese TLS a
  otra M. El manager registra cada worker en su TLS, conserva su P mientras
  espera y despacha trabajos one-shot a la cola local de ese P. No hay yield ni
  reanudación de G.
- **P (processor):** capacidad lógica de ejecución que posee el almacenamiento
  de su cola local y las invariantes de esa cola (admisión de G runnable,
  unicidad e integridad del índice). Expone operaciones acotadas de cola mediante
  su binding. No decide qué P recibe trabajo ni cuándo se redistribuye o roba.
  Pertenece a lo sumo a una M; durante handoff puede quedar disponible para
  otra M. La implementación inicial usa un binding exclusivo y temporal al
  thread actual, y dimensiona el pool por `available_parallelism` cuando se
  solicita el valor predeterminado.
- **Scheduler:** propietario de la política de planificación. Decide cuándo
  publicar o retirar trabajo, qué P seleccionar, cómo interactúan las colas
  local/global/injection y cuándo aplicar balanceo o work stealing. Utiliza las
  operaciones de cola de P, pero no posee su almacenamiento local.
- **Execution engine:** frontera aislada de contexto, stack y Assembly; retorna
  al scheduler por trampolines controlados.
- **Platform:** APIs del sistema operativo aisladas tras contratos por
  operación; usar FFI solo cuando `std` no provea lo requerido.

El detalle de las transiciones y la titularidad por estado está en
[G-M-P](./gmp-model.md). Los objetos compartidos pueden tener varios handles,
pero solo un token de ejecución permite que G corra. Ningún handle de usuario
puede liberar un stack activo.

F1 no aprobó pinning de G. Los workers ejecutan dispatch one-shot y conservan
su asociación a P mientras esperan; no interceptan llamadas bloqueantes ni
hacen offload transparente.

```text
 Runtime/API
     |
 Scheduler -- Global queue / injection queue
     |
   M <-> P -- Local run queue
     |          |
     +---- G ---+
          | stack/context
          v
  Execution engine
     |
  Platform: memory, readiness/completion I/O, wake-up
```

## Frontera Machine–Processor

- **Machine** posee el ciclo de vida del thread nativo: creación, comandos del
  worker, registro TLS, estado, dispatch y join.
- **Processor** posee la capacidad lógica: identidad dentro del pool, binding
  exclusivo al thread actual y almacenamiento/invariantes de la cola local.
- **MachineManager** coordina la asociación actual entre un worker y un
  Processor. La asociación no transfiere a Machine la propiedad del estado
  interno ni de la cola de Processor.
- La dependencia permitida es `Machine -> interfaz pública de Processor`.
  Machine utiliza ProcessorPool, ProcessorId, Processor y ProcessorBinding;
  no accede a LocalQueue ni a otros detalles privados.
- La dependencia inversa está prohibida: Processor no importa, almacena ni
  consulta tipos o servicios de Machine. Processor representa su asociación
  mediante el identificador neutral del thread del sistema operativo, no con
  MachineId.
- La asociación actual se conserva sin cambios. Esta frontera no define
  handoff, migración, reasignación dinámica ni política de planificación.

## Invariantes de ejecución

1. Solo una M posee el token de ejecución de una G en un instante.
2. Solo G en estado `Runnable` puede publicarse en una cola ejecutable; `Waiting`,
   `Syscall` y `Dead` no son runnable.
3. La transición a `Waiting` y el registro del waiter se serializan respecto al
   wake-up para evitar pérdida o duplicación.
4. El stack y contexto conservan direcciones estables mientras cualquier frame,
   referencia o operación pendiente pueda utilizarlos.
5. Una operación que bloquea M no implica que G esté suspendida. El handoff de
   P solo ocurre en rutas controladas por el runtime.
6. G migrable no conserva TLS de M. `thread_local!` no es task-local.
7. El scheduler solo retoma G tras un retorno conocido del context switch y
   actualización de estado fuera del stack de G.
8. La publicación y la transición de estado forman una única operación lógica;
   los orderings atómicos se decidirán y revisarán junto con cada implementación.
9. Shutdown deja de aceptar trabajo, drena las G aceptadas y no libera recursos
   todavía referenciados por una operación del SO.

## Configuración, errores y shutdown

El builder validará límites antes de crear workers o reservar memoria. Los
fallos de creación de worker, reserva/protección de stack, envío de tarea,
operación de I/O y shutdown deben conservar operación y causa en errores
tipados. Los fallos no pueden convertirse en éxito vacío ni ocultarse.

La llamada de drenaje cierra la admisión de nuevas G y espera todas las ya
aceptadas; una operación de shutdown explícita debe ser idempotente y reportar
fallos de unión/limpieza. No prometer cancelación forzada de código Rust
arbitrario.

## Secuencia de vida

```text
RuntimeBuilder -> Runtime (workers M + processors P)
spawn -> G Created -> G Runnable -> cola
cola -> asociación M-P -> G Running
G Running -> Runnable (yield) | Waiting (primitiva del runtime)
           -> Syscall (handoff controlado) | Dead (resultado terminal)
shutdown -> cerrar admisión -> drenar G/operaciones -> unir M -> liberar recursos
```

El diagrama es un contrato de diseño, no evidencia de implementación. Las
pruebas y restricciones por fase están en [PHASES.md](../PHASES.md).

Ver [GMP model](./gmp-model.md), [scheduler](./scheduler.md), [context switching](./context-switching.md) y [security invariants](./security-invariants.md).


## Frontera Stack–Platform / OS

- **Stack** posee el contrato y la política de stacks: tamaño usable solicitado,
  redondeo/alineación, disposición de la reserva, límites de guardia, ownership
  RAII, ciclo de vida de cada reserva, admisión, contabilidad y métricas propias
  del allocator.
- **Platform** posee los mecanismos dependientes del sistema operativo:
  consulta de granularidad/página, reserva y liberación de memoria virtual,
  cambio de protecciones, y observaciones del proceso/kernel que dependan de
  interfaces del OS o de procfs.
- La dependencia permitida es `Stack -> fachada interna de Platform`. Stack no
  selecciona ni importa implementaciones concretas de Linux, macOS o Windows.
  La selección de backend pertenece exclusivamente a Platform mediante
  configuración de compilación.
- La dependencia inversa está prohibida: Platform no importa, almacena ni
  consulta tipos, errores ni estado de Stack. Los contratos de Platform deben
  usar tipos neutrales y no filtrar detalles del allocator.
- Platform no decide tamaños de stack, políticas de guardia, admisión, métricas
  del allocator ni ownership de reservas. Devuelve resultados de operaciones
  del OS; Stack conserva las decisiones y transiciones de su propio ciclo de
  vida.
- Stack no contiene declaraciones FFI ni constantes/estructuras específicas
  del OS. Las llamadas nativas y sus detalles ABI pertenecen al backend de
  Platform. Los errores nativos se traducen en la frontera sin ocultar la causa.
- Esta separación no cambia la estrategia actual de reserva, protección,
  liberación, guard pages, admisión VMA ni contabilidad. Tampoco añade soporte
  para nuevos sistemas operativos o backends.

El contrato se define aquí antes de mover implementaciones. La extracción del
backend Linux que hoy vive en `stack::protection`, así como las lecturas
directas de procfs en diagnósticos de Stack, queda identificada como trabajo de
implementación posterior; no se presenta como completada por esta frontera.


## Frontera Runtime–componentes internos

- **Runtime** es la fachada de composición y el coordinador del ciclo de vida
  global. Su responsabilidad arquitectónica comprende configurar y ensamblar
  los subsistemas, exponer los puntos de entrada públicos del runtime, controlar
  la admisión global de trabajo y coordinar el orden del drenaje y shutdown.
  No implementa las políticas ni los mecanismos propios de cada subsistema.
- **RuntimeBuilder** construye la configuración y valida sus parámetros antes
  de solicitar recursos a los componentes. No reserva stacks, crea threads ni
  manipula colas por cuenta propia.
- **Routine** conserva la identidad, estado, lifecycle y ownership de cada G,
  incluidos su contexto y stack según sus contratos. Runtime no administra
  directamente esos detalles ni modifica transiciones internas.
- **Scheduler** es propietario de la política de planificación y dispatch.
  Runtime puede iniciar, configurar y solicitar su cierre mediante su contrato;
  no selecciona G/P ni manipula colas locales o globales.
- **MachineManager** conserva el ownership del ciclo de vida de workers M,
  incluyendo creación, comunicación, join y estado del thread. Runtime coordina
  el ciclo de vida global sin operar directamente sobre workers.
- **ProcessorPool / Processor** conservan la identidad, binding, capacidad y
  almacenamiento/invariantes de las colas locales. Runtime no accede a esos
  detalles ni decide la política de asignación de P.
- **StackManager / Stack** conservan reserva, layout, protección, ownership
  RAII, admisión y contabilidad de stacks. Runtime no reserva, libera ni
  inspecciona internamente stacks.
- **Context** conserva el contrato de contexto y el mecanismo aislado de cambio
  de contexto. Runtime no depende de sus representaciones ni de detalles ABI.
- **Platform** conserva los mecanismos dependientes del OS detrás de su
  fachada. Runtime no selecciona backends ni invoca FFI/syscalls directamente.

La dirección permitida es **Runtime → interfaces públicas de los componentes**.
La dirección inversa está prohibida: los componentes internos no importan,
almacenan ni consultan Runtime, su builder, su estado global ni sus handles.
La comunicación de retorno se realiza mediante resultados, errores, handles o
contratos explícitos del componente; no mediante una dependencia hacia Runtime.

Runtime coordina el orden de cierre, pero cada componente sigue siendo
responsable de cerrar y liberar los recursos que posee. La orquestación global
no transfiere a Runtime el ownership de G, M, P, colas, stacks, contextos ni
recursos nativos. Los errores propagados a la fachada deben conservar la causa
y el componente/operación de origen.

La frontera no autoriza a Runtime a importar submódulos privados para evitar
contratos públicos. Cuando Runtime se integre al árbol del crate, solo podrá
usar los tipos y operaciones reexportados por cada módulo de componente; no se
harán públicos módulos internos únicamente para permitir acceso desde Runtime.
La privacidad de módulos de Rust debe hacer cumplir esta restricción en
compilación.

**Estado actual:** `src/runtime/` contiene únicamente archivos placeholder y
no está declarado en `src/lib.rs`. Esta etapa documenta y hace cumplir la
dirección de dependencia sin conectar ese módulo, añadir API, ni implementar
builder, spawn, coordinación, ejecución o shutdown. El diagrama de Runtime en
esta documentación sigue siendo un contrato de diseño, no evidencia de un
runtime funcional.
