# ADR 011: Frontera entre Stack y Platform

- Estado: Aceptado e implementado mediante PR #23.
- Fecha: 2026-12-03.
- Relacionados: ADR 004, ADR 008, ADR 009 y ADR 010.

## Contexto

Stack administra reservas de memoria virtual con direcciones estables y páginas
de guardia. La implementación anterior mantenía operaciones nativas de memoria
virtual y observaciones dependientes del sistema operativo dentro de Stack.
Esa mezcla dificultaba auditar ownership, errores y dirección de dependencias.

## Decisión

- Stack conserva la política y el contrato de stacks: tamaño usable solicitado,
  redondeo/alineación, layout, límites de guardia, admisión, contabilidad,
  métricas propias, ownership RAII y ciclo de vida de cada reserva.
- Platform es propietario de los mecanismos dependientes del sistema
  operativo: consulta de granularidad/página, reserva y liberación de memoria
  virtual, cambio de protecciones y acceso a observaciones procfs.
- La dirección permitida es `Stack -> fachada interna de Platform`. Stack no
  selecciona ni importa backends concretos. La selección del backend pertenece
  a Platform.
- Platform no depende de Stack ni de sus tipos, errores, políticas o estado.
  Sus contratos internos usan tipos neutrales y devuelven resultados de las
  operaciones del OS; Stack traduce los errores en la frontera sin ocultar
  su causa.
- Stack no declara FFI ni filtra constantes, estructuras o detalles ABI del OS.
- La extracción no cambia la estrategia de reserva, protección, liberación,
  guard pages, admisión VMA ni contabilidad, y no añade soporte para nuevos
  sistemas operativos o backends.

## Implementación

La fachada está en `src/platform/memory.rs`; el backend Linux x86_64 y sus
declaraciones ABI/syscalls están aislados en
`src/platform/memory/linux.rs`. Las observaciones procfs se acceden desde
`src/platform/procfs.rs`. Los adaptadores de Stack traducen los errores
Platform a los errores existentes del allocator.

Los allocators fijo, Go-inspired y block-experimental utilizan la misma
frontera Platform. Los mecanismos OS no se duplican dentro de Stack.

## Validación

- Guard `check-stack-platform-boundary.py`: prohíbe FFI, syscalls de memoria,
  acceso directo a filesystem/procfs y dependencias de Stack hacia backends
  concretos; también impide que Platform dependa de Stack.
- Pruebas de reserva, protección, liberación y traducción de errores.
- CI PR #23, run #407: 7/7 jobs aprobados, incluidos Clippy y pruebas de Stack
  con todas las features habilitadas.
- La cobertura de plataforma sigue limitada a Linux x86_64; no se declara
  portabilidad adicional.

## Alternativas descartadas

- Hacer que Platform conozca tipos o políticas de Stack: invierte la
  dependencia y transfiere ownership del allocator.
- Mover la política de tamaño, guardia o admisión a Platform: mezcla mecanismo
  del OS con responsabilidad del allocator.
- Permitir FFI duplicada en allocators experimentales: crea varias fuentes de
  verdad y deja incompleto el límite arquitectónico.
