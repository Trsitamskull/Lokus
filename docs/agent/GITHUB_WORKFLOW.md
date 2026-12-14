# Guía de Git, Pull Requests y Bots de GitHub (Lokus)

Documento operativo derivado de `Plantilla_para_modelos` y adaptado al repositorio **Lokus** (`Trsitamskull/Lokus`, repositorio **público**, pila Rust + Tauri v2 + Svelte 5 + Android).

---

## 1. Regla de oro de comunicación (lenguaje claro)

Cuando el agente hable con el dueño del proyecto sobre **commits**, **Pull Requests (PR)**, **ramas** o **comentarios de bots**:
1. **Vocabulario cotidiano, no técnico:** explicar qué cambia para quien usa Lokus, por qué ayuda y qué se probó, evitando tecnicismos innecesarios.
2. **Si un término técnico es indispensable** (por ejemplo *Pull Request*, *rama* o *CI*), aclararlo en pocas palabras la primera vez.

---

## 2. Flujo de Commits y Pull Requests (el agente ejecuta, tú decides)

El agente prepara ramas, ordena commits y redacta Pull Requests usando `.github/pull_request_template.md`, **pero siempre te pregunta primero en lenguaje sencillo** antes de hacer commit, push, abrir un PR o fusionarlo a `rust-tauri` / `main`.

Antes de pedir permiso, el agente presenta siempre:
1. **Qué cambió** (1 a 3 puntos simples).
2. **Para qué sirve** (el beneficio práctico o fallo evitado).
3. **Qué se probó** (qué verificaciones pasaron y cuáles no aplicaron).
4. **Siguiente paso propuesto** (por ejemplo: subir a una rama nueva y abrir Pull Request para que los bots revisen antes de mezclar con `main`).

> Trabajar con ramas + Pull Requests activa automáticamente las pruebas en GitHub (`.github/workflows/ci.yml`), CodeQL y los revisores IA (CodeRabbit + Greptile) para detectar fallos ocultos antes de afectar la versión principal.

---

## 3. Automatización y Bots de GitHub en Lokus (**Modo Doble Filtro**)

### Estado configurado en el repositorio
| Pieza | Archivo / Ajuste | Qué vigila |
| :--- | :--- | :--- |
| **Pruebas automáticas (CI)** | `.github/workflows/ci.yml` | Build Vite, `audit_ui.py`, Playwright E2E, ingesta, check Android y `cargo test` |
| **Seguridad estática (CodeQL v4)** | `.github/workflows/codeql.yml` | Escaneo semanal y en PRs para `rust` y `javascript-typescript` |
| **Dependabot** | `.github/dependabot.yml` + alertas nativas GitHub | Avisos de seguridad y actualizaciones semanales agrupadas (`npm`, `cargo`, `github-actions`) |
| **Secret Scanning + Push Protection** | Seguridad nativa GitHub | Bloquea el envío accidental de claves API o tokens |
| **CodeRabbit** | `.coderabbit.yaml` | Revisor IA en español (`profile: quiet`, `request_changes_workflow: true` para auto-resolver y aprobar al corregir, pausa tras `3` commits revisados), enfocado en fallos graves |
| **Greptile** | `.greptile/config.json` + `.greptile/rules.md` | Revisor IA en español (`strictness: 3`, `autoApprove` activo hasta riesgo `medium`), enfocado únicamente en errores críticos (`P0`/`P1`) |
| **Releases automáticos** | `release-windows-linux.yml` / `release-android.yml` | Compilación y firma de instaladores y `.apk`/`.aab` al etiquetar versión |

*(Para que CodeRabbit y Greptile comenten en los PRs, el dueño del repositorio solo debe autorizarlos una vez en GitHub).*

### Protocolo para sumar o ajustar bots
1. **Inspeccionar:** confirmar visibilidad del repo (**público**), lenguajes y workflows actuales.
2. **Investigar y comparar** opciones vigentes (revisores IA en PRs, seguridad estática, gestores de dependencias y CI).
3. **Proponer en español claro** costos, privacidad y equilibrio entre **modo ligero** (1 revisor) vs **doble filtro** (CodeRabbit + Greptile).
4. **Configurar solo lo aprobado** por el dueño del repositorio.

---

## 4. Ciclo iterativo de revisión dentro de un Pull Request

1. Abrir el PR en una rama aparte usando `.github/pull_request_template.md`.
2. Leer las pruebas automáticas (`ci.yml`, `codeql.yml`) y los hilos abiertos por CodeRabbit y Greptile, atendiendo **únicamente errores reales graves** (`Major`/`P0`/`P1`, pérdida de datos o seguridad en producción) e ignorando detalles menores cuando CI está en verde.
3. **Traducir al usuario en español claro:** resumir qué fallos reales encontraron los bots y qué avisos son falsas alarmas o detalles menores no bloqueantes.
4. **Corregir en la misma rama del PR** en **1 ronda (máximo 2)** con commits pequeños, volver a verificar localmente (`npm run build`, `cargo test --manifest-path src-tauri/Cargo.toml --offline`, `npm run test:ui`) y subir.
5. **Cierre estándar:** cuando CI/CodeQL estén en verde, se hayan cerrado los fallos reales graves de la ronda y no queden hilos críticos sin resolver, pedir autorización final al usuario para fusionar (`merge`) sin perseguir comentarios menores.

### Vía alternativa para PRs que solo tocan archivos excluidos (ej. `Cargo.lock` o `package-lock.json`)
Si un Pull Request (como una actualización automática de Dependabot) modifica **únicamente** archivos excluidos por `.coderabbit.yaml` y `.greptile/config.json`:
1. **Transparencia total:** no reportar el doble filtro de CodeRabbit + Greptile como completado; aclarar al usuario que los revisores IA no analizan esos archivos por exclusión configurada.
2. **Revisión alternativa obligatoria:** el agente revisa manualmente el `diff` (qué librería sube, qué vulnerabilidad resuelve y que no aparezcan dependencias sospechosas) y comprueba que **CI completo** (`ci.yml`) pase en **verde** (y `codeql.yml` si aplica).
3. **Autorización explícita:** pedir permiso al usuario en palabras sencillas indicando que se aprueba por esta vía alternativa.
