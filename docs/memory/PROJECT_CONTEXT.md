# Contexto Operativo del Proyecto — Lokus (`v5.5.0`)

> Resumen mínimo de estado invariable. Para el mapa de documentos vivos, ver [`INDEX.md`](INDEX.md).

## 1. Qué es Lokus y Pila Activa
- **Aplicación:** Lokus — Gestor de Audiencias Judiciales (Defensoría del Pueblo, Colombia).
- **Rama activa:** `rust-tauri` (`v5.5.0`). Legado congelado en `legacy-python`.
- **Stack:**
  - **Backend:** Rust 2021 + Tauri v2 (`umya-spreadsheet`, `reqwest` + `rustls-tls`, `tokio`, `serde`, `chrono`, `regex`, `pdf-extract`, `zip`, `quick-xml`, `base64`, `flate2`).
  - **Frontend:** Svelte 5 (Runes `$state`, `$derived`, `$effect`, `$props`, `$bindable`) + Vite 6 + CSS Variables nativas + `@container` + `@lucide/svelte` (escritorio Linux/Windows/macOS y Android).
  - **Proveedores LLM:** OpenAI (`gpt-5-mini`, `gpt-4o-mini`, `gpt-4o`, etc.) y Google Gemini (`gemini-2.5-flash`, etc.).

## 2. Reglas e Invariantes Inmutables
1. **Plantilla oficial inmutable:** `templates/plantilla_audiencias.xlsx` **nunca** se modifica.
   - Celda `B8` (`B8:Q8`): `"DEFENSOR PÚBLICO: <NOMBRE>"`.
   - Filas `11..=110`: hasta 100 registros; fila `111`: totales (`G111` SI, `I111..P111` motivos, `Q111` NO).
   - Columnas `I..P` (`9..=16`): `[Juez, Fiscalía, Usuario, INPEC, Víctima, ICBF, Defensor Confianza, Defensor Público]`.
2. **Privacidad y secretos:** Prohibido exponer o subir `config/settings.json`, `config/drive_sync.json`, API keys (`openai_api_key`, `gemini_api_key`), tokens OAuth o PII real en archivos rastreados por Git o exportaciones sin anonimizar.
3. **Principio rector de IA:** Ver [`../AI_LEARNING_PHILOSOPHY.md`](../AI_LEARNING_PHILOSOPHY.md) — nada en la memoria de IA es absoluto ni definitivo; el aprendizaje debe ser específico por defensor, escéptico en arranque en frío (*cold-start*), calibrado por evidencia y reversible ante correcciones o deriva.
4. **Higiene de UI:** Ver [`../../DESIGN.md`](../../DESIGN.md) y `.agents/skills/lokus-ui-craft/SKILL.md` (solo tokens `var(--...)`, prohibido Tailwind, conservar `audit_ui.py` sin hallazgos nuevos sobre la línea base `18`).

## 3. Comandos Canónicos de Validación
- **Pruebas Rust (offline):** `cargo test --manifest-path src-tauri/Cargo.toml --offline`
- **Build frontend:** `npm run build`
- **Auditoría de UI:** `python3 .agents/skills/lokus-ui-craft/scripts/audit_ui.py --root src --format json`
- **Pruebas E2E UI (Playwright):** `npm run test:ui`
- **Limpieza segura de Rust debug:** `npm run clean:rust`
