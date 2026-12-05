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

### Ventana de transferencia y aliasing

La transición de lifecycle a Runnable/Waiting ocurre antes de la instrucción de cambio de pila. En esa ventana el código de rutina aún está ejecutándose, aunque el estado ya no sea Running. Por eso el estado de lifecycle por sí solo no era suficiente para excluir lectores. Se añadió `context_transfer_active` (AtomicBool + guard RAII), y `context_info`, `has_started` y la entrada one-shot rechazan el acceso durante esa ventana. También se restringió la visibilidad del almacenamiento y de sus locks al módulo `routine`.

La prueba `context_info_rejects_the_runnable_transition_window_until_transfer_finishes` comprueba que ni la inspección ni la entrada one-shot pueden competir con una transferencia aún activa.

## 3. FPU, DF y red zone

- `resumable_switch_restores_x87_and_mxcsr_after_real_yield_resume` cambia el modo de redondeo x87 y MXCSR dentro de la rutina, suspende el contexto y verifica los mismos bits después de reanudarlo. No es una prueba del camino one-shot.
- `oxido_test_switch_abi_probe` inyecta DF=1 en la frontera ensambladora, verifica DF=0 al volver y compara los 16 qwords del red zone.
- Los offsets y tamaño de `MachineContext` se comprueban en compilación.
- La prueba del red zone sólo se habilita en tests; el código de producción usa directamente el switch normal.

## 4. Memoria retenida y reclamación

La reserva virtual de los slots libres es caché del allocator, no stacks activos. Los workers deben terminar para que sus caches TLS se vacíen; el benchmark también vacía explícitamente el cache del hilo que creó y destruyó las rutinas. Después mide por separado el footprint idle, `trim()` (retención warm-span configurada) y `trim_to_retained_spans(0)` (reclamación total). La aceptación requiere que active stacks sea cero y que la reclamación explícita deje cero spans/slots reservados.

## 5. Asignaciones de la ruta de resume

El canal de eventos de cada rutina se cambió de `mpsc::channel` a `sync_channel(1)`: el protocolo scheduler/worker consume cada evento antes de volver a despachar esa continuación, por lo que sólo puede existir un evento pendiente por rutina. Esto permite reutilizar el buffer acotado en vez de asignar un nodo enlazado por evento. El canal de comandos de workers sigue siendo independiente; su coste debe permanecer visible en el contador global.

El benchmark separa allocations del allocator de stacks, cuenta llamadas globales de alloc/realloc en la ventana medida y publica latencias individuales por dispatch. La aceptación del cambio de canal depende de comparar el artifact anterior y el nuevo; no se presupone una reducción hasta disponer de esas mediciones.

## 6. Estado de aceptación

Esta revisión documenta las invariantes y las pruebas añadidas. **No declara aceptado el ADR 013 ni cierra F6.1** hasta que el CI del commit final publique artifacts reproducibles, pase la escala de un millón de rutinas stackful suspendidas, y confirme las métricas p50/p95/p99 y de reclamación de memoria. El máximo observado se informa separado de p99.
