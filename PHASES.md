# Roadmap de implementación — Rust GMP Runtime

Este roadmap desglosa la especificación de [SPEC.md](./SPEC.md) en fases y subfases verificables. Es un plan de trabajo, no evidencia de que las características ya existan. El scaffold actual no debe presentarse como runtime funcional.

## Alcance y reglas que no cambian

- Runtime propio **M:N stackful**, organizado alrededor de G-M-P; no un thread pool presentado como runtime, ni un wrapper, ni tareas `async`.
- **Cero crates externos**, directos o transitivos, tanto en el runtime como en pruebas y benchmarks. Usar Rust y las APIs/ABI nativas verificadas; no depender de `libc` ni de bindings externos.
- Se permiten Rust, `core`, `alloc`, biblioteca estándar, inline/global Assembly, `asm!`, `global_asm!`, declaraciones `extern` y APIs nativas del SO. Aislar/documentar syscalls y FFI; herramientas externas de análisis pueden usarse manualmente, nunca como dependencia del runtime.
- Primera plataforma: **Linux x86_64**. Las demás plataformas son trabajo posterior, no compatibilidad implícita.
- Stacks con direcciones estables mientras estén vivos. Nunca mover ni copiar un stack activo sin una demostración formal de validez de todas sus referencias.
- Las rutinas migrables no conservan el TLS de una Machine. No prometer compatibilidad genérica con estado thread-local ni recursos con afinidad; especificar cualquier mecanismo de pinning/task-local y sus límites antes de implementarlo.
- Context switching propio; Assembly y FFI mínimos, aislados, auditados y documentados. La lógica del scheduler permanece en Rust.
- Preferir APIs de `std` donde basten; FFI/syscalls nativas se justifican operación por operación. No crear threads con syscalls crudas.
- `unsafe` mínimo y encapsulado, con invariantes, ownership, alineación y vida útil documentados. No sacrificar seguridad por rendimiento.
- Prevenir data races, use-after-free, double-free, punteros colgantes, corrupción de stacks, UB, deadlocks, liberación prematura, aliasing inválido y referencias expiradas.
- No afirmar que una interfaz, stub o prueba de creación de estructuras equivale a una característica implementada.
- Implementar progresivamente; no avanzar si fallan los criterios de salida de la fase anterior.
- No simular suspensión, preemption, I/O no bloqueante ni compatibilidad de plataformas. Declarar límites cuando no haya una solución validada.
- No confundir memoria virtual reservada, memoria comprometida y memoria residente; guard pages no significan stack growth recuperable.
- Netpoller debe separar readiness (`epoll`, `kqueue`) de completion (IOCP); tratar por separado sockets, pipes y archivos regulares.

## Secuencia y dependencias

```text
F1 Arquitectura
  -> F2 Rutinas y stacks
  -> F3 Context switching
  -> F4 Machines y processors
  -> F5 Scheduler
  -> F6 Suspensión y preemption
  -> F7 Sincronización, canales y select
  -> F8 Timers
  -> F9 Netpoller Linux
  -> F10 Gestión de memoria
  -> F11 Medición y optimización
  -> F12 Estabilización y aceptación Linux x86_64
  -> F13 Portabilidad progresiva (posterior y por plataforma)
  -> F14 Evaluación futura de scopes (optativa; depende de F12, no de F13)
```

F1 es una puerta obligatoria: no se implementa el scheduler completo ni se inicia F2 antes de que su documentación, decisiones, riesgos y plan de pruebas estén revisados. F13 no está dentro de la aceptación de la primera plataforma. F14 es una extensión optativa posterior a F12 y nunca se adelanta.

## Criterios transversales para cada subfase

Antes de implementar cada módulo, registrar responsabilidad, algoritmo, estructuras, interfaces, ownership, sincronización, consumo esperado, riesgos y pruebas. Después, compilar, ejecutar las pruebas pertinentes, revisar `unsafe`/FFI, documentar limitaciones y medir cuando corresponda.

Cada fase concluye con un informe que incluya: fase; objetivos; arquitectura; archivos creados/modificados; características realmente implementadas; comandos de compilación y pruebas y sus resultados; memoria; rendimiento; revisión de seguridad; limitaciones; pendientes y siguiente fase. Resultados fallidos o verificaciones no ejecutadas deben quedar explícitos.

Cada fase debe cerrar explícitamente las decisiones técnicas y riesgos que le corresponden; los subapartados de pruebas y puertas de salida son obligatorios, al igual que el mapa de módulos/archivos. No iniciar dependencias posteriores antes de cumplir su puerta.

| Fase | Dependencia interna | Decisiones y riesgos que deben resolverse | Validación/aceptación |
|---|---|---|---|
| F1 | Ninguna | Contratos de G-M-P, ownership, TLS/afinidad, stacks/slabs/pools, ABI/unwind, I/O y cero dependencias | Auditoría y 14 documentos/6 ADR coherentes; riesgos críticos resueltos o acotados con coste, límite y prueba; MSRV/dependencias comprobados; no se implementa runtime |
| F2 | F1 | Identidad/estados de G; reserva de stack protegida; evaluación experimental individual vs agrupada; ownership y límites | Transiciones válidas; ownership y stacks estables/protegidos; decisión documentada de no reutilizar ni adoptar slab sin evidencia integral |
| F3 | F1-F2 | ABI/registros/contexto inicial; estrategia de panic sin unwind cruzando context switch | Cambio y retorno repetidos, alineación/integridad de stack y panic bajo el contrato elegido |
| F4 | F1-F3 | Relación M-P, pool de workers, afinidad, TLS y parada/errores de thread | Ciclo M-P y shutdown correctos con número de M acotado |
| F5 | F1-F4 | Políticas de colas, overflow, robo, fairness y parking; baseline sincronizado | Sin ejecución duplicada, pérdida de trabajo ni busy waiting; benchmark reproducible |
| F6 | F1-F5 | Semántica de yield/bloqueo y límites de preemption/bloqueo externo | No hay wake-up perdido; una G bloqueada no ocupa M cuando usa primitivas gestionadas |
| F7 | F1-F6 | Orden/fairness, cierre/cancelación y registro/limpieza de waiters/select | Pruebas concurrentes de primitivas, canales, select, wake-up y shutdown |
| F8 | F1-F7 | Estructura de timers y resolución de carreras de expiración/cancelación | Plazos, cancelación, periodicidad y latencia medidas; no hay wake-up duplicado |
| F9 | F1-F8 | Readiness vs completion, ABI/FFI, descriptor y offload de I/O bloqueante | I/O real para sockets/pipes/archivos regulares según soporte declarado |
| F10 | F1-F9 | Pools/arenas/slabs y retención; no reemplazar allocator global sin evidencia | Reutilización/liberación seguras y mejora medida frente a baseline |
| F11 | F1-F10 | Metodología, cargas comparables y optimización guiada por perfil | Datos reproducibles; sin métricas o afirmaciones no medidas |
| F12 | F1-F11 | Cierre de invariantes, API y soporte declarado | Auditoría integrada y matriz de aceptación completa, incluida escalabilidad progresiva |
| F13 | F12 por destino | Viabilidad/ABI/OS por plataforma y separación readiness/completion | Compilación y pruebas representativas independientes por cada destino |
| F14 | F2-F7 y F12 | Seguridad de lifetime, join, panic, cancelación, nesting y shutdown | ADR y pruebas aprobados, o decisión explícita de no implementar |

## Hallazgos de auditoría incorporados

| Gravedad | Hallazgo | Tratamiento y fase |
|---|---|---|
| Crítico | El unwind no puede cruzar de forma no soportada el context switch/Assembly; `catch_unwind` no valida stack, ABI ni unwinder. | Trampoline por G y política de resultados/recursos en F1/F3; pruebas de panic en F3/F12. |
| Crítico | TLS es por thread M, no por rutina; no existe detección automática de uso incompatible en una closure arbitraria. | Política de migración, afinidad y eventuales APIs fijadas/task-local en F1; pruebas/límites en F4/F12. |
| Alto | ABI de libc y syscall del kernel pueden diferir; crear threads con syscalls propias elude inicialización necesaria de `std`. | Preferir `std`; contratos y ABI verificados por syscall nativa en F1/F3/F9; nunca crear threads con syscalls crudas. |
| Alto | Readiness y completion tienen ciclo de vida diferente; `epoll` no es solución universal para archivos regulares. | Abstracción dividida y estrategia de I/O con offload/handoff acotado en F1/F9/F13. |
| Alto | Guard page no implementa crecimiento ni recuperación de stack; reservas/commit/RSS no son equivalentes. | Decisión explícita, límites y pruebas en F1/F2/F12; no declarar growth hasta verificarlo. |
| Medio | Work stealing/colas lock-free prematuros elevan riesgo de ABA, reclamación y carreras. | Baseline con sincronización de `std`, pruebas y mediciones antes de optimizar en F5/F11. |
| Medio (configuración alineada; validar el código futuro) | Manifest/toolchain ahora fijan Rust 1.85/1.85.0; la compatibilidad de cada API/Assembly futura requiere validación al implementarse. | Mantener MSRV 1.85 en CI y revisar cada fase. |
| Medio | Árbol de carpetas/placeholders no demuestra funcionalidades. | Módulos incrementales y evidencia de ejecución/pruebas por criterio de salida en todas las fases. |

El estado funcional se registra por fase y por pruebas ejecutadas; la estructura
o documentación por sí sola no certifica el runtime. F2 implementa el modelo
inicial de rutina y stacks, pero no scheduler, context switching ni ejecución
de closures.

## Fase 1 — Arquitectura, fundamentos y decisiones

**Objetivo:** cerrar el diseño antes de escribir el motor de ejecución.

### 1.1. Alcance, toolchain y política de dependencias
- Confirmar el crate autónomo, su API prevista, la plataforma inicial y la prohibición absoluta de crates externos.
- Mantener `rust-version = "1.85"` y fijar `rust-toolchain.toml` a 1.85.0; compilar y probar con esa versión exacta. La compilación del scaffold no prueba APIs futuras todavía no usadas.
- Confirmar manifest de paquete `rust-gmp-runtime` 0.1.0, edición 2024, biblioteca `rust_gmp_runtime`, `src/lib.rs`, dependencias y dev-dependencias vacías.
- No versionar `Cargo.lock` para esta biblioteca sin dependencias; reconsiderarlo solo si aparece aplicación/binario/workspace de pruebas con razón reproducible concreta.
- Validar los perfiles propuestos: release `opt-level = 3`, LTO, `codegen-units = 1`, `strip = true`; dev `opt-level = 1`. Definir configuración de benchmarks sin crates.
- Definir política de panic. No fijar `panic = "abort"` universalmente; estudiar unwinding y distribución según los límites del context switching.
- Establecer cómo comprobar dependencias transitivas y lockfile sin añadir herramientas de desarrollo como dependencias del crate.
- En el manifest, verificar `[dependencies]` y `[dev-dependencies]` vacíos. Herramientas externas de análisis podrán utilizarse manualmente y reportarse, nunca añadirse como dependencias del runtime.

### 1.2. Modelo G-M-P y ciclo de vida
- Definir responsabilidades, invariantes y relaciones de G (Rutina), M (Machine/thread del SO) y P (Processor lógico).
- Diseñar estados y transiciones de G (`Created`, `Runnable`, `Running`, `Waiting`, `Syscall`, `Dead`) y estados de M/P; especificar qué transiciones requieren operaciones atómicas.
- Documentar el ciclo de ejecución, asociación/desasociación M-P y condiciones para que una G no se ejecute dos veces ni vuelva a una cola tras terminar.
- Diseñar identificadores, metadatos mínimos, finalización, bloqueo, wake-up, shutdown y la conducta ante errores/pánicos.

### 1.3. Ownership, colas y concurrencia
- Especificar quién posee G, stacks, contextos, colas, waiters y recursos nativos en cada estado.
- Diseñar interfaces de colas local, global e inyección, overflow y Work Stealing; no elegir lock-free sin invariantes demostrables.
- Definir la relación entre bloqueo de G y bloqueo de M; cuándo una M bloqueada puede liberar su P y cómo se evita el polling activo.
- Especificar migración de rutinas, estabilidad de dirección, TLS y estado dependiente del thread.
- Definir expresamente que `thread_local!`/TLS de SO pertenece a M y que destructores TLS no equivalen a destructores por G. `Send`/`'static` no detectan una dependencia semántica del TLS.
- Decidir la política de afinidad: contrato migrable por defecto y si se necesita API de tarea fijada a M. Una G fijada no debe migrarse; documentar cómo se asigna el worker, su efecto de capacidad, ownership y shutdown. No asumir que `#[inline(never)]` soluciona TLS.
- Si se requiere estado por G, evaluar una abstracción task-local propia separada de TLS. No afirmar virtualización TLS general ni compatibilidad automática con bibliotecas nativas/thread-affine.

### 1.4. Estrategia de stacks y memoria
- Comparar stacks estables con reserva de espacio virtual, compromiso progresivo de páginas, guard pages, límites y pools; documentar diferencias entre memoria virtual reservada, comprometida y residente.
- Definir alineación, crecimiento, protección ante overflow, liberación y reutilización segura.
- Rechazar stack copying/relocation no formalmente probado y definir cómo se protege un stack ante uso concurrente o liberación prematura.
- Establecer estrategia de asignación, métricas y límites configurables sin reemplazar el allocator global por anticipado.
- Comparar mapeo por stack contra slabs virtuales subdivididos y pools; modelar número de syscalls de mapeo y VMA count por separado, porque `mprotect` por slot puede dividir VMAs aunque las reservas se agrupen.
- Medir `/proc/self/maps`, el `vm.max_map_count` existente y límites de memoria virtual sin modificarlos. Documentar fragmentación, política de liberación de slabs, guard regions, reutilización y retención máxima.
- Definir métricas del Stack Manager: stacks activos/libres/reutilizados/liberados, slabs/capacidad, mapeos/VMA, virtual reservado, páginas committed/tocadas, RSS, fragmentación, metadatos/bytes por G, fallos y latencia.
- Tratar 8 KiB iniciales y 256 KiB reservados solo como puntos de benchmark. Elegir explícitamente tamaño fijo y conducta overflow o mecanismo de crecimiento; mapear guard page no implica expansión segura.
- Especificar comportamiento ante overflow y si puede recuperarse sin corromper memoria; considerar alt signal stack/handlers solo si el diseño realmente los necesita y puede demostrar seguridad.
- Incluir perfiles de uso de stack para `println!`/formateo, recursión, locals grandes y llamadas profundas; reportar memoria reservada, tocada/comprometida y residente por separado.

### 1.5. Context switching, ABI y fronteras de bajo nivel
- Definir contexto mínimo, registros preservados/volátiles, stack pointer, alineación, convención de llamada, trampoline y retorno.
- Especificar por separado ABI y registros para x86_64; identificar qué deberá cambiar para AArch64.
- Delimitar Rust seguro, módulo Assembly y FFI/OS. Verificar firmas, tipos, ABI, errores y contratos contra documentación fiable de Linux; no inventar declaraciones.
- Diseñar manejo de panic/unwinding para que nunca atraviese arbitrariamente contextos o frames Assembly; registrar política inicial y límites.
- Especificar trampoline de G que capture panic dentro de su stack con `catch_unwind` bajo `panic = "unwind"`, registre resultado, complete G y retorne al scheduler sin unwind a través de Assembly. Definir payload, doble panic, destructores y tareas dependientes.
- Diferenciar `panic = "abort"` (terminación, sin captura recuperable) de unwind; no inferir que `catch_unwind` prueba ABI, stack alternativo o unwind-safety.
- Preferir `std::thread` para crear/administrar Machines; prohibir `clone`/syscalls crudas para crear threads en el runtime Rust.
- Para cada FFI/syscall, registrar fuente normativa, libc frente a ABI kernel, número (si aplica), registros/argumentos/clobbers, retorno/error y razón de no usar `std`. Evaluar `mmap`, `mprotect`, `munmap`, `epoll_*`, `futex` y señales individualmente; no implementar todos por defecto.

### 1.6. Interfaces, arquitectura y documentación de diseño
- Documentar API interna/publicable, configuración y errores; identificar operaciones que dependen del thread y las que el runtime no puede interceptar.
- Producir diagrama G-M-P, ciclo de vida, estados, colas, ownership, interfaces, estrategia de pruebas, riesgos y arquitectura de carpetas.
- Escribir/revisar los seis ADR: GMP, stack, context switching, scheduler, memoria y abstracción de plataforma.
- Asignar criterios y casos de prueba para cada subsistema sin implementar el scheduler.

### 1.7. Netpoller, modelos de I/O y handoff
- Separar en contrato registro de descriptor, operación, evento readiness, finalización completion, asociación G, cancelación, error, wake-up y ciclo de vida.
- Diseñar readiness Linux `epoll`/macOS `kqueue` aparte de completion Windows IOCP; no ocultar sus semánticas distintas bajo un evento que sugiera operación completada.
- Definir política para sockets, pipes y archivos regulares. No asumir que `epoll` admite archivos regulares.
- Diseñar handoff/reemplazo y recuperación de P para bloqueo, estrategia de workers auxiliares acotados cuando se requiera, cancelación/shutdown y seguimiento de operaciones pendientes; no crear workers ilimitados.

### 1.8. Revisión documental, riesgos y plan de validación
- Registrar diagnóstico de riesgos críticos/altos/medios/bajos y distinguir problemas de especificación de funcionalidades que aún no existen en código.
- Completar documentos de FASE 1 enumerados en la Parte XXI de `SPEC.md`, con decisiones, alternativas, costes de CPU/memoria, riesgos, límites y validación. No crear stubs.
- Añadir a la matriz de pruebas casos de panic, TLS/afinidad, overflow, tipos de I/O, handoff de P y sincronización; una prueba de estrés no demuestra ausencia de errores de concurrencia.
- Para código futuro, incluir pruebas unitarias, integración, errores (cada variante alcanzada) y concurrencia; usar fuzz/modelo con semilla fija y reproducible y convertir hallazgos en regresiones. Anotar cuándo herramientas externas (Miri/ThreadSanitizer/Loom) son pertinentes.
- Definir benchmarks reproducibles del runtime y una línea base de threads nativos de Rust antes de optimizar: `harness = false`, `Instant`, carga equivalente, calentamiento, mínimo 10 repeticiones, igual número de workers, mediana/p99/dispersión y metadatos del entorno. F1 no produce benchmark de runtime porque no hay runtime implementado.
- Ejecutar comprobaciones del crate en MSRV 1.85.0; registrar que build/test del scaffold no prueba comportamiento ni compatibilidad de Assembly aún inexistente.

Matriz de validación prevista (diseño F1; ejecución solo en la fase indicada):

| Área | Casos requeridos | Fase(s) |
|---|---|---|
| G-M-P/ownership | Cada transición y transición ilegal; ejecución única; colas; asociación M-P; wake-up; shutdown. Modelo secuencial con semilla reproducible más concurrencia. | F2, F4-F7, F12 |
| Stack/memoria | Alineación, guard fault aislado, reserva fallida, estabilidad/ownership/liberación; RSS/virtual/VMA y cargas progresivas dentro de recursos en F2. Overflow real sobre stack de G, depth, `println!`, locals grandes y reutilización si se aprueba un pool requieren F3/F10. | F2, F3, F10, F12 |
| Contexto/panic | Ida-vuelta, registros/FP control, red zone/alineación, trampoline, panic bajo unwind, payload, destructores y build abort aislado. | F3, F12 |
| TLS/afinidad | TLS observado por M y tras migración; tareas fijadas solo si se aprobara esa API; shutdown/destructores. | F4, F12 |
| Sincronización/canales | Errores por variante, waiters uno/muchos, cancelación, carrera wake-up/parking, orden, cierre, deadlock y modelo secuencial. | F5-F8, F12 |
| Syscall/FFI | Firma/ABI/fuente; valor de retorno y errno/sentinel; punteros, rangos, fallos y liberación. Test por cada binding incluido. | F2-F3, F9, F12 |
| I/O | Readiness reintentable en sockets/pipes; archivo regular como limitación o offload aprobado; eventos duplicados, cancelación, timeout, error y shutdown. | F9, F12 |
| Portabilidad | Build + pruebas reales de stack, context switch, scheduler y backend específico por SO/arquitectura. | F13 |

**Entregables:** diagnóstico de auditoría; arquitectura y diagramas; modelo de estados/ownership; política TLS/afinidad; estrategia de stack y context switching/unwind; decisión de syscalls/FFI; modelos readiness/completion y estrategia I/O; análisis de seguridad; plan de pruebas ampliado; documentos y ADR revisados.

**Salida obligatoria:** F1 no implementa código de runtime. Ningún código de F2 hasta que todos los entregables estén completos y las decisiones críticas —en especial ABI, unwind, TLS/afinidad, stack overflow/growth, syscalls, I/O y toolchain— estén resueltas o tengan limitaciones/alternativas/costes/validación registrados. F1 solo se cierra con el informe requerido, `scripts/check.sh` verde y aprobación humana explícita conforme a `agente_rules.d/10-fases.md`. Una aprobación clara de la fase en conversación basta; el agente registra su fecha y procedencia en el informe sin autocertificarla.

## Fase 2 — Rutinas y gestión de stacks

**Objetivo:** construir las unidades de ejecución y stacks seguros, todavía sin scheduler completo.

**Estado:** cerrada por aprobación explícita del usuario el 2026-11-14. La
prueba en proceso hijo del fallo de `munmap` durante `Drop`, la cobertura de
accounting concurrente, la repetición final de escala y el torneo de
transferencia de cachés están implementados y validados. Véase el
[informe de F2](./docs/phases/phase-2-report.md). El modelo de estados,
la exclusión de ejecución, el almacenamiento inicial de contexto, los datos de
planificación/bloqueo y la reserva individual con guard page están
implementados y probados. La ejecución sobre el stack, los registros de CPU
restaurables y el cambio de contexto pertenecen a F3 y no fueron criterios de
cierre de F2. Se midieron 1k/10k/100k/500k reservas y se compararon
experimentalmente mappings individuales y agrupados; estos últimos no redujeron
VMA con protección por slot. No se modificó el allocator de producción. 1M
queda fuera de los recursos VMA observados y se documenta como limitación, no
como criterio bloqueante. El diagnóstico y preflight de VMA de esta solicitud
son una ampliación posterior de F2. Se auditaron sus costes y la frecuencia de
snapshot; los resultados independientes están en el informe de rendimiento VMA.
Se añadieron pruebas de liberaciones durante snapshots y de asignación/liberación
concurrentes: el accounting se conserva conservador y la reconciliación permite
recuperar capacidad tras un rechazo. La escala final 1k–500k se volvió a medir
con la reconciliación; el benchmark sigue siendo serial, por lo que la
escalabilidad concurrente de throughput no está caracterizada. Dynamic Growable
Stack sigue siendo experimental/documental en ADR 002, y pool/reutilización no
están implementados como capacidades de producción. El pool/cache Go-inspired
solo existe como implementación experimental; no se introduce al allocator
Fixed Stack. En los experimentos Go-inspired el target predeterminado de refill
permanece en un slot para el presupuesto de
32 KiB; el target de dos slots es una configuración experimental y no modifica
el allocator ni los defaults de producción. El overflow
ejecutando código sobre el stack de una rutina sigue perteneciendo a F3; no se
bloquea F2 por ese criterio. Véase el addendum y los criterios pendientes en el
informe.

### 2.1. Modelo de rutina
- Implementar identificador único, estado, metadatos mínimos, almacenamiento
  estable del límite inicial de stack y slot para el stack pointer guardado,
  información de planificación/bloqueo y finalización. Los registros de CPU
  restaurables y el contexto inicial ejecutable son responsabilidad de F3.
- Hacer cumplir transiciones válidas; impedir ejecución concurrente duplicada, reencolado de `Dead` y liberación mientras haya referencias activas.
- Registrar entradas a `Runnable`, ejecuciones, yields, tiempos acumulados y
  razón/hora de bloqueos; exponer snapshots coherentes y limpiar los datos
  bloqueantes al despertar/retornar del syscall.
- Probar transiciones válidas/ilegales, modelo determinista seeded, overflow de
  contadores, finalización, bloqueo, fallos y contención de ownership.

### 2.2. Reserva y ciclo de vida de stacks Linux x86_64
- Implementar reserva de stack de direcciones estables; integrar APIs nativas solo a través de abstracciones documentadas.
- Implementar la estrategia escogida en F1 (mapeos individuales; slabs/pools
  solo si ADR y mediciones los justifican), incluyendo alineación y guard
  regions. F2 conserva la decisión de no reutilizar stacks ni tener free list.
- Añadir alineación y límites; implementar protección/guard pages donde sea viable y comprobar límites de stack.
- Implementar liberación segura y, solo después de validarla, reutilización/pool.
- Distinguir y reportar virtual reservado, comprometido y residente cuando pueda medirse.
- Leer el límite real `vm.max_map_count` y contar `/proc/self/maps`; aplicar
  preflight configurable con margen, registro interno serializado y errores
  explícitos cuando procfs no se pueda consultar. Los snapshots y estimaciones
  son orientativos, no garantías de reservas futuras.
- Probar stacks pequeños, overflow/guard page, no solapamiento, estabilidad,
  ownership y liberación. La prueba de recursión, locales grandes y
  formato/`println!` sobre una G se ejecuta tras tener el context switching real
  de F3; no se sustituye por pruebas sobre el stack del worker.
- Medir reservas individuales, VMA, RSS aproximada y bytes por G; los resultados
  actuales llegan a 500k stacks, pero no demuestran viabilidad a 1M ni fijan un
  tamaño operativo. No adoptar automáticamente 8/256 KiB.
- Si no existe un mecanismo de crecimiento completo validado, mantener tamaño fijo y documentar el fallo/overflow; no describir páginas bajo demanda como stack growing del runtime.
- Comparar experimentalmente mapeos individuales y agrupados en tiempo y VMA;
  la agrupación no redujo VMA con `mprotect` por slot. No se implementó slab ni
  se midió fragmentación/retención del allocator completo. La matriz de reservas
  llega a 500k, no a 1M. No modificar sysctl ni límites globales del SO.

### 2.3. Revisión de seguridad del subsistema
- Encapsular punteros y operaciones `unsafe`; documentar necesidad, invariantes, aliasing, propiedad, alineación y vida útil.
- Añadir pruebas de memoria, límites, agotamiento/error de reserva y liberación;
  evitar pánicos con entradas/estados malformados. La reutilización no existe
  por ADR 002 y no se simula; el overflow de rutina requiere F3.
- Mantener cada archivo de código en un máximo de 200 líneas físicas y dividir responsabilidades en módulos pequeños.

**Entregables:** gestor de rutinas, almacenamiento inicial de contexto, datos
de planificación/bloqueo y gestor de stacks funcionales en la plataforma
inicial; pruebas, benchmark y documentación de seguridad.

**Puerta (cumplida):** stacks con dirección estable, ownership verificable y
ninguna liberación prematura antes de F3. La aprobación humana y la verificación
de cierre constan en el informe F2.

## Fase 3 — Context Switching

**Objetivo:** guardar/restaurar contexto y cambiar entre stack del worker y stack de rutina en Linux x86_64.

### 3.1. Contrato e implementación x86_64
- Implementar la abstracción interna de contexto y la rutina Assembly mínima para guardar/restaurar registros requeridos y cambiar stack pointer.
- Crear el contexto inicial de G/trampoline y retorno al scheduler con ABI, alineación y registros documentados.
- Mantener Assembly aislado y no permitir transferencia de control sin actualizar el estado de la rutina.

**Alcance implementado:** ejecución one-shot en Linux x86_64 con retorno al
stack llamador y transición de estado protegida. No incluye yield/reanudación
ni integración del scheduler.

### 3.2. Panic, unwinding y frontera segura
- Implementar el trampoline por G y `catch_unwind` bajo unwind, registrar éxito/panic/fallo de runtime y volver al scheduler sin cruzar el límite Assembly.
- Definir y probar disposición del panic payload, destructores, recursos y política de tareas dependientes; documentar doble panic.
- Probar/configurar `panic = "abort"` por separado, sin afirmar captura ni continuidad del proceso.
- Probar que unwinding no cruce contextos ni frames Assembly de forma no soportada; documentar destrucción de valores y limitaciones.

**Alcance implementado:** la entrada `FnOnce + UnwindSafe` se captura dentro
del stack de rutina; devuelve el payload al llamador y marca la rutina
`Panicked`. La verificación ABI completa y la validación ampliada permanecen en
3.3/F12.

### 3.3. Verificación y línea base
- Probar cambios repetidos, retorno, registros preservados, alineación, integridad de stacks y coexistencia con llamadas Rust de prueba.
- Ejecutar pruebas de contexto y de seguridad; obtener benchmark inicial de cambio de contexto reproducible.

**Alcance implementado:** pruebas de 32 ejecuciones one-shot, stack/alineación,
llamadas Rust anidadas, registros callee-saved y control x87/MXCSR; benchmark
reproducible con diez muestras para dispatch/retorno frente a llamada directa.
No prueba reanudación del mismo contexto, migración ni el scheduler; la revisión
ABI completa permanece bajo F12.

**Entregables:** context switching real x86_64, contrato ABI, inventario de `unsafe`, pruebas y primera medición.

**Puerta:** no avanzar con corrupción de stack/contexto, retorno incorrecto, ABI no verificada o errores de seguridad.

## Fase 4 — Machines y Processors

**Objetivo:** ejecutar rutinas sobre un conjunto limitado de threads nativos y asociar Machines con Processors.

### 4.1. Processor
- Crear P con cola local y estados; hacer configurable la cantidad y definir el valor por defecto según CPUs lógicas si puede determinarse fiablemente.
- Definir propiedad temporal del P y reglas de asociación con M.

**Alcance implementado:** pool configurable de Processors, valor predeterminado
fallible basado en el paralelismo lógico reportado por el sistema, cola local
de rutinas `Runnable` y binding exclusivo al thread actual mediante guard RAII.
El binding por `ThreadId` es la frontera provisional hasta que F4.2 introduzca
la identidad explícita de Machine. No incluye workers ni dispatch.

### 4.2. Machine y worker
- Crear/registrar workers M con `std::thread`; implementar ciclo de vida, asociación/desasociación M-P, parada, join y manejo de errores.
- Distinguir bloqueo de G del bloqueo del thread M; diseñar liberación del P en operaciones bloqueantes y threads auxiliares cuando proceda.
- Registrar TLS y operaciones dependientes de thread; no asumir afinidad de una G a un thread.
- Implementar afinidad solo si F1 la aprobó; probar que G fijada no migra y que tareas migrables observan TLS por M. `std::thread` es la vía de administración de threads; no usar syscalls crudas de creación.

**Alcance implementado:** `MachineManager` inicia un worker por Processor con
`std::thread`, registra Machine/ThreadId en TLS, asocia P mediante el guard
exclusivo de F4.1 y expone snapshots de estado. Shutdown despierta, desasocia y
une todos los workers; fallo de startup revierte los ya iniciados. F1 no aprobó
afinidad de G, por lo que no se añade API de pinning. No se interceptan llamadas
bloqueantes de usuario ni se crean threads auxiliares; el offload requiere la
decisión y límites definidos en F9.

### 4.3. Ciclo mínimo de ejecución
- Integrar el dispatch de una G con el context switching, con estados consistentes antes y después de transferir control.
- Probar ejecución simultánea acotada, asociación M-P, apagado y errores de inicio/parada.

**Entregables:** Machine Manager, Processor Manager, rust-gmp-runtime/docs/benchmarks/results y pruebas concurrentes del ciclo de ejecución.

**Puerta:** número de M no proporcional al número de G; asociación y apagado sin pérdida, doble ejecución ni bloqueo oculto.

**Alcance implementado:** el transporte one-shot publica G y la envía a un
Machine explícitamente seleccionado; la política de selección queda fuera del
Machine Manager. El worker recibe el comando directo, adquiere el permiso
exclusivo antes de marcar M como `Running` y ejecuta la rutina una vez en su
stack propio. La cola local de P permanece como mecanismo de publicación y
consumo reservado a la integración del Scheduler; este dispatch directo no la
usa. El trampoline conserva el permiso hasta
que el switch vuelve al stack del worker; solo entonces G pasa a `Dead`, por lo
que nunca aparece terminada mientras aún se ejecuta en su stack. El resultado o
panic se entrega por `RoutineJoinHandle`. El apagado ordenado drena los comandos
aceptados antes de unir los workers; una tarea descartada por la salida
inesperada de un worker también recibe un error y no deja su handle bloqueado.
Las pruebas concurrentes comprueban exactamente una ejecución para 128, 1.000
y 10.000 G con 1, 2 y 4 M, las transiciones observables, P-M, panic y shutdown.
El benchmark `machine_dispatch_stabilized` conserva `machine_dispatch` histórico
sin cambios; mide 30 muestras, warm-up, orden rotativo, cargas no-op/CPU y
componentes aislados. Sigue sin haber yield/reanudación, scheduler general,
balanceo, offload de syscalls ni afinidad de G: no es aún un runtime M:N
completo.

## Fase 5 — Scheduler G-M-P

**Objetivo:** asignar, distribuir y despachar trabajo sin busy waiting.

**Estado por subfase:** F5.1, F5.2 y F5.3 cerradas e integradas en
`main`. F5.3 se integró mediante PR #30 (merge commit
`6ae042e2fd2a8033e6ef36259e86e4ab4357db74`). F5.4 —aceptación final y
benchmarks reproducibles— está en implementación en la rama
`phase/f5-4-acceptance-benchmarks`. El Scheduler mantiene el pump caller-driven;
no es un servicio autónomo en segundo plano.


### Fronteras y contratos obligatorios (puerta de entrada de F5)

Antes de crear/modificar código F5, el agente debe leer ADR 004, 008, 009 y
010, docs/scheduler.md y los contratos vigentes de Routine, Processor, Machine
y Runtime. Debe presentar mapa de dependencias, ownership y operaciones de
transición. Si requiere una dependencia inversa, autoridad duplicada o una
transición no definida, detenerse y proponer revisión/ADR antes de implementar.

- **Routine (G):** autoridad única sobre identidad, estado, contexto, stack,
  ciclo de vida, finalización y exclusión de ejecución. Solo sus operaciones
  controladas validan reclamaciones y transiciones. Scheduler no escribe estado
  interno ni manipula stacks/contextos.
- **Scheduler:** posee política de planificación: publica trabajo, selecciona G
  runnable y P, coordina reclamación mediante Routine y solicita dispatch. No
  crea/destruye G ni administra su ciclo de vida interno.
- **Processor (P):** posee colas locales y binding; ofrece publicación/consumo
  mecánicos. No decide política global, afinidad, fairness ni destino. Una
  entrada en cola no concede permiso para ejecutar G.
- **Machine (M):** administra el thread nativo y ejecuta trabajo recibido por
  transporte. No selecciona G/P ni implementa políticas de planificación.
- **Runtime:** conserva la composición M-P de F4/etapa 3. F5 no altera esa
  topología ni introduce asignación dinámica M-P sin decisión/ADR posterior.

Reglas obligatorias:

1. Solo Scheduler depende de interfaces de Routine, Processor y Machine/Runtime.
   Routine, Processor y Machine no dependen de Scheduler; Runtime compone sin
   absorber políticas.
2. No duplicar autoridad sobre estado, ownership o permiso de G. La reclamación
   debe validarse atómicamente por Routine; una G nunca se ejecuta en dos P/M.
   Entradas obsoletas o duplicadas se descartan sin ejecutar.
3. Las colas transportan referencias/handles/IDs; no adquieren ownership del
   ciclo de vida, stack, contexto ni finalización de G.
4. F5 planifica ejecución one-shot hasta finalización. No implementa yield_now,
   Running -> Runnable por cesión, Waiting, suspensión, reanudación, wake-up de
   G ni preemption: pertenecen a F6.
5. Parking/unparking de F5 duerme/despierta exclusivamente workers M ociosos;
   no cambia ni suspende el estado de G. Handoff por bloqueo de G queda fuera.
6. Locks de colas/metadatos nunca atraviesan dispatch, cambio de contexto o I/O.
   No introducir lock-free sin ADR y evidencia conforme al ADR 004.

Esta puerta es normativa: cualquier cambio que la contradiga se detiene antes
de tocar código.

### 5.1. Colas y publicación de trabajo
- Implementar primero Local Run Queue por P, Global Run Queue y cola de inyección con `Mutex`/sincronización convencional de `std`; definir política de overflow.
- Reducir contención global preservando invariantes de propiedad y orden definidos; no adoptar lock-free sin prueba.
- Mantener secciones críticas acotadas; no retener locks durante dispatch, cambio de contexto ni I/O. Yield/suspensión de G no se implementan en F5 (pertenecen a F6).

### 5.2. Selección, dispatch y balanceo
- Implementar selección de G runnable y P, reclamación validada por Routine,
  transición controlada a Running, dispatch one-shot y finalización. El alcance
  F5.2 entrega un pump finito caller-driven (`run_until_idle(max_dispatches)`),
  con dispatch concurrente acotado por Machines; no un loop autónomo permanente.
  No implementar retorno por yield ni bloqueo/suspensión de G.
- Buscar trabajo global cuando falte trabajo local; implementar balanceo y robo de cantidad controlada entre P, con sincronización segura.

### 5.3. Parking, wake-up y métricas iniciales
- Implementar parking/unparking solo de workers M ociosos, con notificación eficiente y sin polling activo. No suspender/reanudar G: parking de M no equivale a Waiting de G (F6).
- Evitar despertares perdidos, competencia constante por colas vacías y sleeps artificiales.
- Medir tamaño de colas, tareas por P, actividad y transiciones necesarias para diagnóstico.

### 5.4. Aceptación final, modelo secuencial y benchmarks reproducibles
- Construir un modelo secuencial de referencia con semilla fija que genere trazas reproducibles de admisión y dispatch por las fuentes local, injection, global y stealing. Comparar cada resultado observable con el modelo; verificar ejecución exactamente una vez, ausencia de pérdida/duplicación y drenaje final.
- Completar la matriz de aceptación de F5: FIFO/capacidades/overflow y recuperación del WorkItem; rotación de las cuatro fuentes; stealing acotado; reclamación concurrente de una misma G; publicación concurrente; carreras entre dispatch, admisión y shutdown; parking, wake-up y ausencia de wake-up perdido; workers inactivos sin polling; cancelación y cierre.
- Analizar fairness con la política de rotación actual. Documentar explícitamente que no se promete fairness global estricta ni preemption; no cambiar la política sin evidencia y revisión arquitectónica.
- Añadir benchmark específico del Scheduler, registrado en Cargo y sin crates externos. Medir admisión, dispatch y end-to-end; throughput, latencia por tarea y distribución por fuente/worker.
- Cubrir cargas baja/media/alta y escalas de 1, 2 y 4 workers. Preparar el trabajo fuera de la región cronometrada, calentar, ejecutar al menos diez repeticiones y conservar salida bruta, commit, rustc, CPU, kernel, governor, comandos, mediana, máximo observado y dispersión. Con diez muestras, el máximo se etiqueta como máximo observado y no como p99 robusto.
- Ejecutar el benchmark en Linux x86_64 con Rust 1.85.0 y recursos documentados. CI compila y ejecuta un smoke benchmark para validar el flujo; no convertir sus tiempos compartidos en afirmaciones de rendimiento. Conservar resultados de aceptación de una ejecución dedicada.
- Completar un informe de aceptación con matriz requisito/prueba/evidencia, resultados reales, límites, fairness, análisis de rendimiento y pendientes. No inventar resultados ni afirmar pruebas no ejecutadas.

**Entregables:** suite integral de aceptación F5, modelo secuencial determinista, benchmark reproducible del Scheduler, datos brutos e informe final de F5. No existe una F5.5; F6 comienza con yield/Waiting/suspensión/reanudación.

**Puerta:** todas las pruebas obligatorias y CI completo en verde; benchmark ejecutado y resultados reproducibles documentados; cero pérdidas/duplicados/doble ejecución; parking sin polling ni wake-up perdido; límites de fairness y del pump declarados; diff y documentación auditados. Cualquier criterio pendiente impide cerrar F5.4.

## Fase 6 — Yield, espera, wake-up y preemption

**Objetivo:** convertir la ejecución one-shot de F5 en ejecución stackful suspendible y reanudable, con cesión cooperativa, espera gestionada y límites de preemption explícitos. F6 reutiliza los estados, metadatos, leases y estructuras de planificación existentes; no reimplementa el Scheduler ni sus algoritmos de selección, colas, balanceo o Work Stealing.

**Punto de partida obligatorio de la auditoría del código:** en el estado auditado, `RoutineState` ya contiene `Runnable`, `Running`, `Waiting` y `Syscall`; `ExecutionPermit` ya expone transiciones como `yield_to_scheduler()`, `wait_for()` y `begin_syscall()`; `Routine::wake()` y `return_from_syscall()` cambian estado, pero no publican por sí mismos trabajo en el Scheduler. El backend de `src/context/switch.rs` realiza un cambio de contexto one-shot; `Routine::run_once()` rechaza contextos ya iniciados; el worker ejecuta un `DispatchTask` hasta completarlo y no tiene un ciclo de reanudación. `src/scheduler/preemption.rs` es actualmente un stub. Por tanto, esas APIs y estados son piezas reutilizables, no evidencia de suspensión/reanudación funcional.

**Reglas de alcance y ownership:**
- El stack y el contexto de una G suspendida conservan dirección y ownership estables durante toda su vida. Reanudar significa restaurar el mismo contexto guardado; nunca copiar, mover ni reconstruir un stack activo.
- Routine conserva el ownership del lease de stack. Scheduler solo publica/selecciona trabajo; Machine ejecuta y conserva el contexto nativo del worker; Processor coordina ejecución/colas. Ninguno de estos componentes adquiere políticas de allocator, cache, reclamación o liberación de stacks.
- La suspensión debe ocurrir desde un punto válido del context switch, no mediante el retorno de una closure `FnOnce` ni mediante una transición de estado aislada.
- No mantener locks de colas, metadatos, waiters ni recursos externos atravesando un yield/context switch. No ejecutar callbacks de usuario mientras se mantienen esos locks.
- Preservar las rutas y algoritmos existentes de F5: local queue, injection/global queue, selección, Work Stealing y parking de M. El parking de M sigue siendo distinto de Waiting de G.
- No introducir dependencias externas, syscalls crudas para crear threads, polling activo, sleeps artificiales ni afinidad artificial. Mantener Linux x86_64 y MSRV Rust 1.85.0 como plataforma/toolchain de aceptación actual.
- No implementar aquí Mutex/RWMutex/Semaphore/WaitGroup/Condvar, canales ni select (F7); timers ni timeouts temporizados completos (F8); ni Netpoller/readiness (F9). F6 define los contratos de suspensión y handoff que esas fases consumirán.
- Una llamada síncrona arbitraria de `std` no se vuelve suspendible automáticamente. El runtime solo puede gestionar operaciones que pasen por una API/adaptador explícito.

### 6.1. Yield, contexto reanudable y estado Waiting

**Objetivo:** implementar la suspensión cooperativa real de una G y su retorno posterior al mismo contexto.

- Diseñar y documentar el protocolo de contexto reanudable entre Routine, ExecutionPermit, Machine worker y Scheduler. Identificar explícitamente quién guarda/restaura registros, stack pointer, estado de ejecución y resultado de retorno.
- Extender el backend de contexto existente con una operación de ida/vuelta reanudable (suspend/resume o contrato equivalente) que permita abandonar una G y continuar después desde la instrucción posterior al yield/espera. Mantener el backend one-shot si sigue siendo necesario para compatibilidad; no fingir reanudación reutilizando `run_once()`.
- Integrar el cambio de contexto con el worker: al ceder una G, guardar su contexto, terminar la ocupación actual de la Machine por esa G y devolver el control al loop de ejecución; al seleccionarla de nuevo, restaurar el mismo contexto. Una G no puede estar simultáneamente en ejecución y en una cola.
- Implementar `yield_now` con transición validada `Running -> Runnable`, publicación exactamente una vez y retorno eventual al mismo punto de ejecución. La API debe fallar de forma definida si se invoca fuera del contexto de una G gestionada.
- Implementar `Waiting` como protocolo completo, no solo como cambio de enum: registro de la causa/espera, publicación de la condición de espera, suspensión del contexto y posterior reanudación.
- Definir un protocolo sin wake-up perdido entre registro del waiter, comprobación de condición, transición a Waiting y señalización. La condición y el estado deben coordinarse mediante un orden de sincronización demostrable; cubrir la carrera en que el wake-up llega antes, durante o después de la suspensión.
- Garantizar wake-up exactamente una vez y reclamación/publicación exactamente una vez. Resolver carreras entre múltiples despertadores, wake-up concurrente con cancelación, finalización y shutdown; las entradas obsoletas deben descartarse sin ejecutar una G terminada.
- Distinguir wake-up lógico (cambiar la condición/estado) de enqueue efectivo (hacer la G visible al Scheduler). No dejar que `Routine::wake()` reporte éxito si la G no puede volver a ser ejecutable/publicada bajo el protocolo definido.
- Definir la política para yield/wake cuando no hay P disponible, cuando el Scheduler está cerrando y cuando falla la publicación; ninguna transición puede dejar una G huérfana en Runnable o Waiting.
- No implementar timeout basado en reloj en esta subfase: especificar el punto de integración y la carrera con expiración para F8, sin añadir un timer ad hoc.
- Pruebas requeridas: reanudación del mismo contexto y stack; muchos ciclos yield/resume; yield con 1 y varios workers; migración de G entre Machines cuando el contrato TLS lo permita; wake antes/durante/después de suspensión; múltiples wake concurrentes; wake/cancel/shutdown concurrentes; ejecución exactamente una vez; ausencia de pérdida/duplicación; panic/finalización durante y después de reanudación; conservación/liberación del lease solo al terminar la G.
- Validar registros preservados, alineación ABI, integridad del stack y retorno al scheduler en cada cambio. No permitir unwind arbitrario a través del Assembly/context switch; aplicar el contrato de panic establecido en F1/F3.

**Entregables:** contexto stackful reanudable; integración real de yield y Waiting; protocolo de waiter/wake-up/publicación; pruebas de carreras y un informe de invariantes/ownership.

**Puerta 6.1:** una G puede ceder y reanudarse repetidamente desde el mismo contexto; Waiting libera la Machine para otras G; no existen wake-ups perdidos/duplicados, ejecuciones dobles, stacks movidos ni leases liberados prematuramente. Build, pruebas pertinentes y revisión de `unsafe`/Assembly deben pasar.

### 6.2. Bloqueo gestionado, handoff de P y llamadas externas

**Objetivo:** permitir que una G espere mediante operaciones explícitamente gestionadas sin retener innecesariamente la capacidad de ejecución del runtime, y definir límites verificables para código bloqueante externo.

- Implementar el contrato de bloqueo gestionado sobre el protocolo 6.1: una G pasa a Waiting/Syscall según la naturaleza de la operación, guarda su contexto y deja de ocupar la Machine mientras espera.
- Definir el handoff de P cuando una Machine entra en una operación externa potencialmente bloqueante: cuándo el P queda disponible para otra Machine, cómo se reasocia, cómo vuelve la G y cómo se evita exceder el número/capacidad de workers. No crear una Machine/thread por cada operación.
- Separar espera gestionada dentro del runtime de una syscall/función externa bloqueante. El estado `Syscall` existente no demuestra por sí solo handoff, recuperación de P ni reanudación.
- Definir una API/guard/adaptador explícito para delimitar llamadas externas bloqueantes. No intentar detectar mágicamente si una closure arbitraria o una función síncrona de `std` bloqueará.
- Para llamadas síncronas externas, documentar qué se ejecuta en el worker actual, qué requiere handoff/offload y qué no está soportado. La estrategia de I/O real basada en readiness/offload pertenece a F9; F6 no debe construir un Netpoller.
- Mantener acotados los workers auxiliares si el diseño requiere alguno; definir límites, saturación, errores, cancelación y shutdown. No permitir crecimiento ilimitado ni bloquear todos los Ps por operaciones externas.
- Definir el ciclo de vida de una operación pendiente: registro, entrada en bloqueo, resultado/error, señalización, retorno al scheduler, reanudación de G y liberación de recursos. Evitar que una finalización tardía despierte una G cancelada/terminada o acceda a su stack liberado.
- Asegurar que locks internos y leases de stack no se retienen de forma accidental durante la espera externa. El lease de stack permanece propiedad de Routine hasta finalización; la Machine/P no son propietarios del stack.
- No implementar en F6 primitivas públicas de sincronización, canales o select; F7 las implementará sobre el protocolo validado aquí. Proveer solo el mecanismo interno mínimo y las pruebas de contrato necesarias.
- Pruebas requeridas: G esperando no ocupa M; P se libera y vuelve a asignarse; otras G progresan mientras una llamada externa está bloqueada; recuperación correcta tras éxito/error/panic; saturación del mecanismo auxiliar; cancelación y shutdown con operaciones pendientes; finalización tardía; ausencia de doble wake-up, pérdida de P, fuga de worker o acceso a stack terminado.
- Medir el coste de handoff y el impacto en throughput/latencia con cargas comparables; registrar número de Machines/Processors activos, G bloqueadas, operaciones externas pendientes y tiempo de espera. No usar resultados de CI compartido como afirmaciones de rendimiento.

**Entregables:** protocolo de bloqueo gestionado y handoff de P; contrato/documentación de llamadas externas; pruebas de progreso, saturación, error y shutdown; métricas de diagnóstico.

**Puerta 6.2:** una espera gestionada no retiene M ni monopoliza P; el handoff/retorno es correcto y acotado; las llamadas externas tienen límites y comportamiento documentados; las pruebas de cancelación/shutdown y finalización tardía pasan. Las operaciones de I/O no implementadas quedan explícitamente diferidas a F9.

### 6.3. Preemption progresiva y puntos seguros

**Objetivo:** evitar que una G cooperativa monopolice indefinidamente un P dentro de los límites que puedan garantizarse de forma segura.

- Implementar primero preemption cooperativa: definir puntos seguros explícitos, condiciones para ceder, estado observable y retorno al Scheduler. No confundir `yield_now` voluntario con preemption solicitada por el runtime.
- Definir cómo se solicita una cesión, cómo se observa en una G en ejecución y cómo se garantiza que el punto seguro no interrumpa una sección crítica, una transición de ownership ni un context switch inconsistente.
- Establecer política de fairness y límites medibles para código que alcanza puntos seguros; documentar que una G que ejecuta código sin puntos seguros puede retrasar la cesión.
- No insertar checks en hot paths indiscriminadamente. Medir coste por punto seguro, latencia de cesión, distribución de tiempo por G y efecto en throughput antes de ampliar su frecuencia.
- Probar competencia entre G CPU-bound y G runnable, con 1 y varios Ps; verificar progreso de tareas cortas, ausencia de starvation observable bajo el contrato declarado y respuesta a shutdown.
- Analizar preemption asíncrona por separado, solo después de estabilizar la cooperativa. Antes de cualquier implementación, documentar ABI/señales/estado de registros, interrupción de código Rust, locks/allocators, red zones, stack alternativo, reentrancia, TLS, panic/unwind y riesgos de UB.
- La preemption asíncrona no se considera implementada por usar señales, timers o flags. No interrumpir arbitrariamente una G en una sección no segura; no afirmar garantías que no estén probadas para Linux x86_64.
- No usar `sleep` artificial, polling activo ni señales como sustituto de un protocolo de suspensión. No cambiar la política de colas/Work Stealing de F5 para simular fairness.
- Pruebas requeridas: fairness y latencia de cesión cooperativa; G CPU-bound frente a G de baja latencia; puntos seguros en estados permitidos/prohibidos; solicitud simultánea con yield, Waiting, panic y shutdown; verificación de invariantes de contexto y ausencia de interrupción insegura.
- Documentar explícitamente si la preemption asíncrona queda descartada, aplazada o limitada, con evidencia y criterio de reentrada; no es requisito para declarar implementada la preemption cooperativa.

**Entregables:** puntos seguros y preemption cooperativa probada; benchmark de coste/latencia; análisis de viabilidad y decisión documentada sobre preemption asíncrona.

**Puerta 6.3 / cierre de F6:** yield, suspensión/reanudación y bloqueo gestionado funcionan con pruebas concurrentes; una G bloqueada no ocupa M cuando usa primitivas gestionadas; no hay wake-up perdido/duplicado ni ejecución doble; la preemption cooperativa cumple el contrato y sus límites están documentados. La preemption asíncrona solo se incluye si cuenta con implementación y pruebas específicas; de lo contrario debe quedar declarada como no implementada. Completar informe F6 con archivos, comandos, resultados reales, rendimiento, memoria, revisión de `unsafe`, limitaciones y pendientes antes de iniciar F7.


## Fase 7 — Sincronización, canales y select

**Objetivo:** ofrecer primitivas propias que bloqueen G en vez de ocupar M cuando esperan.

### 7.1. Primitivas de sincronización
- Implementar Mutex, RWMutex, Semaphore, WaitGroup y Condition Variable en la ruta compatible con scheduler.
- Definir liberación/despertar, orden de espera, cancelación, errores, atomics y condiciones de carrera.
- No usar spinlocks por defecto; exigir evidencia de benchmarks antes de cualquier uso.

### 7.2. Canales no buffered y buffered
- Implementar ownership y estados del canal, send/receive, productores/consumidores y waiters.
- Sin buffer: rendezvous emisor/receptor y espera del emisor cuando no hay receptor.
- Con buffer: buffer circular eficiente, sin reasignaciones innecesarias.
- Implementar close, TrySend y TryReceive; definir rigurosamente cierre concurrente, operaciones posteriores y liberación.
- Suspender/reanudar G correctamente en todas las esperas.

### 7.3. Select
- Añadir espera sobre múltiples canales, recepción, envío, timeout y operaciones disponibles.
- Evitar registros duplicados y wake-up múltiple por una sola espera; definir limpieza de registros, carrera con cancelación y reglas de equidad/selección.

### 7.4. Validación concurrente
- Unit/integration/concurrency tests para primitivas, buffer, canales unbuffered, cierre, contendientes, cancelación, select y shutdown.
- Buscar interleavings de wake-up y operaciones simultáneas; ejecutar stress tests sin ocultar fallos.

**Entregables:** sistema funcional de sincronización, canales y select según contratos documentados.

**Puerta:** no hay despertares perdidos/duplicados, espera que bloquee indebidamente M ni acceso/liberación concurrente inválida.

## Fase 8 — Timer System

**Objetivo:** gestionar tiempo y despertar G sin un thread por timer.

### 8.1. Diseño y estructura
- Comparar binary heap, timer wheel y estructura jerárquica mediante costes y patrones previstos; registrar decisión antes de optimizar.
- Implementar Timer Manager centralizado con cola y asociación con scheduler.

### 8.2. API y concurrencia
- Implementar Sleep, timeout, deadline, temporizadores periódicos, cancelación y wake-up.
- Suspender G en Sleep sin ocupar worker; resolver carreras entre vencimiento, cancelación, cierre y wake-up.
- Integrar timeout con `select` y sincronización sin doble notificación.

### 8.3. Pruebas y medidas
- Probar expiración, tolerancias, cancelación, periodicidad, carga simultánea, apagado y carreras.
- Medir latencia, precisión observada, coste y memoria; no prometer precisión no medida.

**Entregables:** Timer System probado y benchmark reproducible.

## Fase 9 — Netpoller Linux

**Objetivo:** multiplexar I/O de red no bloqueante mediante `epoll` y FFI nativo.

### 9.1. Contrato de polling y FFI
- Definir modelo readiness separado del modelo completion: registro/operación, evento, finalización, asociación con G, cancelación, error, wake-up y ciclo de vida.
- Verificar ABI, tipos, firmas, flags y reglas de vida útil con referencias de Linux; aislar FFI y documentar cada llamada.
- Distinguir sockets/red de archivos y operaciones que Linux no multiplexa de la misma forma.
- Preferir `std` para threads/parking cuando sea suficiente; evaluar cada syscall (`epoll_*`, `futex`, memoria, señales) y registrar ABI libc/kernel, número, argumentos, clobbers y errores solo para las que se decida usar.

### 9.2. Implementación Linux
- Implementar backend `epoll`, registro/desregistro, loop de eventos y notificación de rutinas bloqueadas.
- Integrar timers/deadlines y cancelación, evitando polling activo.
- Liberar P mientras una G espera I/O; no confundir espera de G con M bloqueada.
- Tratar sockets y pipes readiness por separado de archivos regulares; epoll no será descrito como I/O asíncrono universal.
- Para operaciones de archivos que puedan bloquear, implementar/medir handoff y recuperación de P o offload con capacidad acotada; registrar operación pendiente, cancelación, error y shutdown. No crear un thread por operación.

### 9.3. Pruebas
- Probar registro, eliminación, readiness, error/cierre, timeout, múltiples conexiones, wake-up y shutdown.
- Usar I/O real en integración; documentar condiciones del entorno y las limitaciones de operaciones de archivos.
- Cubrir sockets, pipes y archivos regulares, bloqueos, cancelaciones y errores nativos; verificar que una operación bloqueante no paralice los demás Ps.

**Entregables:** Netpoller Linux funcional, pruebas de I/O y documentación de FFI.

**Puerta:** no declarar soporte de I/O generalizado más allá de los descriptores/casos probados.

## Fase 10 — Memory Manager

**Objetivo:** reducir costes medidos sin sacrificar ownership ni retener memoria innecesariamente.

### 10.1. Línea base y métricas
- Instrumentar asignaciones/liberaciones, fragmentación observable, memoria retenida y localidad con mediciones reproducibles.
- Diferenciar memoria virtual reservada, comprometida y residente; identificar mecanismos disponibles para medir RSS en la plataforma.

### 10.2. Reutilización y allocators internos
- Implementar slab para objetos pequeños/fijos solo donde el perfil lo justifique.
- Implementar arena para ciclos de vida comunes solo donde facilite liberación segura.
- Añadir object pools y stack pools con límites y retorno/liberación deterministas.
- No reemplazar allocator global de Rust sin justificación técnica, análisis de riesgos y benchmarks comparativos.
- No implementar GC; utilizar ownership, borrowing y RAII.

### 10.3. Pruebas y aceptación
- Probar límites, agotamiento, reutilización, liberación, concurrencia, fragmentación/retención y presión de memoria.
- Comparar con línea base antes de mantener cada optimización; eliminar complejidad que no demuestre beneficio.

**Entregables:** Memory Manager interno, métricas y comparativas de memoria.

## Fase 11 — Benchmarks y optimización basada en evidencia

**Objetivo:** detectar y mejorar cuellos de botella reales; no inventar objetivos ni resultados.

### 11.1. Metodología reproducible
- Definir hardware/OS/toolchain, comandos, calentamiento, repeticiones, variación, cargas equivalentes y datos crudos.
- Registrar diferencias semánticas y condiciones; no comparar cargas no equivalentes.

### 11.2. Matriz de comparación
- Comparar el runtime propio con threads nativos de Rust en cargas equivalentes:
  A) CPU pequeñas; B) espera; C) canales; D) mixtas; E) miles de tareas; F) red; G) carga sostenida.
- Medir spawn, ejecución, latencia de planificación, context switch, RAM por tarea/total, RSS, memoria virtual, CPU, throughput, escalabilidad, espera y contención.
- Nunca inventar resultados ni afirmar mejoras de rendimiento sin evidencia reproducible.

### 11.3. Métricas operativas completas
- Rutinas creadas/activas/bloqueadas/terminadas.
- Machines y Processors activos; tareas por P; tamaños de colas.
- Cambios de contexto, tiempo esperando y planificando.
- Memoria reservada/comprometida/residente si puede medirse.
- Asignaciones/liberaciones, CPU y throughput.

### 11.4. Optimizaciones
- Optimizar scheduler/colas, context switching, memoria, balanceo y contención según perfil.
- Revisar localidad, false sharing, asignaciones, copias, atomics, switching y consumo CPU.
- Evitar busy waiting y sincronización global innecesaria; volver a medir con el mismo protocolo.

**Entregables:** benchmarks ejecutables sin crates externos, resultados trazables e informe de optimización; no cifras objetivo ficticias.

## Fase 12 — Estabilización y aceptación Linux x86_64

**Objetivo:** revisar el sistema integrado y comprobar los criterios de runtime terminado.

### 12.1. Auditoría técnica
- Revisar invariantes de estado/colas, ciclo de vida, errores, shutdown y operaciones concurrentes durante shutdown.
- Revisar cada `unsafe`, FFI, ABI, puntero, alineación, ownership, vida útil, unwinding, TLS y migración entre Machines.
- Confirmar que no hay pánicos ante estados/entradas malformadas donde deban gestionarse errores.
- Verificar cero dependencias externas (también transitivas), toolchain y build reproducible; confirmar que `Cargo.lock` no se versiona salvo que exista una justificación concreta y aprobada.

### 12.2. Suite de pruebas
- Mantener unit, integration, stress, concurrency, memory, scheduler, stack, context-switch, channel, synchronization, timer e I/O tests.
- Escenarios concurrentes: creación/finalización simultánea, bloqueo/wake-up, Work Stealing, contención, cierre/cancelación, shutdown, errores/pánicos y presión de memoria.
- Añadir pruebas dirigidas de panic/unwind/abort y continuidad del scheduler; TLS por M, migración, afinidad y recursos fijados; stacks pequeños/overflow/guard/reutilización; sockets/pipes/archivos regulares y handoff; wake-up de múltiples consumidores y deadlocks. No inferir ausencia de bugs concurrentes solo por pasar stress.
- Ejecutar escalas progresivas de 1.000, 10.000, 100.000 y 500.000; intentar 1.000.000 solo si los límites del entorno lo permiten. Para cada escala registrar RAM/RSS, memoria virtual, CPU, VMA/mapeos, tiempo de creación, planificación y finalización, y fallos de asignación. Informar el tamaño realmente probado y los límites existentes de `vm.max_map_count` y memoria virtual; no modificar parámetros globales del SO. Crear un millón de estructuras no demuestra un millón de rutinas ejecutables.

### 12.3. API, documentación y ejemplos
- Cerrar API idiomática: `Runtime::new`, `Runtime::builder`, `Runtime::spawn`, `Runtime::wait`, `Runtime::shutdown`, `spawn`, `yield_now`, `sleep`, `timeout`, `channel`, `send`, `recv`, `select`, `mutex`, `rwmutex`, `semaphore`, `wait_group`.
- Definir `Send`/`'static` cuando proceda y firmas compatibles con ownership; documentar errores, cierre, panic y garantías.
- No prometer suspensión automática de cualquier función bloqueante de `std`; documentar estrategia para syscalls, threads auxiliares y adaptadores.
- Completar ejemplos ejecutables de uso básico, muchas rutinas, canales, sincronización, timers y networking; documentar arquitectura, modelo G-M-P, scheduler, execution engine, context switching, stacks, memoria, sincronización, canales, timers, networking, plataformas, seguridad, rendimiento y metodología benchmark.

### 12.4. Puerta de aceptación
- Confirmar ejecución stackful real, contexto individual, suspensión/reanudación y migración segura probada.
- Confirmar GMP, colas locales/globales, Work Stealing, balanceo, parking/unparking; stacks protegidos/estables y liberación segura.
- Confirmar canales/select y primitivas de sincronización especificadas, timers y Netpoller Linux.
- Confirmar pruebas de estrés/concurrencia, ausencia de corrupción de stacks y ausencia de data races conocidas; describir alcance y herramientas utilizadas, sin declarar una prueba que no se ejecutó.
- Confirmar métricas y benchmarks reproducibles, seguridad/límites documentados y reportes completos.
- Generar informe final con limitaciones, trabajo pendiente y plataformas realmente compiladas/probadas.

**Entregable:** versión estable solo para el alcance validado en Linux x86_64. Cualquier criterio pendiente impide declarar terminado el runtime.

## Fase 13 — Portabilidad progresiva posterior

Esta fase empieza únicamente tras estabilizar el backend inicial y mantiene interfaces independientes de SO/arquitectura. Cada destino es un subproyecto con revisión de ABI, compilación y pruebas propias; no hereda soporte por compartir código.

### 13.1. Linux AArch64
- Implementar context switching/Assembly y ABI AArch64; validar registros, alineación, stack, memoria virtual, protección, threads y polling.
- Compilar y ejecutar suite pertinente antes de anunciar compatibilidad.

### 13.2. macOS x86_64 y AArch64
- Implementar abstracciones nativas para memoria/protección, context switching, threads, wake-up y `kqueue`.
- Validar por separado cada arquitectura y sus contratos FFI, pruebas y límites.

### 13.3. Windows x86_64
- Implementar memoria/protección, threads, context switching y polling mediante IOCP; probar ABI y ciclos de vida nativos.

### 13.4. Windows AArch64 (viabilidad)
- Investigar viabilidad, requisitos de ABI y APIs antes de comprometer implementación; registrar decisión, alternativas y coste.
- Si se implementa, compilar y probar como plataforma independiente; si no, documentar explícitamente la limitación.

**Regla de salida por destino:** no afirmar compatibilidad hasta compilar y ejecutar pruebas representativas en esa plataforma, incluidos context switch, stack, scheduler y polling aplicable.

## Fase 14 — Evaluación futura de scopes (optativa)

Esta fase solo puede comenzar después de F12. No forma parte de la API inicial ni bloquea la aceptación Linux x86_64. F13 no es requisito: scopes se evalúa primero para el backend estable que ya haya superado F12.

**Objetivo:** determinar si es posible ofrecer una API de tareas con lifetimes acotados, inspirada en `std::thread::scope`, sin permitir que referencias prestadas sobrevivan al scope.

### 14.1. Contrato y prueba de seguridad
- Definir alcance de hijos, spawn anidado, join implícito, resultado/propagación de panics, cancelación, errores de spawn y comportamiento ante deadlock.
- Probar que el scope no retorna hasta que todas las rutinas hijas hayan terminado y que ninguna operación pendiente, waiter, callback, stack o referencia prestada pueda acceder a los datos después del retorno.
- Especificar cómo se limita la vida útil en la API Rust estable; revisar cada uso necesario de `unsafe` y demostrar ownership, aliasing y sincronización.

### 14.2. Decisión y validación
- Comparar una API scoped con la API inicial `Send + 'static`; registrar complejidad, restricciones de concurrencia y compatibilidad en un ADR antes de implementar.
- Construir pruebas de compilación/contrato para referencias prestadas, hijos anidados, panic, cancelación y shutdown, además de pruebas concurrentes de terminación.
- Si no puede demostrarse la garantía sin `unsafe` no probado o restricciones incompatibles con el runtime, cerrar la fase documentando que scopes no se implementan.

**Módulos y archivos esperados:** ADR nuevo en `docs/decisions/`; solo si la decisión aprueba implementación, cambios mínimos en la API de runtime y sus pruebas. No crear un módulo artificial ni placeholders.

**Dependencias internas:** runtime, ciclo de vida y shutdown de F4/F12; finalización de rutinas de F2/F3; scheduler y wake-up de F5/F6; cancelación y sincronización de F7. No iniciar hasta que esos contratos estén implementados y probados.

**Riesgos:** referencias que escapan por tareas hijas/operaciones pendientes; deadlocks al esperar; panics que interrumpan el join; complejidad `unsafe` que debilite la API. La seguridad de memoria prima sobre la disponibilidad de la característica.

**Puerta de salida:** ADR aceptado con garantías verificables y pruebas de lifetime/concurrencia; o decisión documentada de no implementar. Nunca exponer una API scoped si la terminación de todas las tareas hijas no está garantizada.

## Mapa de arquitectura y entrega gradual

La estructura de carpetas es una arquitectura objetivo, no una orden de crear archivos vacíos. Crear cada módulo al iniciar su fase; las interfaces vacías no cuentan como funcionalidad.

| Fase | Áreas y archivos objetivo |
|---|---|
| F1 | `Cargo.toml`, `rust-toolchain.toml`, `README.md`, `LICENSE-APACHE`, `LICENSE-MIT`; `SPEC.md`, `PHASES.md`, 14 documentos técnicos, `docs/phases/phase-1-report.md`, seis ADR y `docs/benchmarks/methodology.md`. Titular del aviso de copyright MIT: KEVINS YESID VEGA MARMOLEJO. No se versiona `Cargo.lock` para esta biblioteca sin dependencias. |
| F2 | `src/routine/{mod.rs,routine.rs,state.rs,id.rs,lifecycle.rs,metadata.rs}`; `src/stack/{mod.rs,stack.rs,allocator.rs,protection.rs}`. |
| F3 | `src/context/{mod.rs,context.rs,switch.rs,arch/mod.rs,arch/x86_64.rs}`; `src/ffi/{mod.rs,memory.rs,os.rs}` y `src/platform/{mod.rs,arch.rs,syscall.rs}` según contratos realmente requeridos. |
| F4 | `src/processor/{mod.rs,processor.rs,local_queue.rs,processor_pool.rs}`; `src/machine/{mod.rs,machine.rs,worker.rs,thread_manager.rs}`; `src/runtime/{mod.rs,runtime.rs,builder.rs,lifecycle.rs,shutdown.rs}`; `src/config.rs`, `src/error.rs`, `src/platform/{thread.rs,atomic.rs}`. |
| F5 | `src/scheduler/{mod.rs,scheduler.rs,dispatch.rs,balance.rs,work_stealing.rs,parking.rs}`; `src/queue/{mod.rs,global.rs,local.rs,injection.rs,overflow.rs}`. |
| F6 | `src/scheduler/preemption.rs`; integración de `src/routine/` y `src/machine/`; actualizar `docs/scheduler.md`, `docs/gmp-model.md`, `docs/security.md`. |
| F7 | `src/sync/{mod.rs,mutex.rs,rwmutex.rs,semaphore.rs,wait_group.rs,condvar.rs}`; `src/channel/{mod.rs,channel.rs,buffer.rs,sender.rs,receiver.rs,waiter.rs,select.rs}`. |
| F8 | `src/timer/{mod.rs,timer.rs,wheel.rs,timer_queue.rs}`; documentar estructura escogida en `docs/timers.md`. |
| F9 | `src/netpoll/{mod.rs,poller.rs,registration.rs,platform/mod.rs,platform/linux.rs}`; `src/platform/linux/{mod.rs,memory.rs,netpoll.rs,thread.rs}`; `src/ffi/threads.rs`; documentar en `docs/networking.md`. |
| F10 | `src/memory/{mod.rs,allocator.rs,arena.rs,slab.rs,metrics.rs}`; `src/stack/pool.rs` y `src/stack/growth.rs` cuando estén implementados y probados. |
| F11 | `src/metrics/{mod.rs,runtime_stats.rs,scheduler_stats.rs,memory_stats.rs}`; `benches/{spawn.rs,scheduler.rs,context_switch.rs,channels.rs,memory.rs,throughput.rs}`; `docs/performance.md`, `docs/benchmarks/methodology.md`. |
| F12 | `src/lib.rs`; `examples/{basic.rs,many_routines.rs,channels.rs,synchronization.rs,timers.rs,networking.rs}`; `tests/{scheduler_tests.rs,routine_tests.rs,channel_tests.rs,synchronization_tests.rs,stack_tests.rs,context_tests.rs,stress_tests.rs}`; completar documentación pública y revisión integral. |
| F13 | `src/context/arch/aarch64.rs`; `src/netpoll/platform/{macos.rs,windows.rs}`; `src/platform/{arch.rs,syscall.rs,linux/{mod.rs,memory.rs,netpoll.rs,thread.rs},macos/mod.rs,windows/mod.rs}`; documentación y pruebas específicas de cada destino. |

Cada archivo de la arquitectura objetivo debe justificarse por una responsabilidad real. Si una responsabilidad cambia, actualizar la documentación/ADR correspondiente sin duplicar módulos ni declarar capacidades no implementadas.

## Matriz de trazabilidad de la especificación

| Especificación | Cobertura principal |
|---|---|
| Parte I, §§1–3: visión, runtime M:N stackful y objetivos obligatorios | F1, F2–F10, F12; prohibiciones en reglas transversales. |
| Parte II, §§4–5: cero dependencias y tecnologías permitidas | F1.1, F3, F9, F12.1; se mantiene en todas las fases. |
| Parte III, §§6–7: G-M-P y arquitectura lógica | F1.2–F1.6, F4–F6; diagramas y documentación de F1. |
| Parte IV, §§8–11: Runtime Core, Scheduler, gestor de rutinas y Machine Managers | F1.2–F1.3, F2, F4–F6. |
| Parte V, §§12–15: stacks, context switching, FFI/Assembly y preemption | F1.4–F1.5, F2–F3, F6, F9. |
| Parte VI, §§16–18: sincronización, canales y select | F7. |
| Parte VII, §§19–20: timers y netpoller | F8–F9. |
| Parte VIII, §21: Memory Manager | F1.4, F10–F11. |
| Parte IX, §22: plataformas iniciales y futuras | F1.5, F9, F12–F13. |
| Parte X, §23: arquitectura de carpetas y responsabilidades | Mapa de arquitectura; archivos creados incrementalmente. |
| Parte XI, §24: Cargo, perfiles y política de panic | F1.1, F3.2, F12.1. |
| Parte XII, §25: modelo de seguridad Rust, `unsafe`, migración y TLS | F1.3–F1.5, F2.3, F3.2, F4.2, F12.1. |
| Parte XIII, §26: optimización y métricas obligatorias | F5.3, F10, F11. |
| Parte XIV, §27: fases de desarrollo originales | F1–F12 preservan la secuencia; F13 explicita destinos posteriores. |
| Parte XV, §28: pruebas y cargas de 1k a 1M | F2–F10 por subsistema; F12.2 para escalas y escenarios integrados. |
| Parte XVI, §29: comparación de rendimiento | F11.1–F11.4. |
| Parte XVII, §30: API pública y límites de blocking | F1.6, F6.2, F12.3. |
| Parte XVIII, §§31–33: normas, procedimiento por módulo e informe de fase | Reglas transversales y formato de salida de cada fase. |
| Parte XIX, §34: criterios de runtime terminado | F12.4; puertas previas evitan posponer defectos críticos. |
| Parte XX, §35: primera entrega exclusivamente de F1 y advertencias | Puerta de F1; F1.4–F1.6; límites documentados para TLS, bloqueos y preemption. |
| Parte XXI, §§36–45: auditoría, TLS, panic, syscalls, stacks, colas, I/O, docs y pruebas | Hallazgos de auditoría; F1.1–F1.8; F2–F5, F9, F12; nuevos documentos técnicos y ADR. |
| Parte XXII: organización, MSRV, slabs, métricas/escalabilidad y scopes futuros | F1.1, F1.4, F2.2, F10, F12.2, F14. |

## Formato del informe de cierre de fase

```text
PHASE REPORT
1. Phase:
2. Objectives:
3. Architecture:
4. Files created:
5. Files modified:
6. Features implemented:
7. Tests executed:
8. Test results:
9. Memory considerations:
10. Performance considerations:
11. Safety review:
12. Known limitations:
13. Pending work:
14. Next phase:
```

## Restricción transversal del roadmap: independencia de stack backends

Esta restricción aplica a todas las fases actuales y futuras; no es una tarea
opcional ni una optimización diferible.

1. Scheduler solo planifica y distribuye trabajo. No administra stacks,
   allocators, caches ni políticas de reclamación.
2. Machine administra workers y ejecución, nunca memoria de stacks.
3. Processor coordina ejecución y colas, nunca asignación, cache, reciclaje o
   liberación de stacks.
4. Routine conserva el ownership del lease durante su ciclo de vida.
5. Fixed Stack mantiene intactas sus asignaciones individuales, mappings,
   guard pages, VMA admission/preflight, accounting y release.
6. Go-inspired mantiene intactos spans, slots, pools, caches locales,
   accounting, sincronización y release.
7. La interfaz común solo solicita un stack, consulta límites validados y
   transporta el lease nativo. No comparte implementaciones ni políticas.
8. Las caches locales pertenecen al backend que las implementa. El adaptador
   mantiene caches por hilo nativo y usa allocate_cached()/release_to_cache().
   Los leases migrados vuelven a la cache del hilo que los libera, sin afinidad
   ni restricciones de work stealing. Si falla la ruta local, se usa el
   Drop/pool global nativo.
9. Prohibido introducir locks, allocations, cache lookups o backend dispatch en
   context-switch/dispatch hot paths sin mediciones comparables que demuestren
   necesidad y beneficio.
10. Ninguna fase puede alterar garantías de F3/F4 ni degradar los benchmarks
    originales de cualquiera de los motores.

**Puerta de salida:** ambos motores siguen siendo seleccionables, mantienen sus
tests y benchmarks nativos, superan conformance tests comunes y se comparan con
cargas y condiciones equivalentes. Todo tercer backend debe poder integrarse
sin cambios en Scheduler, Machine, Processor ni en los motores existentes.

La especificación normativa está en la Parte XXIII de `SPEC.md`, las reglas
operativas en `agente_rules.d/55-stack-backends.md` y la guía técnica en
`docs/architecture/stack-backend-integration.md`.


---

# Arquitectura modular del workspace: `core-runtime`, `actors`, `web` y `cloud`

**Estado:** objetivo arquitectónico aprobado para planificación; no implica que los crates ni sus APIs estén implementados. Esta sección amplía el roadmap F1–F14 sin declarar cerradas fases previas ni alterar sus puertas de aceptación.

## 1. Principios no negociables

1. **API síncrona para el usuario:** ninguna API pública requiere `async fn`, `Future`, `.await`, executor externo ni macros async. Las operaciones que esperan bloquean cooperativamente la rutina stackful actual y devuelven el control al scheduler; no deben bloquear una Machine cuando existe una primitiva gestionada equivalente.
2. **Dependencias cero:** solo Rust `std`, `core`, `alloc`, Assembly/FFI mínimo y APIs/primitivas nativas del SO. Cero dependencias directas o transitivas en runtime, pruebas y benchmarks. No introducir `libc`, Tokio, Axum, Crossbeam, Serde, runtimes, frameworks ni crates de serialización.
3. **Capas optativas y unidireccionales:** importar un crate no arrastra crates superiores. Las dependencias internas permitidas son exactamente las del grafo siguiente.
4. **Sin coste de capas no utilizadas:** `core-runtime` no compila ni enlaza código de actores, HTTP o clúster. Las features son opt-in y no cambian el comportamiento predeterminado.
5. **Un solo motor:** `core-runtime` conserva el scheduler G-M-P, stacks stackful, reactor y primitivas fundamentales. Las capas superiores componen esas APIs; no crean schedulers, pools de threads, allocators ni reactors paralelos.
6. **Síncrono no significa bloquear el SO:** `recv`, `sleep`, accept/read/write y espera de RPC deben aparcar la G y reanudarla mediante scheduler/reactor. El contrato debe distinguir espera cooperativa de operaciones explícitamente bloqueantes que requieren handoff controlado.
7. **No prometer garantías no implementadas:** compatibilidad de plataforma, seguridad de unwind, cancelación, backpressure, orden de mensajes, garantías de entrega y recuperación distribuida requieren pruebas y contratos explícitos.

## 2. Cargo Workspace y grafo de dependencias

Estructura objetivo:

```text
/
├── Cargo.toml                 # [workspace], resolver = "2"
├── crates/
│   ├── core-runtime/
│   │   ├── Cargo.toml
│   │   └── src/
│   ├── actors/
│   │   ├── Cargo.toml
│   │   └── src/
│   ├── web/
│   │   ├── Cargo.toml
│   │   └── src/
│   └── cloud/
│       ├── Cargo.toml
│       └── src/
├── tests/                     # solo harness/documentación si aplica
└── docs/
    ├── architecture/
    ├── decisions/
    └── benchmarks/
```

El paquete actual `rust-gmp-runtime` se migrará a `crates/core-runtime` como paquete `core-runtime` (nombre de biblioteca Rust: `core_runtime`). La migración debe preservar la API pública acordada o documentar una transición de compatibilidad; no se deben mantener dos motores. La raíz será un workspace virtual o contendrá únicamente configuración compartida. No crear un crate fachada que fuerce a instalar capas opcionales.

Grafo normativo:

```text
                  ┌──────────────┐
                  │ core-runtime │
                  └──────┬───────┘
                         │
              ┌──────────┼──────────┐
              │          │          │
              ▼          ▼          ▼
           actors       web       cloud
                                  ▲
                                  ┆
                       feature opcional
                         cloud/actors
                                  ┆
                                actors
```

Formalmente:

- `core-runtime`: ninguna dependencia interna.
- `actors` → `core-runtime`, y ninguna otra.
- `web` → `core-runtime`, y ninguna otra.
- `cloud` → `core-runtime`; `actors` solo como dependencia opcional activada por `cloud/actors`.
- Prohibido: `core-runtime` → cualquier capa; `actors` → `web/cloud`; `web` → `actors/cloud`; `cloud` → `web`; ciclos de cualquier tipo.

Manifests objetivo (sin versiones de crates externos):

```toml
# Cargo.toml (raíz)
[workspace]
members = [
  "crates/core-runtime",
  "crates/actors",
  "crates/web",
  "crates/cloud",
]
resolver = "2"

[workspace.package]
edition = "2024"
rust-version = "1.85"
license = "MIT OR Apache-2.0"

# crates/actors/Cargo.toml
[dependencies]
core-runtime = { path = "../core-runtime" }

# crates/web/Cargo.toml
[dependencies]
core-runtime = { path = "../core-runtime" }

# crates/cloud/Cargo.toml
[features]
default = []
actors = ["dep:actors"]

[dependencies]
core-runtime = { path = "../core-runtime" }
actors = { path = "../actors", optional = true }
```

No declarar `actors` en `cloud` como dependencia no opcional. No activar features por defecto. En CI verificar `cargo tree -e normal,build,dev`, `cargo tree -e features` y manifests para asegurar que cada combinación selecciona únicamente sus crates previstos y que no aparece ningún paquete de terceros. Los ejemplos y tests de integración deben estar separados por crate/feature para que un test de `core-runtime` no active accidentalmente `actors`, `web` o `cloud`.

## 3. Contratos de cada crate

### 3.1 `core-runtime` — motor puro G-M-P

Responsabilidad exclusiva: rutinas stackful, workers/Processors, scheduler, sincronización cooperativa, canales base, timers, I/O readiness/completion según plataforma y ciclo de vida.

API pública mínima objetivo (nombres sujetos a revisión de F12.3):

```rust
pub fn spawn<F, T>(f: F) -> JoinHandle<T>
where F: FnOnce() -> T + Send + 'static, T: Send + 'static;

pub fn yield_now();
pub fn sleep(duration: Duration);

pub mod chan {
    pub fn channel<T>() -> (Sender<T>, Receiver<T>);
    // send/recv y cierre con semántica síncrona/cooperativa documentada
}

pub mod net {
    pub struct TcpListener { /* opaque */ }
    pub struct TcpStream { /* opaque */ }
    impl TcpListener {
        pub fn bind(addr: SocketAddr) -> io::Result<Self>;
        pub fn accept(&self) -> io::Result<(TcpStream, SocketAddr)>;
    }
    // read/write, connect y shutdown con espera cooperativa
}
```

Reglas:
- `spawn` ejecuta closures síncronas en G stackful. No crea un thread del SO por rutina.
- `yield_now` cede la G actual; llamada desde fuera de una G debe tener comportamiento definido (error/no-op explícito), nunca comportamiento implícito.
- `sleep` registra un timer y aparca la G; no hace `std::thread::sleep` dentro del worker.
- `chan` es el canal fundamental de sincronización. Debe definir bounded/unbounded, cierre, ownership, fairness, wake-up exactamente una vez y comportamiento de envío/recepción tras cierre.
- `net` ofrece fachada secuencial síncrona. La espera se integra con el reactor; readiness de `epoll/kqueue` y completion de IOCP no se deben fingir como una sola abstracción. El soporte real de cada OS se declara por target.
- No contiene tipos `Pid`, `Mailbox`, HTTP, RPC, framing, discovery ni gossip.
- Un consumidor de solo `core-runtime` no compila código ni habilita features de las otras capas.

### 3.2 `actors` — actores locales y supervisión OTP

Depende exclusivamente de `core-runtime`. Cada actor es una G stackful con identidad estable y mailbox propia. No expone memoria compartida mutable como mecanismo de mensajería.

API mínima prevista:

```rust
pub struct Pid { /* identity + local route */ }
pub struct Mailbox<T> { /* opaque */ }
pub struct ActorContext { /* opaque */ }
pub trait Actor: Send + 'static {
    type Message: Send + 'static;
    fn receive(&mut self, ctx: &mut ActorContext, message: Self::Message);
}
pub fn spawn_actor<A: Actor>(actor: A) -> Pid;
impl<T> Mailbox<T> {
    pub fn send(&self, message: T) -> Result<(), SendError<T>>;
    pub fn recv(&self) -> Result<T, RecvError>;
    pub fn recv_timeout(&self, timeout: Duration) -> Result<T, RecvTimeoutError>;
    pub fn select(/* receptores/casos */) -> SelectResult;
}
pub fn call<Req, Resp>(pid: &Pid, request: Req, timeout: Duration)
    -> Result<Resp, CallError>;
```

Contrato semántico:
- `send` es enqueue no bloqueante respecto del emisor cuando hay capacidad; no es una función `async`. Si el mailbox es bounded y está lleno, el resultado/backpressure debe ser explícito (o una variante `send_wait` cooperativa).
- `recv`, `recv_timeout` y `select` aparcan cooperativamente la G receptora, no el worker. `select` debe registrar y retirar waiters de forma atómica, resolver carreras entre mensaje/cierre/timeout y garantizar una sola selección.
- `call` correlaciona request-response, timeout, cancelación y respuesta tardía; debe evitar retener referencias al stack del caller después de timeout.
- `Pid` no expone referencias mutables al estado interno del actor. El estado se modifica exclusivamente dentro de la G del actor.
- Definir orden FIFO por mailbox, orden entre productores, límites, overflow, cierre y política de mensajes descartados al terminar/reiniciar.
- `Link` y `Monitor` son contratos distintos: link propaga señales de terminación según política; monitor notifica al observador sin propagar fallo.

**Aislamiento de panic:** el trampoline del actor captura `panic` dentro de su propio stack mediante `std::panic::catch_unwind` bajo perfil `panic = "unwind"`; no se permite que unwind cruce el context switch ni Assembly. El runtime registra el motivo, ejecuta destructores del estado/mensajes que correspondan exactamente una vez y devuelve el stack al backend/pool solo después de que ningún frame, join, monitor ni waiter pueda referenciarlo. Debe definirse el tratamiento de payloads no `Send`, doble panic durante `Drop`, destructores que panican, panic=abort y recursos parcialmente destruidos. `catch_unwind` no convierte un proceso con `panic=abort` en recuperable ni garantiza por sí solo seguridad de memoria. Si un destructor panica durante unwinding, la política debe evitar un segundo unwind no controlado; documentar qué se aborta y qué puede recuperarse.

**Supervisión:** implementar árboles y estrategias `OneForOne`, `OneForAll`, `RestForOne`; políticas configurables de intensidad de reinicio (máximo de reinicios/ventana), backoff acotado, orden de parada, reinicio y propagación de exit reason. Evitar reinicios infinitos y tormentas de reinicio. El supervisor no debe crear un scheduler ni workers propios.

**Transporte desacoplado:** definir traits de extensión neutrales a `cloud` (por ejemplo `ActorTransport`, `RemotePid`/resolver y codec contract). Los traits no conocen sockets, protocolo cloud ni implementación concreta. La capa local debe funcionar completamente sin feature ni crate cloud. El diseño del trait debe evitar tipos asociados que filtren detalles de transporte y definir fallos de entrega/timeouts.

### 3.3 `web` — framework HTTP síncrono

Depende exclusivamente de `core-runtime`; no obliga a importar actores.

API y módulos mínimos previstos:
- `Server`/builder que acepta `core_runtime::net::TcpListener` o dirección/configuración.
- Una G stackful por conexión (o política configurable de concurrencia por conexión), con límites y backpressure explícitos.
- Parser HTTP/1.1 incremental en Rust puro: request line, headers, body framing, límites de tamaño, timeouts, keep-alive, manejo de errores y protección ante request smuggling.
- WebSocket handshake, framing, masking, control frames, close handshake y límites; validar protocolo y estados.
- `State<T>`, `FromRequest`, `Path<T>`, `Json<T>` propio, handlers síncronos y middlewares/layers.
- `Json` debe declarar su estrategia de parse/encode sin Serde ni crates externos; no asumir soporte genérico automático sin implementar traits propios.
- Estado compartido requiere Sync/atomics/locks explícitos y documentados. Un usuario puede pasar `Pid` en `State<Pid>` si depende también de `actors`, pero `web` no depende de `actors`.
- El parser no debe ejecutar handlers bajo locks internos ni bloquear la Machine en I/O.
- Limitar conexiones, headers, body, frames, buffers y tiempo de inactividad; medir asignaciones por request y backpressure.

### 3.4 `cloud` — transporte y servicios de clúster

Dependencia base: solo `core-runtime`. Con `features = ["actors"]`, integra opcionalmente el transporte de `actors`.

API mínima prevista:
- `NodeId`, `NodeConfig`, `Node`, `Peer`, `RpcClient`, `RpcServer`, `ServiceRegistry`.
- Traits `Encode` y `Decode` propios, con contratos deterministas, versionados, límites de longitud, validación de entrada y errores; no depender de Serde/bincode.
- Framing binario con longitud, versión, tipo de frame, flags/request-id y límites máximos. Rechazar longitudes desbordadas, frames truncados, versiones desconocidas y payloads inválidos antes de asignar memoria descontroladamente.
- RPC request-response síncrono sobre rutinas stackful: timeout, correlación, cancelación best-effort, errores remotos y límites de concurrencia.
- Mensajería entre nodos sin actores: envelope propio y API explícita de servicio/endpoint.
- Discovery mediante configuración estática inicial y un trait de resolver; discovery dinámico será fase posterior.
- Heartbeats y gossip: definir topología, intervalos, expiración, detección de sospecha, convergencia y límites de tráfico. No llamar consenso a gossip ni prometer consistencia fuerte.
- Seguridad: autenticación, integridad/cifrado y gestión de claves no se consideran resueltos por framing. Antes de exponer cloud en redes no confiables se requiere ADR y diseño de seguridad; no inventar criptografía propia.
- Sin actors feature: `cargo tree` no debe incluir `actors`; el binario no debe contener código de actores.
- Con `cloud/actors`: implementación del trait de transporte de `actors`, resolución de PID remoto, envelope/codec de mensajes y semántica remota de `send`/`call`. No asumir equivalencia de fallos: un PID remoto puede quedar inaccesible, duplicar/retrasar mensajes o expirar. Definir explícitamente entrega (at-most-once/at-least-once según diseño), orden, deduplicación, timeout y error de nodo caído. La sintaxis local y remota puede ser uniforme, pero las garantías deben seguir visibles.

Feature optativa:

```toml
[features]
default = []
actors = ["dep:actors"]

[dependencies]
core-runtime = { path = "../core-runtime" }
actors = { path = "../actors", optional = true }
```

La feature solo habilita el adaptador cloud↔actors. No modifica APIs ni dependencias de `core-runtime`, `web` o `actors`.

## 4. Fases de desarrollo por crate

Las fases existentes F1–F14 mantienen precedencia y puertas. La modularización se ejecuta después de estabilizar el contrato del motor y no se usa para saltar pendientes de F6.1, F7–F12. Se añade esta secuencia:

| Fase | Crate / hito | Entregables y puerta de salida |
|---|---|---|
| M0 | Arquitectura workspace | ADR de límites/dependencias, API sync, matriz de combinaciones, política de MSRV/zero-deps. Grafo revisado sin ciclos. |
| M1 | `core-runtime` extracción | Mover el motor actual a `crates/core-runtime`; preservar Go-inspired como backend de producción y Fixed como backend comparativo si así queda aceptado en ADR; sin cambios de algoritmos por la extracción. API pública de spawn/yield/channels/timers/net aislada. CI del crate y regresión completa. |
| M2 | `core-runtime` primitives | Cerrar canales base, timers, reactor y sockets síncronos cooperativos; wake-up exactamente una vez, shutdown, fairness, backpressure y tests de I/O por target. No abrir capas superiores hasta cerrar estas APIs. |
| A1 | `actors` identidad/mailbox | Pid local, actor trampoline, mailbox FIFO, send/recv/timeout/select y cierre. Pruebas de carrera y mensajes exactamente una vez en la cola local. |
| A2 | `actors` lifecycle/faults | catch_unwind en stack propio, Drop/destructores, finalización, links/monitors, mensajes pendientes y liberación/reutilización de stacks. Auditoría unsafe/ABI y panic stress. |
| A3 | `actors` supervision | OneForOne/OneForAll/RestForOne, restart intensity, backoff, shutdown ordenado y pruebas de tormenta/fallos. Publicar traits de transporte desacoplados. |
| W1 | `web` HTTP core | Listener, rutina por conexión, parser HTTP/1.1, límites/timeouts/keep-alive, handlers síncronos, State y extractores básicos. |
| W2 | `web` JSON/middleware | Json propio, FromRequest/Path, middlewares, errores y pruebas de protocolo/fuzz determinista sin dependencias externas. |
| W3 | `web` WebSockets | Handshake/framing/control/close, límites y stress de conexiones; benchmark de throughput y latencia. |
| C1 | `cloud` wire protocol | Encode/Decode, framing binario, versionado, límites, RPC básico y pruebas adversariales de bytes. Sin actors. |
| C2 | `cloud` node services | Node/Peer, discovery estático, heartbeats y gossip inicial, backpressure, timeouts, caída/reconexión y shutdown. |
| C3 | `cloud` actors feature | Adaptador opcional ActorTransport, PID remoto, send/call remoto y pruebas con y sin feature. No introducir dependencia circular. |
| X1 | Integración de combinaciones | Matriz completa de builds/tests/ejemplos y benchmarks cruzados; auditoría de árbol de dependencias y coste incremental. |
| X2 | Aceptación modular | Documentación de APIs/garantías, seguridad, rendimiento, compatibilidad de plataformas y cierre de ADRs. |

Las ramas A1–A3 y W1–W3 pueden avanzar en paralelo una vez M2 esté cerrado, porque solo dependen de APIs estables de core-runtime. C1–C2 también pueden avanzar tras M2; C3 espera A3 y C2. X1 espera los cierres correspondientes. No fusionar una fase si su CI o su evidencia está incompleta.

## 5. Matriz obligatoria de combinaciones

Cada fila debe compilarse y ejecutarse como proyecto consumidor independiente; no basta con que el workspace compile todo junto.

| Combinación | Caso de uso de aceptación | Debe probar | No debe arrastrar |
|---|---|---|---|
| `core-runtime` | CLI, workers concurrentes y TCP raw | spawn/yield, millones de G por cardinalidad escalable, canales, timers, I/O cooperativo y shutdown | actors, web, cloud |
| `core-runtime + web` | REST/microservicio síncrono | HTTP/1.1, keep-alive, extractores, Json, middleware, conexiones concurrentes | actors, cloud |
| `core-runtime + actors` | Estado vivo RAM, actores y OTP | mailbox, call, select, panic isolation, supervision, links/monitors, cero acceso mutable externo al actor | web, cloud |
| `core-runtime + cloud` | Cluster RPC/mensajería binaria sin actores | Encode/Decode, framing, RPC, discovery, heartbeat/gossip, timeout y fallo de peer | actors, web |
| `core-runtime + actors + cloud` | Actores distribuidos | PID remoto, send/call transparente en sintaxis, fallos remotos explícitos, feature activada | web |
| `core-runtime + actors + web` | Web con actores locales (combinación adicional) | `State<Pid>`, handlers síncronos y mensajería local | cloud |
| `core-runtime + web + cloud` | Web gateway + RPC | API HTTP llama servicios cloud sin actors | actors |
| Todos | Plataforma distribuida completa | HTTP, actores locales/remotos, RPC, discovery, supervisión y shutdown de clúster | ninguna capa opcional omitida |

La matriz solicitada de cinco escenarios mínimos es obligatoria; las tres combinaciones adicionales detectan acoplamientos accidentales y deben incluirse en CI de aceptación.

## 6. Pruebas, seguridad y benchmarks obligatorios

### 6.1 Arquitectura y dependencias
- Test automatizado de manifests/árbol: ningún crate externo, ningún ciclo, dependencias internas exactas.
- Build mínimo de cada crate en aislamiento; builds por feature default y `--no-default-features`; `cloud` con y sin `--features actors`.
- Pruebas de consumidor externo con solo el crate elegido, para detectar reexports/dependencias implícitas.
- Comprobar que `core-runtime + web` no activa actors/cloud y `core-runtime + actors` no activa web/cloud.
- Medir tiempo de compilación limpio/incremental, tamaño del binario y símbolos/código enlazado para cuantificar el coste cero de capas ausentes.

### 6.2 Actors
- Correctitud: FIFO por mailbox, varios productores, cierre, bounded mailbox/backpressure, recv_timeout, select simultáneo, cancelación, call timeout/respuesta tardía, links y monitors.
- Exactamente una publicación/consumo por transición; pruebas de stress y modelado determinista de interleavings para wake-up perdido, doble wake y waiter huérfano.
- Supervisión: cada estrategia, orden de reinicio, límites de intensidad, backoff, child crash loops, shutdown y fallo del supervisor.
- Panic: panic antes/durante/después de recibir mensaje; panic de payload y de Drop; Drop ejecutado una vez; no unwind cruzando Assembly; stack devuelto solo tras completar limpieza; reutilización posterior del mismo stack sin datos residuales.
- Benchmark de paso de mensajes: latencia p50/p95/p99 y throughput para ping-pong y fan-in/fan-out; tamaños de payload 0/8/64/256/4096 bytes; 1/2/4/8/16 workers; mailbox bounded/unbounded; 1/1k/100k/1M actores cuando los límites de memoria lo permitan.
- Medir coste de spawn/termination, send, recv, call, select, scheduling, allocations/message, bytes/actor, memoria retenida, CPU, lock wait y fairness/starvation. Comparar contra canales base de core-runtime con la misma carga y hardware. No fijar objetivos numéricos sin baseline reproducible.

### 6.3 Cloud
- Codec round-trip, bytes malformados, longitudes overflow, truncamiento, frames concatenados, versiones desconocidas, request-id duplicado y límites de memoria.
- RPC local loopback y entre procesos/nodos; timeout, desconexión, peer lento, reconexión, respuesta tardía, cancelación y shutdown.
- Discovery/heartbeat/gossip: peer join/leave, pérdida de paquetes, partición, expiración, reinicio y convergencia; medir tráfico por nodo y falsos positivos.
- Benchmark separado de encode/decode (ns/op y bytes/s), framing (ns/frame y allocations/frame), loopback (p50/p95/p99), red real (p50/p95/p99 y throughput), overhead de protocolo (bytes añadidos/payload), CPU, memoria y latencia de detección de fallos.
- Comparar RPC binario con llamada local y con TCP raw de core-runtime bajo payload, concurrencia, hardware y metodología idénticos.
- Sin feature actors: verificar ausencia del crate/código actors. Con feature: probar send/call remoto y semántica de fallo remoto.

### 6.4 Web e integración
- HTTP parser tests para framing ambiguo, headers duplicados, content-length/transfer-encoding, límites, request smuggling, timeouts, keep-alive y cierre.
- WebSocket protocol tests: masking, tamaño, fragmentación, ping/pong, close y payload inválido.
- Cargas concurrentes: conexiones cortas/largas, keep-alive, body pequeño/grande, latencia p50/p95/p99, req/s, CPU, RSS, allocations/request y fairness.
- Matriz de combinaciones en CI con ejemplos mínimos ejecutables y prueba de que cada binario enlaza solo las capas seleccionadas.

### 6.5 Reglas de aceptación y evidencia
- CI debe ejecutar fmt, clippy, docs, unit/integration tests, auditorías de dependencias, pruebas por combinación y benchmarks en runners adecuados. Benchmarks diagnósticos no se confunden con aceptación de rendimiento.
- Publicar artifacts crudos, configuración de hardware/OS/toolchain, commit, warmup, muestras, percentiles, scripts de análisis y metodología. No resumir métricas sin conservar muestras.
- Mantener comparación Fixed vs Go-inspired y verificar que la modularización no cambia el backend Go-inspired de producción ni altera sus políticas/caches; la extracción no justifica regresiones.
- Seguridad: auditoría manual de unsafe/FFI/Assembly, ownership de stacks y waiters, aliasing, atomics, destructores, panic/unwind, límites de parsing y entradas remotas.
- Una fase se cierra solo con todos sus criterios, CI verde en el HEAD propuesto y artifacts revisados. No merge parcial ni avance por tener únicamente scaffolding/documentación.

## 7. ADRs requeridos antes de implementar

Crear y aprobar ADRs para:
1. Workspace, nombres de crates, API/semver y política de compatibilidad durante extracción.
2. Contrato síncrono de operaciones potencialmente bloqueantes y handoff de I/O.
3. Mailbox: bounded/unbounded, orden, backpressure, select y cierre.
4. Panic, Drop, payload, reinicio de actor y liberación de stack.
5. Semántica de links/monitors y estrategias OTP.
6. Traits de transporte de actors y semántica de PID remoto.
7. Wire format, versionado, límites, errores, entrega/orden/deduplicación RPC.
8. Discovery, heartbeat/gossip, seguridad y límites de confianza.
9. Parser HTTP/1.1, JSON propio y WebSocket.
10. Matriz de plataformas y APIs nativas soportadas.

## 8. Regla de precedencia

Este roadmap modular no declara implementados `actors`, `web` ni `cloud`; tampoco convierte el scaffold en funcionalidad. Primero se cierra la fase de core-runtime y sus primitivas públicas. Las capas superiores se implementan como crates independientes y consumidores de esas APIs. Cualquier necesidad de modificar core-runtime debe justificarse como extensión genérica reutilizable, con tests y ADR; nunca para filtrar políticas de actors/web/cloud hacia el motor.
