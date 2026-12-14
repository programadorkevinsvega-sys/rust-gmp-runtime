# F6.1 — reconciliación de ancestry PR #37/#40/#41 y transferencia a #46

**Estado:** merge de historia y árbol realizado; auditoría funcional y CI final siguen abiertos.  
**Rama consolidada:** `chore/f6-1-pr-debt-consolidation`  
**PR central:** [#46](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/pull/46)

## 1. Divergencia detectada y resuelta

- Ancestro común de #37 y #41: `2f4ea2857385f042e16a2b91f0929b77d6c5022b`.
- #37 HEAD (incluye el merge histórico de #40): `45b74915a308efd24983b220218ea172a2d80fc7`.
- #41 HEAD: `6bb382aa0b82574e7c10d233fb91b18b809618f1`.
- Comparación anterior: #41 tenía 204 commits propios y omitía 71 commits de la línea #37/#40.
- El manifiesto de 71 commits se conserva abajo.

## 2. Integraciones de dos padres en #46

| Merge | Primer padre | Segundo padre | Commit |
|---|---|---|---|
| Integrar #43 | #46 pre-integración `caa5d083279faf958715a5e29f9ba7b744ac6fda` | #43 `85a45e3218b2d2d43743e5f6a7c4573a7fae9e29` | `ed30ae1b84f34d56970a2b3c29977554e70cfb85` |
| Reconciliar #37/#40 | #46 con #43 `ed30ae1b84f34d56970a2b3c29977554e70cfb85` | #37/#40 `45b74915a308efd24983b220218ea172a2d80fc7` | `41e54363132f69e7616223e6bb8eeed144f8d0ef` |

Ambas operaciones preservan la línea consolidada como primer padre y la línea fuente como segundo padre. No se reescribieron las ramas fuente ni se actualizó `main`.

## 3. Verificación de ancestry después de la reconciliación

GitHub compare API, usando el HEAD final `41e54363132f69e7616223e6bb8eeed144f8d0ef`:

| Fuente | Estado | Ahead | Behind |
|---|---|---:|---:|
| #37/#40 `45b74915...` | ahead | 989 | **0** |
| #41 `6bb382aa...` | ahead | 856 | **0** |
| #43 `85a45e32...` | ahead | 113 | **0** |

`behind=0` confirma que los tres HEAD fuente son ancestros del branch #46. El #43 quedó cerrado automáticamente como integrado en la base #46; no se fusionó a `main`. #37 y #41 aún requieren retarget/cierre administrativo.

## 4. Reconciliación de archivos de #37/#40

El diff de #37 desde el ancestro común contra su HEAD contiene 18 paths (sin eliminaciones). Se aplicaron cambios fuente no conflictivos y se resolvieron 8 paths tocados también por #43/#46.

| Path | Disposición |
|---|---|
| `.github/workflows/ci.yml` | Se conserva el workflow central de #46, con `prepare-release` único, artefactos SHA-bound, matrices paralelas y gobernanza. El workflow antiguo de #37 no sustituye este orquestador. El benchmark Fixed/Block no se reintroduce como gate de producción. El job Go-inspired de VMA sigue pendiente de reparar al final. |
| `benches/stackful_memory_cycles.rs` | Se conserva la versión modular de #43 con `memory_cycle.rs` y `memory_watchdog.rs`; se añade la validación de crecimiento post-warmup de #37 mediante `memory_cycle_validation.rs`. |
| `benches/stackful_migration.rs` | Se conserva telemetría actual por snapshots reales de worker, dispatches completados y stealing por worker, superior a las métricas antiguas de destino planificado. |
| `benches/stackful_suspension_scale.rs` | Se incorpora el snapshot de contabilidad del allocator glibc al punto de suspensión. |
| `benches/support/counting_allocator.rs` | Se integra la versión con instrumentación feature-gated, atribución de worker/stage y límite de trazas de 8; mantiene contadores de calls/bytes/reallocations. |
| `benches/support/resume_metrics/measure.rs` | Se conserva la medición de #43 que incluye baseline de asignaciones y aserción de cero allocations no terminales; añade los contadores de mmap/mprotect de la versión consolidada. |
| `src/stack/go_inspired/api/cached.rs` | Se conserva el control explícito `LOCAL_FREE` y el fast path de cache de #43; se preservan las demás modificaciones #37 a api/cache/lease/pool. |
| `benches/support/migration_allocator.rs` | Se conserva el módulo del #43 que reutiliza `counting_allocator`, evitando duplicar otro GlobalAlloc. |

### Paths adicionales de #37/#40 restaurados o actualizados

| Path | Resultado |
|---|---|
| `benches/support/memory_cycle_validation.rs` | Integrado y llamado por `memory_cycle.rs`; conserva el gate de crecimiento post-warmup RSS/PSS/VmSize. |
| `benches/support/resume_metrics_dispatch.rs` | Integrada la versión #37 con contabilización de dispatches, asignaciones y latencias por start/resume. |
| `benches/support/vma_snapshot.rs` | Se conserva la actualización #37 de inventario VMA. |
| `docs/benchmarks/f6-1-memory-reclamation.md` | Integrado el informe histórico de reclamación, retención y VMA. |
| `docs/decisions/013-resumable-context-switching.md` | Integrada ADR 013 y su evidencia histórica; su aceptación debe revalidarse sobre el SHA final. |
| `src/stack/go_inspired/tests/trim_tests.rs` | Integradas las pruebas de trim, retención de spans y purge del backend Go-inspired. |

Los otros cambios #37 no conflictivos en `api.rs`, `cache.rs`, `lease.rs` y `pool/returning.rs` también se preservaron desde el árbol fuente.

## 5. Estado que sigue abierto

- La integración de ancestry y archivos está hecha; **no equivale a aceptación funcional**.
- La cobertura de VMA Go-inspired debe comprobarse y reemplazarse donde los filtros antiguos todavía seleccionan pruebas inexistentes.
- `benches/vma_fragmentation.rs`/target todavía debe restaurarse como benchmark Go-inspired equivalente; no debe retirarse el job que lo exige.
- La reconciliación de las rutas de Processor, pump, runqueues, work-stealing, fairness y métricas causales sigue abierta.
- La auditoría de ABI/unsafe, las carreras, panic/shutdown, cardinalidad y los artefactos necesitan revalidación en el candidato final.
- Los fallos acumulados de CI se corregirán **al final en #46**, sin reducir pruebas, samples, repeticiones, umbrales ni assertions.
- Ningún gate F6.1 se declara cerrado por este merge.

## 6. Manifiesto completo de los 71 commits ausentes en la línea original de #41

Estos son exactamente los 71 commits que estaban en la línea #37/#40 desde el ancestro común y no en el HEAD original de #41. Su historia se incorpora por el segundo padre del merge `41e54363132f69e7616223e6bb8eeed144f8d0ef`.

| SHA | Fecha | Mensaje |
|---|---|---|
| `800b5173e97e38ba4c9821f6ef9b8a547dc1fb48` | 2026-12-07 | feat(stack): expose effective production stack size |
| `d3d1340c127cb6bb4cb22ff207f5b25e0393e12e` | 2026-12-07 | feat(stack): expose coordinated allocator purge API |
| `3fe72aebf6ceeebbd5167379204fcab89323e34b` | 2026-12-07 | test(stack): cover public stack size and purge contract |
| `0c6828a5025b3d5db581e204aff4b99ef9a599e3` | 2026-12-07 | bench(stack): add repeated million-routine memory reclamation cycles |
| `5be1ed386bec9ac0b8cf2d1e951a56eaf179220b` | 2026-12-07 | bench(stack): register repeated memory-cycle benchmark |
| `678e60270978c34016de7be06201a026b57e41c8` | 2026-12-07 | ci(stack): run three million-routine memory reclamation cycles |
| `706967e2a68a18a2ec08b6e62db8ee92cd00cc51` | 2026-12-07 | docs(f6.1): define stack memory reclamation contract and evidence |
| `9adff0b152d14214d8316be4965655141cbdb95b` | 2026-12-07 | docs(f6.1): correct memory reclamation terminology |
| `85a4fd636a83b3a9f2e68e1fbb70e8beab9cc2b0` | 2026-12-07 | feat(stack): expose configured warm-span trim target |
| `b6874d007e6fbcf52a45aa0fbd2e7c9a2147615d` | 2026-12-07 | test(stack): assert public warm-span retention policy |
| `c9b3efd02edf7239901b097b84a5e275be325e87` | 2026-12-07 | style(stack): apply rustfmt to memory reclamation changes |
| `71bc0e0721346bc4eedc0963a2dfad51293205d4` | 2026-12-07 | style(stack): apply rustfmt to memory reclamation changes |
| `3311a14bda64a0358949d46e85840a6c4d754eaa` | 2026-12-07 | docs(f6.1): record stack reclamation acceptance follow-up |
| `0631c59a0e8b8e9161168fd2bdbc1fd139c5d16e` | 2026-12-08 | bench(memory): attribute retained virtual mappings after purge |
| `034e63aef490dd4d86a0acb60f6cf7cf235cd5ae` | 2026-12-08 | bench(memory): report suspended counters and post-purge mapping attribution |
| `67be1822d474d3c41e43ec5df0f6cb236a54b275` | 2026-12-08 | fix(bench): snapshot post-purge memory before calculating residuals |
| `4d0db590d534b7722aaef8d603416ad49fe2b1c3` | 2026-12-08 | test(bench): fail on unbounded post-warmup memory growth |
| `ffff8bbaa1784c0366a88bfde536b5e0f52fb298` | 2026-12-08 | docs(memory): record cycle measurements and madvise decision |
| `ef3d3bc3ec46064a4d129ac0049a4b743c7e2914` | 2026-12-08 | fix(bench): satisfy formatting and clippy for memory probes |
| `cb119fa712cd18bb0edb56edd8852ddcda6d3d68` | 2026-12-08 | chore(bench): keep lifecycle benchmark within source policy |
| `5feabe1ddce9bc9544a133c61cf474b9ee092bd9` | 2026-12-08 | chore(bench): satisfy repository source length policy |
| `1bb83869b2cb72a55a03897448de302b0610a9c9` | 2026-12-09 | fix(f6.1): format memory-cycle benchmark |
| `8ebcfc719cfb2a29d2dbc08a1e923d140270fc21` | 2026-12-09 | fix(f6.1): allow shared VMA helper in scale bench |
| `2162e604752cc58adb7271ba982089fed94655f7` | 2026-12-09 | fix(f6.1): use VMA attribution in scale benchmark |
| `8c2edc2f8b5d99e81b5759465aaa2cc4421a8ed1` | 2026-12-09 | feat(f6.1): report VMAs after cardinality pressure trim |
| `008b6b1f45ea2519c7573ec321e124a08fc5dfd4` | 2026-12-09 | style(f6.1): keep memory-cycle benchmark within file limit |
| `4fc4d0023ba105331b41f2f243b9ee00f864c009` | 2026-12-09 | style(f6.1): satisfy benchmark source length guard |
| `29f06bdecd7b04dfe38d2d1040fd33c12b07c1df` | 2026-12-09 | style(f6.1): reduce memory benchmark below 200 lines |
| `b9e796471ff9bd930596027b12e0d3887c1278f9` | 2026-12-09 | feat(f6.1): publish allocator component counters per purge |
| `d3546f3f1a198efd17b35b8866bdf98c725b48fd` | 2026-12-09 | style(f6.1): keep component report under source limit |
| `7f295a00320b10abc5838e9554a562241de4126b` | 2026-12-09 | docs(f6.1): define component memory attribution boundaries |
| `5a7ec7a612de8748b6bfa40804e78e07a37f652c` | 2026-12-09 | style(f6.1): format allocator component evidence line |
| `873dfe9f2a8e7a98202f35b47a7a9f4ca4b89533` | 2026-12-09 | style(f6.1): satisfy 200-line source guard |
| `15116cece55abb9045e77f3304bfa5aa9fea40da` | 2026-12-09 | feat(f6.1): measure stack mmap and protection syscall costs |
| `0f2f49e29cca9aa0f1aa96c8ccdd92dbcc0aac3e` | 2026-12-09 | style(f6.1): retain benchmark source size guard |
| `428298f0257654d2c95eb74da93ca079793713f8` | 2026-12-09 | style(f6.1): format benchmark constructor imports |
| `9f373dcc21f4b6ddf7a39c3a18c9f458e390593c` | 2026-12-09 | Merge PR #39: gate nonterminal resume allocations |
| `bd5ccdb7bbfc2f10505de2bca265d2a012d38514` | 2026-12-09 | docs(f6.1): clarify allocator syscall instrumentation |
| `6fdacc334c74941b2a01d2a03605530b44713330` | 2026-12-09 | Merge PR #38: Go-inspired stack memory reclamation evidence |
| `f6247e1abc03ad0100474dc5d17626770f377486` | 2026-12-09 | fix(stack): use the explicit local-free slot state |
| `de2038534e1df4214a0560448df7a042d91de8f9` | 2026-12-09 | fix(bench): add migration allocation instrumentation module |
| `07fd8ce9371d5a1a970a13ff0239e7aa90f54b41` | 2026-12-09 | fix(bench): use migration allocation counters consistently |
| `3f3c002ccf0e8aba4e4adc568b20a8f694193665` | 2026-12-09 | fix(stack): remove stale local slot-state import |
| `a220656ab1f8dc306223299256966300684122d7` | 2026-12-09 | style(stack): format global stack return state updates |
| `fd32632af661a9ddb999fa381084cbe75043de50` | 2026-12-09 | fix(bench): expose shared allocator instrumentation without dead code |
| `2350af4fe28dfe531355c215c94c309d0cc6a698` | 2026-12-09 | style(bench): apply rustfmt to resume measurement module |
| `464a63e003331dfc1ea1e35290686a6fc8261ccb` | 2026-12-09 | style(stack): apply rustfmt to cache imports and state transition |
| `9231e2f29aaf527f157d688972923f321622a267` | 2026-12-09 | style(stack): sort Go-inspired lease imports |
| `a056de8b8189862d5f852ec55c257c783db53885` | 2026-12-09 | style(stack): sort global stack pool imports |
| `d6d20d5f42a5decab1fa7ae83c7038d58aa6c60a` | 2026-12-09 | fix(bench): remove unused VMA model import |
| `f0de7d4225c4119211ce16f18eaeb8e0532ed992` | 2026-12-09 | fix(bench): remove unused mutable resume latency binding |
| `559713fef116dcfeb36f67f2998dfa62d143a64f` | 2026-12-09 | bench(memory): report glibc allocator accounting at suspension |
| `18a027748e70ea95ebef6921430617a01d29679d` | 2026-12-09 | merge(f6.1): reconcile memory reclamation base with evidence audit |
| `84c98c0e33eb6c48fb98a3e8d0b64d246a535211` | 2026-12-09 | fix(bench): gate allocation backtrace tracing behind instrumentation feature |
| `3e1a0bb72e5b686c60db243fdf58f689581f6b7d` | 2026-12-09 | fix(bench): gate allocation backtrace tracing behind instrumentation feature |
| `04d177b2f6de3d78310474864f93eb4e3bfd005d` | 2026-12-09 | fix(bench): gate allocation backtrace tracing behind instrumentation feature |
| `0b912c25f36013839c59bf41d9f9250c335486c8` | 2026-12-09 | fix(bench): gate allocation backtrace tracing behind instrumentation feature |
| `3e1781635ec8012671844deef7e83dfcfc97ce2b` | 2026-12-09 | fix(bench): keep trace-only resume counter feature-gated |
| `97b8d7ed957966f8bddcd470535b93946d91eef1` | 2026-12-09 | fix(bench): resolve instrumentation lint without suppressions |
| `81f35ea2dcc4913f149abcdd3f135abba158e9ce` | 2026-12-09 | fix(bench): resolve instrumentation lint without suppressions |
| `9502a749bf59831e35008c379143597921644836` | 2026-12-09 | fix(bench): keep routine count available only to trace feature |
| `aaf5cfb0a0a9285aa0208a6c93f954661b15b5e6` | 2026-12-09 | style(bench): apply rustfmt to memory and resume metrics |
| `bf261d0e7c04d6d4693f8d08d566d61bae415194` | 2026-12-09 | style(bench): apply rustfmt to memory and resume metrics |
| `e0678be62b53fb02a64575181daf8ebf3beaf940` | 2026-12-09 | refactor(bench): keep memory audit under source size limit |
| `af04d7c1a771b81309e23eff452e6b4015815ddb` | 2026-12-09 | bench(memory): report full stack metrics snapshots in compact summary |
| `f47c0ff6088a00f1690608837a0a8b104b889ea3` | 2026-12-09 | fix(bench): correct memory audit formatting and trailing semicolon |
| `a99024394df460d470638d9a29bff9ef55c385a6` | 2026-12-09 | docs(memory): record integrated three-cycle VMA audit evidence |
| `36e5e941c2910366b2eab1b57fdbda02e9b78531` | 2026-12-09 | ci: avoid duplicate push and pull-request runs for feature branches |
| `9287d43ed4f3d7235e4e6750443d05855c457f6c` | 2026-12-09 | docs(adr-013): record verified stack VMA reclamation evidence |
| `f6fdb05491b95c67b6d66bc0c08595cfa5dcac88` | 2026-12-09 | docs(memory): correct per-cycle VMA inventory totals |
| `45b74915a308efd24983b220218ea172a2d80fc7` | 2026-12-12 | Merge pull request #40 from programadorkevinsvega-sys/feat/f6-1-complete-evidence-audit |

**Cierre:** #46 es ahora el punto que contiene ambas líneas históricas (#37/#40 y #41/#43). Los PR fuente pueden cerrarse como integrados en #46, pero no se cierra ningún gate de aceptación F6.1 y no se fusiona #46 a `main`.


## 8. Worker-owned execution follow-up in the consolidated branch

Processor-local scheduling state was removed; worker-owned autonomous dispatch was enabled by default; selected lifecycle tests and stackful benchmarks were migrated away from pump-driven dispatch. Full source map and open verification requirements are recorded in [f6-1-worker-autonomous-dispatch-review.md](f6-1-worker-autonomous-dispatch-review.md). The 71-commit ancestry merge remains valid; this follow-up does not close the ABI, stealing, race, memory, or CI gates.
