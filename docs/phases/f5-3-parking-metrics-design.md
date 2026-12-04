# F5.3 — Diseño de parking, wake-up y métricas iniciales

## Estado

Diseño aplicado en la implementación de F5.3 sobre la topología integrada por F5.2. La implementación y sus pruebas específicas están en esta rama; el cierre definitivo depende de que el CI completo pase sobre el último commit y de la revisión final del PR.

## Decisión de parking

- Cada Machine conserva su único hilo nativo y su único canal de comandos.
- El worker espera comandos mediante la recepción bloqueante de `std::sync::mpsc`; no consulta periódicamente colas ni usa `sleep`, spin loops o polling.
- El envío de `Run` o `Stop` al canal es la notificación que despierta al worker M. El canal conserva comandos enviados antes de que el receptor entre en espera.
- `run_until_shutdown` usa una Condvar asociada al mutex del lifecycle para dormir al hilo caller cuando todas las colas están vacías. `submit`, `publish` y `enqueue_local` notifican después de una admisión exitosa mientras conservan el mismo gate. La comprobación de cola vacía y la publicación quedan ordenadas por ese mutex: no existe una ventana entre comprobar vacío y dormir en la que pueda perderse la notificación.
- El pump es caller-driven y no crea un thread coordinador adicional. `run_until_idle` conserva su semántica finita; `run_until_shutdown` es la API bloqueante que procesa publicaciones hasta el cierre.
- No se introduce un segundo mutex/condvar para duplicar el estado de disponibilidad del canal. La cola del canal es la fuente de verdad de comandos pendientes.
- La Machine vuelve a esperar después de completar una Routine. El estado de Machine describe actividad del worker, nunca cambia el estado de la Routine.
- El Scheduler sigue siendo caller-driven: `dispatch_one` y `run_until_idle` son finitos; `run_until_shutdown` mantiene el pump del caller bloqueado y lo despierta cuando se publica trabajo. `submit` por sí solo no crea un hilo de ejecución ni ejecuta trabajo si nadie está impulsando el pump.

## Ownership y límites

- Machine posee el hilo, el receptor y el ciclo de espera/ejecución.
- Scheduler conserva la selección de WorkItem, Processor y Machine y la política de admisión.
- Processor conserva la propiedad de su cola local.
- Routine sigue siendo la autoridad única del lifecycle y de la reclamación exclusiva.
- Runtime conserva la composición M-P.
- Parking de M no es Waiting, yield, suspensión ni reanudación de G. Esas transiciones pertenecen a F6.

## Métricas iniciales

Exponer snapshots de solo lectura y contadores acumulativos, sin instrumentación temporal invasiva:

- Profundidad total y por fuente de las colas (local por P, global e injection).
- Selecciones atendidas desde local, injection, global y stealing.
- Despachos intentados, completados y fallidos.
- Despachos por Machine/P, respetando la asociación M-P establecida.
- Transiciones acumuladas de worker a inactivo/espera, wake-ups por comando y despachos completados (contados dentro del control de Machine).
- Cantidad de Machines inactivas, ejecutando, detenidas o fallidas en el snapshot.

Los contadores son diagnósticos, no métricas de latencia ni prueba de fairness. No se añadirá instrumentación de tiempo ni benchmark en F5.3; eso corresponde a F5.4.

## Pruebas requeridas

1. Worker que ya está esperando: publicar y despachar trabajo; debe despertar y ejecutarlo exactamente una vez.
2. Publicación antes de que el pump caller empiece a esperar y publicación concurrente con la transición a espera: ambas deben procesarse, sin wake-up perdido.
3. Repetir ciclos idle -> dispatch -> idle con múltiples workers y verificar ejecuciones y contadores.
4. Shutdown mientras el worker está inactivo: Stop debe despertarlo y permitir join.
5. Cola vacía prolongada: el worker permanece bloqueado en recepción; no hay loop de sondeo.
6. Distribución: verificar que los contadores por Machine/P coinciden con los despachos realizados y que las profundidades por cola coinciden con el estado real.
7. Las métricas no deben cambiar la semántica de ownership, reclamación, cancelación ni cierre de F5.2.

## Cobertura implementada

- Tests de parking inicial, wake-up, retorno a idle, snapshots y contadores.
- Tests del pump bloqueante para publicación injection/global/local, incluida la carrera de entrada a espera.
- Tests de shutdown del pump bloqueado y de workers aparcados.
- Test de contadores para las cuatro fuentes y profundidades de colas por Processor.
- Stress test con cuatro productores, 64 rutinas y cuatro Machines, verificando ejecuciones, wake-ups y distribución por Machine.

## Puerta de salida

F5.3 solo se cierra cuando las pruebas de wake-up/shutdown y consistencia de métricas pasan, no se observa polling activo, la API y documentación describen con precisión el pump caller-driven y CI completo pasa en el último commit. La suite de aceptación integral y los benchmarks reproducibles siguen reservados para F5.4.
