# R-017 — CI coordinado y reutilización de binarios

## Regla obligatoria

Toda validación de un mismo SHA debe ejecutarse bajo **un único workflow coordinador**. No se permite que cada workflow especializado tenga su propio job de preparación o compilación.

### Job único de preparación

El coordinador debe tener un único job de preparación que:

1. Haga checkout del SHA exacto que se va a validar.
2. Aplique el formateo con `cargo fmt --all` y compruebe el resultado con `cargo fmt --all -- --check`. Si el formateo cambia archivos respecto del SHA, la ejecución debe fallar y exigir que el cambio se incorpore al commit; no se deben compilar silenciosamente fuentes distintas del SHA validado.
3. Ejecute Clippy para los targets y combinaciones de features requeridos por el proyecto.
4. Compile, en perfiles optimizados de producción, todos los ejecutables de pruebas y benchmarks que necesiten las campañas coordinadas. La compilación se realiza aquí, no en los jobs consumidores.
5. Publique los ejecutables como artefactos inmutables, junto con un manifiesto que identifique como mínimo SHA, toolchain, target, perfil, features y `RUSTFLAGS`. Las variantes incompatibles deben publicarse en bundles separados y explícitos.

### Jobs consumidores

- Cada job de pruebas o benchmarks debe declarar dependencia del job único de preparación.
- Debe descargar y validar el manifiesto y ejecutar directamente el binario ya compilado. Para pruebas `libtest`, debe invocar el ejecutable de test; para benchmarks, el ejecutable benchmark correspondiente.
- Los jobs consumidores no pueden invocar `cargo run`, `cargo test`, `cargo bench`, `cargo build` ni otros comandos Cargo que vuelvan a compilar. Tampoco pueden ejecutar un fallback que compile si falta un artefacto: deben fallar claramente.
- No se comparten mediciones ni se ejecutan todas las campañas en un mismo runner. Cada campaña mantiene su runner aislado, configuración, matriz, número de muestras, repeticiones, artefactos de resultados y gates.
- Reutilizar binarios no autoriza a reducir, omitir, fusionar ni debilitar pruebas, benchmarks, muestras o criterios de aceptación.

### Orquestación de workflows

- Las campañas especializadas deben convertirse en workflows reutilizables mediante `workflow_call` o integrarse como jobs del coordinador.
- El coordinador es el único punto de entrada automático para PR y push, y debe ofrecer ejecución manual cuando corresponda.
- No se deben disparar workflows independientes que recompilen el mismo SHA. Si se conservan entrypoints históricos, deben delegar en la misma orquestación y no crear una segunda preparación.
- Todos los jobs de campaña deben pertenecer a la misma ejecución coordinada para poder consumir el mismo conjunto de artefactos.

### Alcance y cumplimiento

Esta regla aplica a cualquier PR, rama, push, test, benchmark, comparación de runtimes y campaña futura del repositorio. Una excepción requiere autorización explícita del usuario y documentación de su motivo; no puede introducirse por conveniencia del workflow.

El CI solo se considera correcto cuando se demuestra que existe una sola preparación por ejecución, que todos los consumidores esperan por ella y que ejecutan los binarios correspondientes al mismo SHA y configuración. Un workflow verde que recompila en sus jobs consumidores no cumple esta regla.
