# F5.3 — Diseño de parking, wake-up y métricas iniciales

## Estado

Diseño de implementación para F5.3, basado en la topología integrada por F5.2. No declara la fase implementada ni sustituye sus pruebas de aceptación.

## Decisión de parking

- Cada Machine conserva su único hilo nativo y su único canal de comandos.
- El worker espera comandos mediante la recepción bloqueante de `std::sync::mpsc`; no consulta periódicamente colas ni usa `sleep`, spin loops o polling.
- El envío de `Run` o `Stop` al canal es la notificación de wake-up. El canal conserva comandos enviados antes de que el receptor entre en espera, por lo que no se añade una señalización paralela susceptible de perderse.
- No se introduce un segundo mutex/condvar para duplicar el estado de disponibilidad del canal. La cola del canal es la fuente de verdad de comandos pendientes.
- La Machine vuelve a esperar después de completar una Routine. El estado de Machine describe actividad del worker, nunca cambia el estado de la Routine.
- El Scheduler sigue siendo caller-driven mediante `dispatch_one` y `run_until_idle`. F5.3 no convierte el pump en un servicio autónomo ni promete que `submit` ejecute trabajo sin que el caller impulse el Scheduler.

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
- Transiciones de worker a inactivo/espera y reactivaciones por trabajo.
- Cantidad de Machines inactivas, ejecutando, detenidas o fallidas en el snapshot.

Los contadores son diagnósticos, no métricas de latencia ni prueba de fairness. No se añadirá instrumentación de tiempo ni benchmark en F5.3; eso corresponde a F5.4.

## Pruebas requeridas

1. Worker que ya está esperando: publicar y despachar trabajo; debe despertar y ejecutarlo exactamente una vez.
2. Trabajo enviado antes de que el worker alcance la espera: el comando debe conservarse y ejecutarse, sin wake-up perdido.
3. Repetir ciclos idle -> dispatch -> idle con múltiples workers y verificar ejecuciones y contadores.
4. Shutdown mientras el worker está inactivo: Stop debe despertarlo y permitir join.
5. Cola vacía prolongada: el worker permanece bloqueado en recepción; no hay loop de sondeo.
6. Distribución: verificar que los contadores por Machine/P coinciden con los despachos realizados y que las profundidades por cola coinciden con el estado real.
7. Las métricas no deben cambiar la semántica de ownership, reclamación, cancelación ni cierre de F5.2.

## Puerta de salida

F5.3 solo se cierra cuando las pruebas de wake-up/shutdown y consistencia de métricas pasan, no se observa polling activo, la API y documentación describen con precisión el pump caller-driven y CI completo pasa en el último commit. La suite de aceptación integral y los benchmarks reproducibles siguen reservados para F5.4.
