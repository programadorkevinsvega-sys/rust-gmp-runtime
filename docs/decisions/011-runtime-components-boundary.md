# ADR 011: Frontera Runtime–componentes internos

- Estado: Aceptado
- Fecha: 2026-12-02
- Fase: separación arquitectónica del núcleo

## Contexto

La arquitectura prevista incluye un Runtime como fachada de composición y
coordinación global sobre componentes con ownership propio: Routine, Scheduler,
Machine, Processor, Stack, Context y Platform. Sin una frontera explícita,
Runtime podría absorber políticas internas o los componentes podrían depender
del estado global del runtime, creando acoplamiento circular y ownership
ambiguo.

El estado del código debe describirse con precisión: `src/runtime/` contiene
archivos placeholder y no está declarado en `src/lib.rs`. Por tanto, todavía
no existe un módulo Runtime operativo integrado en el crate.

## Decisión

La dependencia permitida es:

```text
Runtime -> contratos públicos de los componentes internos
```

La dependencia inversa está prohibida:

```text
Routine / Scheduler / Machine / Processor / Stack / Context / Platform
    -X-> Runtime
```

Runtime posee la composición y coordinación del ciclo de vida global, la
admisión global y la secuencia de drenaje/shutdown. No posee los mecanismos ni
el estado interno de los subsistemas. Cada componente conserva su ownership,
invariantes, errores y cierre local.

Runtime solo podrá consumir tipos y operaciones que cada componente exponga
como interfaz pública. No se abrirán módulos privados para facilitar el acceso
desde Runtime; la privacidad de Rust es parte del enforcement de esta frontera.

## Responsabilidades

- Runtime/Builder: configuración, composición, admisión global y coordinación
  del ciclo de vida global.
- Routine: identidad, estado, transiciones y recursos asociados a cada G.
- Scheduler: política de planificación, selección y dispatch.
- Machine/MachineManager: lifecycle y recursos de cada worker M.
- Processor/ProcessorPool: capacidad lógica, binding y colas locales.
- Stack/StackManager: reserva, protección, layout, ownership y contabilidad.
- Context: contrato y mecanismo aislado de contexto.
- Platform: mecanismos nativos y observaciones dependientes del OS.

Runtime puede solicitar operaciones a los componentes y combinar sus
resultados, pero no duplicar sus políticas ni mutar sus estructuras internas.
Coordinar el shutdown no transfiere a Runtime el ownership de los recursos que
cada componente debe cerrar.

## Alcance de esta etapa

- Documentar ownership y dirección de dependencia.
- Añadir una comprobación estática que impida dependencias de componentes hacia
  `crate::runtime` y equivalentes `super::runtime`, incluidos imports agrupados.
- Mantener la privacidad de los submódulos como regla para la futura integración
  de Runtime.
- No declarar ni exportar `mod runtime` en `src/lib.rs`.
- No implementar API pública, builder, spawn, scheduler, ejecución, drenaje ni
  shutdown.

## Consecuencias

La fachada no se convierte en un supercomponente. Las políticas y recursos
siguen en sus dueños y la coordinación global permanece en un único límite.
La integración futura de Runtime deberá compilar contra las interfaces públicas
existentes y conservar las causas de error al propagarlas.

Este ADR define una frontera arquitectónica; no afirma que Runtime ni las
funcionalidades previstas estén implementadas.
