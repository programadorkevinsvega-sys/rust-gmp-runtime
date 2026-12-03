# Scheduler

## Alcance

Contrato arquitectónico y baseline para F5; no acredita que exista Scheduler
funcional. F5 planifica G runnable y aparca workers M ociosos, pero no suspende
ni reanuda G. Leer ADR 004, 008, 009 y 010 y los contratos de Routine, Processor,
Machine y Runtime antes de implementar. Cambios de ownership/API/dirección de
dependencias requieren revisión y ADR antes de tocar código.

## Responsabilidades y ownership

- **Routine (G):** autoridad única sobre identidad, estado, contexto, stack,
  ciclo de vida, finalización y exclusión de ejecución. Sus operaciones
  controladas validan reclamaciones/transiciones. Scheduler no modifica campos
  internos ni manipula stack/contexto.
- **Scheduler:** autoridad de política: acepta/publica trabajo, elige G runnable
  y P, coordina reclamación mediante Routine y solicita dispatch. No crea ni
  destruye G ni administra su ciclo de vida.
- **Processor (P):** posee cola local, binding e invariantes. Publicar/retirar
  son operaciones mecánicas; no decide política global, destino, afinidad o
  fairness. La cola no concede permiso de ejecución.
- **Machine (M):** posee thread nativo y ciclo de vida; ejecuta el trabajo
  recibido por transporte. No elige G/P ni implementa balanceo/fairness.
- **Runtime:** compone Machine y Processor y conserva la topología M-P de F4.
  Scheduler coordina interfaces, no reemplaza ni absorbe esa composición.

## Dependencias permitidas

Scheduler -> interfaces de Routine, Processor y Machine/Runtime. Routine,
Processor y Machine no dependen de Scheduler. Runtime puede componer dominios,
pero no trasladar políticas al interior de Machine/Processor. Se prohíben
ciclos. F5 no introduce asignación dinámica M-P.

## Reclamación y ejecución única

1. La cola contiene referencias/handles/IDs a G, no ownership de su ciclo de
   vida, stack o contexto.
2. Seleccionar un elemento no autoriza ejecutarlo: antes del dispatch, Scheduler
   solicita a Routine una reclamación/transición atómica y validada.
3. Routine decide si estado y permiso permiten reclamar. G reclamada, terminada
   o representada por entrada obsoleta/duplicada se rechaza sin ejecución.
4. Solo puede existir una reclamación vigente por G; la cola no reconstruye ni
   duplica el permiso.
5. Scheduler solicita dispatch por interfaz existente; Machine ejecuta y reporta
   resultado. Finalización pertenece al contrato Routine, no a cola/MachineManager.
6. Ningún lock de cola/metadatos se mantiene durante reclamación externa,
   dispatch, cambio de contexto o I/O. Definir orden/rollback antes de implementar.

Este contrato fija semántica, no nombres ni firmas. F5 inspecciona API real de
Routine y propone operaciones mínimas faltantes; no inventa acceso mutable
directo para simplificar Scheduler.

## Baseline de colas

Usar inicialmente Mutex/std convencional, no lock-free ni spinlocks. std::thread
y parking de std administran workers; Mutex no sustituye una primitiva
cooperativa de G y puede bloquear M.

- **Local run queue:** preferencia del P; owner consume por camino rápido.
- **Global run queue:** overflow/redistribución con acceso protegido.
- **Injection queue:** publicación desde contextos externos y workers sin P.
- **Work stealing:** M ociosa consulta global/injection antes de robar lote
  acotado de otro P; ninguna G queda ejecutable en dos P.
- **Parking de M:** worker sin trabajo duerme; publicación/notificación evita
  lost wake-ups y busy waiting. Solo afecta M, nunca estado de G.

Tamaños, overflow, fairness y notificación se deciden en F5 con pruebas y
benchmarks; no prometer FIFO/fairness sin medición.

## Límite F5 / F6

F5 planifica G runnable y ejecuta la ruta one-shot hasta finalización. No
implementa yield_now, cesión Running -> Runnable, Waiting, suspensión,
reanudación, wake-up de G, bloqueo cooperativo ni preemption. Corresponden a F6.
Parking de workers M sí pertenece a F5, pero no equivale a suspender G. Un
bloqueo síncrono externo puede bloquear M; F5 no lo intercepta ni libera P por
ese motivo.

## Sincronización y validación

- Coordinar transición autorizada por Routine con publicación/retirada para
  impedir doble ejecución, pérdida o reclamación obsoleta.
- No mantener locks durante reclamación, dispatch, cambio de contexto o I/O.
- No confundir bloqueo de G con parking de M; handoff por bloqueo de G queda
  para fases posteriores.
- Medir contención antes de reemplazar Mutex. Cola lock-free requiere ADR nuevo
  y revisión de ABA, memoria, reclamación y carreras.
- Runtime coordina cierre de admisión, drenaje y shutdown.
- F5 prueba publicación concurrente, colas vacías/llenas, overflow, stealing,
  fairness, parking concurrente con publicación, shutdown y exactly-once.
  Incluir carreras de reclamación de la misma G desde varios P. Stress tests no
  demuestran por sí solos ausencia de carreras.
