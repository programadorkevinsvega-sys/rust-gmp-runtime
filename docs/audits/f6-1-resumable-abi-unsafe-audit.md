# F6.1 — auditoría manual de ABI, unsafe y migración

**Alcance:** backend stackful Linux/AMD64 usado por F6.1, transferencia resumible, almacenamiento de contexto y memoria virtual de stacks. Se revisaron los bloques `unsafe`, declaraciones FFI y `unsafe impl Send` alcanzables por esta ruta; no se extiende esta conclusión a subsistemas ajenos a F6.1.

## 1. Contrato AMD64

`MachineContext` tiene tamaño 80 bytes, alineación 16 y offsets comprobados en compilación. El backend guarda/restaura RSP, dirección de reanudación, RBX, RBP y R12–R15, además de la palabra de control x87 y los bits de control de MXCSR (`0xffc0`). Los registros SIMD/x87 de datos y los flags de estado no se conservan porque son caller-saved bajo SysV AMD64.

RFLAGS no se guarda como contexto. El Direction Flag debe estar limpio en los límites ABI; la rutina de transferencia ejecuta `cld` antes de entregar el control a cualquiera de las dos pilas. La prueba de ABI inyecta DF=1 únicamente en la frontera del stub ensamblador —no entra en código Rust con DF activo— y verifica que el retorno resumible observa DF=0.

La preparación de la pila inicial valida límites, alineación y espacio para los 128 bytes del red zone. La prueba ensambladora de transferencia escribe y verifica 128 bytes completos en el red zone del switch durante una suspensión/reanudación real.

## 2. Ownership, aliasing y punteros

| Sitio | Invariante revisado |
|---|---|
| `src/context/resumable.rs` — `get_unchecked_mut`, frame y `Pin::new_unchecked` | `ResumableContext` contiene `PhantomPinned` y vive dentro de `RoutineInner`, cuya dirección permanece estable en el `Arc`. La rutina y su frame no se mueven mientras se ejecutan. |
| `src/context/switch.rs` — `unsafe impl Send for SwitchFrame` | El frame sólo puede migrar cuando está suspendido. `resume_with_control` limpia `scheduler`, `routine` y `entry_data` antes de devolver el control al scheduler; los punteros temporales no cruzan la migración. El frame y el slot de entry permanecen fijados. |
| `src/context/resumable/transfer.rs` — TLS y desreferencias | `CURRENT_FRAME` y `CURRENT_CONTROL` se instalan por transferencia y se limpian mediante `CurrentFrameGuard` al volver al worker. Las desreferencias sólo ocurren mientras el frame y el hook están vivos. |
| `src/routine/permit/transfer.rs` — puntero opaco al permit | El puntero apunta al `ExecutionPermit` local del worker; el hook se ejecuta antes del switch y el permit sigue vivo hasta que la transferencia vuelve. El puntero no se conserva en el contexto suspendido. |
| `src/routine/handle/resumable.rs` — punteros a MachineContext/ResumableContext | Los punteros se obtienen bajo el lock de contexto. El `Arc` conserva la asignación y `context_transfer_active` impide observación o reentrada durante la ventana en que el lock se libera y el contexto está en uso. El guard RAII cubre el switch y la publicación del stack pointer guardado; no mantiene un mutex a través del cambio de pila. |
| `src/stack/mapping.rs` — `unsafe impl Send for Stack` | El objeto es propietario único de la reserva. Mover el propietario entre workers no mueve la dirección virtual. El acceso al contenido de la pila requiere el permiso exclusivo de ejecución; no se implementa `Sync`. |
| `src/platform/memory.rs` y `src/platform/memory/linux.rs` | `add(guard)` se usa sobre una reserva viva; el manager calcula guard + usable con aritmética comprobada. `mprotect` recibe rangos alineados y dentro de la reserva; `munmap` libera la reserva exacta; `madvise` sólo existe para el benchmark. Las declaraciones FFI corresponden al ABI Linux x86_64. |
| `src/context/arch/x86_64.rs` — FFI del switch y entry | `oxido_context_switch` y `oxido_context_enter` reciben el puntero al frame fijado, propiedad de `RoutineInner`; el owner permanece vivo durante la llamada. El ensamblador consume offsets del frame, conserva registros callee-saved y x87/MXCSR, ejecuta `cld` antes de volver a Rust y no conserva referencias prestadas tras el retorno. |
| `src/context/abi_resumable_test_support.rs` — probe resumible | `global_asm!` y FFI exclusivamente de pruebas. El probe manipula su propio stack para comprobar DF y los 128 bytes del red zone durante una transferencia resumible real; no exporta punteros de prueba al runtime. |
| `src/context/abi_test_support.rs` — probe one-shot | Ensamblador y FFI de pruebas del camino one-shot. No participa en la ruta resumible de producción ni conserva ownership, referencias o punteros después del retorno. |

### Ventana de transferencia y aliasing

La transición de lifecycle a Runnable/Waiting ocurre antes de la instrucción de cambio de pila. En esa ventana el código de rutina aún está ejecutándose, aunque el estado ya no sea Running. Por eso el estado de lifecycle por sí solo no era suficiente para excluir lectores. Se añadió `context_transfer_active` (AtomicBool + guard RAII), y `context_info`, `has_started` y la entrada one-shot rechazan el acceso durante esa ventana. También se restringió la visibilidad del almacenamiento y de sus locks al módulo `routine`.

La prueba `context_info_rejects_the_runnable_transition_window_until_transfer_finishes` comprueba que ni la inspección ni la entrada one-shot pueden competir con una transferencia aún activa. `scheduler_migrates_a_stackful_continuation_between_workers_without_moving_its_stack` verifica 256 suspensiones, al menos dos workers nativos distintos y la misma dirección de una variable local durante todas las migraciones.

## 3. FPU, DF y red zone

- `resumable_switch_restores_x87_and_mxcsr_after_real_yield_resume` cambia el modo de redondeo x87 y MXCSR dentro de la rutina, suspende el contexto y verifica los mismos bits después de reanudarlo. No es una prueba del camino one-shot.
- `oxido_test_switch_abi_probe` inyecta DF=1 en la frontera ensambladora, verifica DF=0 al volver y compara los 16 qwords del red zone.
- Los offsets y tamaño de `MachineContext` se comprueban en compilación.
- La prueba del red zone sólo se habilita en tests; el código de producción usa directamente el switch normal.

## 4. Memoria retenida y reclamación

La reserva virtual de los slots libres es caché del allocator, no stacks activos. La configuración predeterminada usa 64 slots por span y conserva 1 span caliente: 50.048 slots equivalen exactamente a 782 spans; con stride de 69.632 bytes, la reserva es 3.484.942.336 bytes. Después de `trim()` debe quedar como máximo 1 span (4.456.448 bytes); `trim_to_retained_spans(0)` debe liberar también ese último span. El benchmark captura primero el footprint con workers y caches vivos, espera a que se liberen los leases, luego mide el teardown TLS, el trim por defecto y la reclamación total.

CI run `474944` suspendió y reanudó **1.000.000 de rutinas stackful simultáneamente**, con 4 workers y stacks de 16 KiB: 20.480.000.000 bytes reservados (20.480 bytes/rutina), 16.384.000.000 bytes accesibles, RSS de 5.495.568 KiB durante la suspensión. La reanudación completa tardó 9.870.499.607 ns (9.870 ns/rutina). Tras shutdown, la reserva del pool cayó a 1.310.720 bytes/64 slots y el RSS a 1.690.436 KiB; el trim por defecto conservó ese span y el trim de presión lo liberó por completo (0 bytes reservados, 0 slots libres).

El artifact VMA de la misma corrida midió 100.000 stacks y observó aproximadamente 2 VMA por stack; después de liberar los mappings, el proceso volvió a su baseline de 31 VMA.

## 5. Asignaciones de la ruta de resume

El canal de eventos por rutina usa un slot `Option` inline de capacidad 1; el canal de comandos por worker usa una `VecDeque` preasignada de capacidad 64. Ambos se crean una vez y se reutilizan, sin nodos heap por mensaje ni canal nuevo por yield. El canal de comandos aplica backpressure bloqueante: no rechaza rutinas ni limita la admisión del scheduler. Un `RwLock` de admisión mantiene el orden: `shutdown` cierra nuevas admisiones, espera a los envíos ya admitidos y publica `Stop` después de ellos. El scheduler consume cada evento antes de volver a despachar la continuación. `GlobalStackPool::return_one` devuelve un slot sin construir el `Vec` temporal que antes se usaba al terminar una rutina.

El benchmark separa la primera entrada de los dispatches de reanudación, cuenta llamadas globales de alloc/realloc por cada resume y publica p50/p95/p99 nearest-rank de latencias y allocations; el máximo observado se informa aparte.

En la corrida `474944`, la media fue 2,062866 llamadas allocator por resume: 2,0 por cada reanudación no terminal (p50/p95/p99 = 2; máximo 2) y 4,0117 por reanudación terminal (p50/p95/p99 = 4; máximo 5). La distribución individual de latencia de 32.768 resumes registró p50 18.598 ns, p95 22.333 ns y p99 30.986 ns; el máximo observado fue 933.429 ns y no se etiqueta como p99. Sobre 101 medias de lote, p50/p95/p99 fueron 18.904/19.809/19.850 ns por resume. La cola preasignada eliminó nodos heap por mensaje, pero **no eliminó las dos asignaciones restantes por resume**; la atribución por backtrace sigue pendiente y bloquea la aceptación.

## 6. Estado de aceptación

Esta revisión documenta las invariantes y las pruebas añadidas. **No declara aceptado el ADR 013 ni cierra F6.1** hasta que el CI del commit final publique artifacts reproducibles, pase la escala de un millón de rutinas stackful suspendidas, y confirme las métricas p50/p95/p99 y de reclamación de memoria. El máximo observado se informa separado de p99.
