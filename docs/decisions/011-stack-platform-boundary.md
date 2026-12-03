# ADR 011: Frontera entre Stack y Platform

- Estado: Contrato arquitectónico propuesto para la futura extracción; no mueve FFI ni cambia comportamiento.
- Fecha: 2026-12-03.
- Relacionados: ADR 004, ADR 008, ADR 009 y ADR 010.

## Contexto

Stack administra reservas de memoria virtual con direcciones estables y páginas
de guardia. La implementación actual mantiene operaciones nativas de memoria
virtual en el dominio Stack y observaciones dependientes del sistema operativo
en diagnósticos. Existe un dominio Platform, pero esta decisión no presupone que
ya exista una fachada operativa para esas operaciones.

Mantener política del allocator y mecanismos del sistema operativo en una
misma frontera dificulta auditar ownership, errores y dependencias.

## Decisión

- Stack conserva la política y el contrato de stacks: tamaño usable solicitado,
  redondeo/alineación, layout, límites de guardia, admisión, contabilidad,
  métricas propias, ownership RAII y ciclo de vida de cada reserva.
- Platform será propietario de los mecanismos dependientes del sistema
  operativo: granularidad/página, reserva y liberación de memoria virtual,
  cambio de protecciones y observaciones del proceso/kernel que dependan del OS.
- La dirección permitida es `Stack -> fachada interna de Platform`. Stack no
  selecciona ni importa backends concretos. La selección de backend pertenece
  a Platform.
- Platform no depende de Stack ni de sus tipos, errores, políticas o estado.
  Los contratos de Platform usan tipos neutrales y devuelven resultados de
  operaciones del OS; Stack conserva sus decisiones y transiciones.
- Stack no declara FFI ni filtra constantes, estructuras o detalles ABI del OS.
  Los errores nativos se traducen en la frontera sin ocultar su causa.
- La separación no cambia la estrategia actual de reserva, protección,
  liberación, guard pages, admisión VMA ni contabilidad, y no añade soporte para
  nuevos sistemas operativos o backends.

## Alcance de esta decisión

Este ADR documenta ownership y dirección de dependencia. No extrae
`mmap`, `mprotect`, `munmap`, `sysconf` ni lecturas procfs; tampoco crea
interfaces operativas, altera llamadas, orden, semántica de errores o pruebas
de ejecución. La extracción queda pendiente de su etapa autorizada.

## Consecuencias y validación futura

La implementación posterior deberá preservar las garantías de ownership,
limpieza, guard pages y traducción de errores. La frontera deberá comprobarse
con guards arquitectónicos y pruebas de reserva, protección, liberación y
errores. Este ADR no certifica que Stack ya esté desacoplado de Platform.

## Alternativas descartadas

- Hacer que Platform conozca tipos o políticas de Stack: invierte la dependencia
  y transfiere ownership del allocator.
- Mover la política de tamaño, guardia o admisión a Platform: mezcla mecanismo
  del OS con responsabilidad del allocator.
- Extraer FFI como parte de esta documentación: adelanta implementación y
  excede el alcance de esta decisión.
