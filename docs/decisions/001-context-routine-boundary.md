# ADR 001: Separar el mecanismo de contexto del ciclo de vida de Routine

- Estado: Aceptado para implementación en este PR.
- Contexto: el backend de contexto importaba Routine, RoutineError,
  RoutinePanicPayload y ExecutionPermit, mientras que Routine almacenaba
  MachineContext. Esto invertía la dirección de dependencia y mezclaba el
  mecanismo ABI/stack-switch con la política de ciclo de vida.
- Decisión: context solo recibe un MachineContext, límites numéricos de stack y
  una entrada FnOnce. Devuelve un resultado de contexto tipado y un payload de
  pánico opaco. routine conserva ownership del stack, locks, estado, permisos y
  finalización. La dependencia permitida es routine -> context; la inversa
  queda prohibida.
- Alternativas: (1) mantener SwitchFrame con tipos de Routine en context,
  coste: dependencia circular y pruebas de bajo nivel ligadas al lifecycle;
  (2) introducir traits dinámicos para Routine/Context, coste: abstracción
  innecesaria en un límite privado y posible indirección en el camino caliente.
- Consecuencias: el backend puede probarse sin crear una Routine; el ciclo de
  vida puede cambiar sin alterar la ABI. Se preserva la API pública
  Routine::run_once.
- Riesgos: la frontera raw-pointer/Assembly sigue siendo delicada; se mantiene
  encapsulada en context y se conserva la batería de pruebas ABI y de pánico.
- Validación: prueba de bounds, stack de ejecución, retorno al scheduler,
  registros callee-saved, control words x87/MXCSR, payload de pánico y
  scripts/check.sh.
