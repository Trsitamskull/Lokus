# Índice Maestro de Memoria Técnica — Lokus (`docs/memory/`)

> **Propósito:** Sistema centralizado de memoria viva (patrón *Progressive Disclosure* + *Memory Bank*) para evitar releer decenas de miles de líneas de código fuente en cada iteración.
> **Regla obligatoria ([AGENTS.md](../../AGENTS.md)):** Leer este índice y el dominio afectado **antes** de inspeccionar código extenso o editar; actualizar los `.md` correspondientes y [`PROGRESS_LOG.md`](PROGRESS_LOG.md) **al concluir** cualquier cambio de arquitectura, decisión técnica o cierre de deuda.

---

## 1. Mapa de Dominios del Proyecto

| Dominio | Ruta | Estado | Qué cubre | Cuándo leerlo |
| :--- | :--- | :--- | :--- | :--- |
| **Contexto global** | [`PROJECT_CONTEXT.md`](PROJECT_CONTEXT.md) | **Activo** | Identidad, stack `rust-tauri`, invariantes inmutables, comandos de validación | Siempre al iniciar una sesión |
| **Bitácora de progreso** | [`PROGRESS_LOG.md`](PROGRESS_LOG.md) | **Activo** | Historial cronológico inverso de cambios, auditorías y pruebas verificadas | Al retomar trabajo o cerrar un hito |
| **Autoaprendizaje IA** | [`ai-learning/ARCHITECTURE.md`](ai-learning/ARCHITECTURE.md) | **Activo** | Mapa de símbolos/líneas (`aprendizaje.rs`, `estadistica_ia.rs`, `ai.rs`, `patrones_abreviacion.rs`, `masivo.rs`, `ingesta.rs`) y pipeline completo | Antes de tocar inferencia, calibración, reglas, memoria o masivo |
| **Decisiones IA (ADRs)** | [`ai-learning/DECISIONS.md`](ai-learning/DECISIONS.md) | **Activo** | ADRs de diseño IA y contrastación con referencias externas (Letta, Mem0, LangMem, ACE, River, VW) | Antes de proponer rediseños o algoritmos nuevos |
| **Auditoría y Roadmap IA** | [`ai-learning/AUDIT_AND_ROADMAP.md`](ai-learning/AUDIT_AND_ROADMAP.md) | **Activo** | Matriz filosofía vs código, correcciones aplicadas y backlog priorizado (`P1`–`P3`) | Para elegir qué mejorar o no romper invariantes |
| **Interfaz (UI / Android)** | [`ui/README.md`](ui/README.md) | *Preparado (a futuro)* | Estructura reservada para componentes Svelte 5, CSS `@container`, responsive Android y flujo visual | Cuando se decida documentar la UI (hoy usar `DESIGN.md`) |
| **Motor Excel y Priors** | *Pendiente (a futuro)* | *Reservado* | `excel.rs`, `models.rs`, `templates/plantilla_audiencias.xlsx`, `paquete.rs` | Crear `docs/memory/excel-core/` cuando se modifique a fondo |
| **Procesos Masivos** | *Pendiente (a futuro)* | *Reservado* | Segmentación `.pdf`/`.docx`/`.txt`, workers, colas y UI masiva (solo la parte de aprendizaje IA está en `ai-learning/`) | Crear `docs/memory/masivo/` cuando se amplíe |
| **Sincronización Nube & Móvil** | *Pendiente (a futuro)* | *Reservado* | Google Drive `appDataFolder`, PKCE, ciclo de vida Android | Ver [`docs/GOOGLE_DRIVE_SYNC.md`](../GOOGLE_DRIVE_SYNC.md) entretanto |

---

## 2. Protocolo de Lectura Progresiva (Ahorro de Contexto)

1. **Inicio de tarea:** Lee [`PROJECT_CONTEXT.md`](PROJECT_CONTEXT.md) + [`PROGRESS_LOG.md`](PROGRESS_LOG.md) (últimas entradas).
2. **Si la tarea toca IA, calibración, reglas, abreviaciones, falta de info o feedback masivo:**
   - Lee [`ai-learning/ARCHITECTURE.md`](ai-learning/ARCHITECTURE.md) para ubicar la función y rango de líneas exacto en lugar de leer `aprendizaje.rs` (18k+ líneas) completo.
   - Revisa [`ai-learning/DECISIONS.md`](ai-learning/DECISIONS.md) y [`ai-learning/AUDIT_AND_ROADMAP.md`](ai-learning/AUDIT_AND_ROADMAP.md) para respetar decisiones tomadas y no reintroducir bugs ya corregidos.
3. **Si la tarea toca reglas legales/Excel o UI:** consulta también `.agents/skills/lokus-judicial-domain/SKILL.md` y [`DESIGN.md`](../../DESIGN.md).
4. **Cierre de tarea:** Actualiza únicamente los `.md` cuyo contrato o estado haya cambiado + añade entrada breve en [`PROGRESS_LOG.md`](PROGRESS_LOG.md). No dupliques código fuente ni resúmenes inflados.
