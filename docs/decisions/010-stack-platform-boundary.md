# ADR 010: Frontera Stack–Platform / OS

- Estado: Aceptado
- Fecha: 2026-12-02
- Fase: separación arquitectónica del núcleo

## Contexto

Stack administra reservas de memoria virtual con direcciones estables y páginas
de guardia. La implementación actual contiene llamadas FFI Linux en
`src/stack/protection.rs` y consultas directas a procfs en los módulos de
diagnóstico. Existe un directorio `src/platform`, pero todavía no contiene una
fachada operativa para estas operaciones.

Mantener los mecanismos del OS dentro de Stack mezcla la política y el
ownership del allocator con detalles de ABI, syscalls y observación del proceso.

## Decisión

La frontera permitida será `Stack -> Platform`. Stack conservará la política,
el layout, el ownership RAII, admisión y contabilidad del allocator. Platform
será propietario de las operaciones nativas y de las observaciones dependientes
del OS. Platform no dependerá de Stack ni de sus tipos de error.

Stack no podrá importar backends concretos de plataforma. La selección de
backend será interna a Platform.

## Alcance de esta etapa

- Documentar ownership, responsabilidades y dirección de dependencia.
- Añadir una comprobación estática para impedir la dependencia inversa
  `Platform -> Stack`.
- Impedir que Stack importe módulos concretos de un OS.
- No mover todavía la implementación Linux ni alterar llamadas, orden,
  semántica de errores, guard pages, admisión o métricas.

## Trabajo de implementación identificado

La extracción de `mmap`, `mprotect`, `munmap`, `sysconf` y las lecturas
procfs desde Stack hacia la fachada y backend de Platform será una tarea
posterior. Este ADR define la frontera; no afirma que la extracción ya esté
implementada.

## Consecuencias

La dirección de dependencia queda fijada antes de introducir contratos
operativos. La implementación actual conserva su comportamiento. La migración
posterior deberá preservar los errores y las garantías de ownership y limpieza,
y validarse con las pruebas existentes de reserva, guardia, liberación y VMA.
