# Decisiones Arquitectónicas de Autoaprendizaje (ADRs) y Validación Externa

> Registro conciso de por qué el motor de IA funciona como está diseñado y cómo se contrastó frente a literatura y repositorios de referencia (revisión `2026-12-01`).

---

## ADR-AI-001: Memoria en 3 Niveles (Episódica, Semántica y Procedimental) + Consolidación Asíncrona
- **Decisión:** Separar `ia_aprendizaje.json` en episodios (`correcciones`, `ejemplos_aciertos`, `cola_induccion`), conocimiento semántico (`hechos_semanticos`, `tabla_alias`, `preferencias_*`, `perfil_completitud_defensor`) y artefactos procedimentales (`reglas`, `playbook_items`, `politica_heuristicas`, `calibrador_*`), ejecutando síntesis en reposo cuando la presión de entropía acumulada lo justifica (`ConsolidacionGuard` RAII).
- **Alternativa rechazada:** Volcar historial crudo ilimitado al prompt o reescribir el system prompt completo en cada interacción (causa *context collapse* y latencia/costo altos).
- **Validación externa:** Coincide con la taxonomía estándar implementada en **Letta / MemGPT** (`Core Memory` editable + almacenamiento externo), **Mem0** (`mem0ai/mem0`: extracción híbrida vector/BM25 + entidades y hechos semánticos persistentes por usuario/sesión) y **LangMem** (`langchain-ai/langmem`: consolidación reflexiva en segundo plano para actualizar memoria semántica y procedimental sin bloquear el *hot path*).

---

## ADR-AI-002: Playbook Estructurado con Operaciones Delta (Estilo ACE)
- **Decisión:** Mantener `playbook_items` por sección y ámbito con límite duro (`30` activos/ámbito) e historial acotado de consolidaciones delta (`fusionar`, `conflicto`, `sintetizar`, `invalidar`), complementado con contadores `util`/`danino` con olvido rápido al fallar (`util = util*2/3`, desactivación en `>= 3` fallos consistentes).
- **Validación externa:** Inspirado directamente en **ACE (*Agentic Context Engineering*, Stanford / UC Berkeley / SambaNova)**, que sustituye resúmenes monolíticos propensos a *brevity bias* por playbooks curados incrementalmente con contadores `helpful/harmful`. *Ajuste propio en Lokus:* se limitó la acumulación histórica de `util` (máx. `12`) y se introdujo decaimiento ante fallos para cumplir el principio de reversibilidad en `<= 4` correcciones consistentes.

---

## ADR-AI-003: Aprendizaje Online + Calibración L2 + Abstención Selectiva antes que *Deep RL* Puro
- **Decisión:** Usar regresión logística online L2 + `AdaGrad` + `BM25 k-NN` (`estadistica_ia.rs`), calibración logística L2 con escepticismo inicial (*cold-start*), detección de deriva **Page-Hinkley** y triaje con abstención (`falta_info_segura`, `posible_falta_info`, `listo_revisar`), descartando redes neuronales DRL (PPO/DQN/Actor-Critic) en esta etapa de bajas muestras por defensor.
- **Validación externa:** Alineado con el ecosistema clásico de flujos no estacionarios (**River** para detección de *concept drift* con Page-Hinkley y aprendizaje incremental; **Vowpal Wabbit** para SGD online y políticas contextuales sub-lineales) y con la literatura de **Uncertainty Calibration + Selective Prediction / Abstention** bajo HITL (*Human-in-the-Loop*), donde la confianza autodeclarada por el LLM no se considera probabilidad real hasta calibrarse con retroalimentación humana.

---

## ADR-AI-004: Bandidos Bernoulli No Estacionarios (`BrazoHeuristica`) y Reglas con Cuarentena en Sombra
- **Decisión:** Modelar cada heurística post-LLM y cada regla de prompt mediante distribuciones Beta con olvido exponencial y tope de tamaño efectivo de muestra (`MAX_ESS_N = 12.0`), atribuyendo crédito causal comparando `raw_llm` vs salida arbitrada vs decisión final del usuario, y aislando reglas sospechosas en `cuarentena` con evaluación en sombra sin eliminar el historial útil ante un error puntual.
- **Validación externa:** Equivalente práctico a **Discounted Thompson Sampling / Sliding-Window Bandits** para entornos no estacionarios, evitando tanto la rigidez de promedios acumulados infinitos como el olvido catastrófico por un solo *outlier*.

---

## ADR-AI-005: Aislamiento Estricto por Defensor, Control de Resurrección LWW y Privacidad PII Local
- **Decisión:** Normalizar identidades sin honoríficos (`normalizar_clave_defensor`), aislar métricas, calibradores, reglas clonadas `base-*`, alias, patrones, completitud y heurísticas por defensor (`"*"` solo como punto de partida heredable si no hay retracción ni preferencia contraria), usar *tombstones*/`resets_por_ambito` LWW en sync y aplicar anonimización lineal local (`Anonimizador`) antes de exportar o sincronizar.
- **Implicación operativa:** Ningún hábito del Defensor A o del Cuaderno General `"*"` puede imponerse si el Defensor B lo corrigió o retractó.

---

## ADR-AI-006: Memoria Técnica Centralizada en `.md` (`AGENTS.md` + `docs/memory/`)
- **Decisión:** Adoptar arquitectura de **Progressive Disclosure + Memory Bank** en `docs/memory/` vinculada obligatoriamente desde `AGENTS.md`, comenzando por el dominio `ai-learning/` y dejando reservada la estructura para `ui/` y otros módulos.
- **Validación externa:** Práctica recomendada para agentes de programación (mantener un `AGENTS.md` claro y modular apoyado en memoria externa indexada por dominio) para reducir consumo innecesario de contexto y evitar regresiones entre sesiones.

---

## ADR-AI-007: Etapa 1 Siempre Activa de Pre-Organización en Orden Documental Consecutivo (`ai.rs` + `masivo.rs` + `ProcesosMasivosView.svelte`)
- **Decisión:** Incorporar antes de la extracción por campo (Etapa 2) una Etapa 1 automática y sin interruptores de UI cuando hay proveedor LLM configurado (omitiendo actas únicas detectadas por `es_acta_judicial_unica`), que divide documentos extensos por ventanas respetando límites seguros entre audiencias multilínea (sin cortar en líneas vacías intermedias ni tras encabezados huérfanos, `7,500` chars con contexto heredado de fecha/columnas), normaliza cada audiencia en párrafo narrativo uniforme con orden fijo (`radicado → fecha → juzgado → hora → realización → observaciones`), **conserva estrictamente el orden consecutivo de aparición del documento original** tanto en backend (`preorganizar_y_segmentar_casos_con_settings`, `ordenar_y_contar_lote`) como en interfaz (`ProcesosMasivosView.svelte` ordenando por `indice` ascendente sin saltos por confianza), y guarda en `CasoMasivo` tanto `texto_original` (redactado para prompt de Etapa 2) como `fuente_documento` (extracto literal anclado al documento original).
- **Salvaguardas contra degradación del aprendizaje y confianza inflada:** Prohibido expandir siglas de despachos (`J2PCA`, `JPMSA`, `CTO`, `MPAL`, `FC`) o inventar campos ausentes en Etapa 1; `normalizar_fecha_iso_explicita`/`normalizar_fecha_iso_con_referencia` validan fechas reales del calendario vía `NaiveDate::from_ymd_opt`; `enriquecer_fragmento_con_contexto` preserva día/mes propios sin año heredando solo el año faltante; `validar_y_sanear_preorganizadas` construye `fuente_literal` exclusivamente desde el segmento documental real (o subcadena literal verificada de la ventana, nunca texto reescrito por el modelo), descarta resúmenes ejecutivos/totales, revierte a `fuente_literal` ante CUI alucinado o contradicción de fecha, hora o realización y recalcula `fecha_orden`/`hora_orden` contrastados contra la fuente (vaciando `hora_orden` ante `"Por fijar"`); `recuperar_audiencias_omitidas_de_ventana` ejecuta emparejamiento global en múltiples pasadas (exacto `CUI+fecha+hora`/`CUI+fecha` antes que respaldo CUI sin cruzar fechas distintas) reconstruyendo el orden exacto del documento; y `resolver_items_ventana_preorganizacion` distingue errores del proveedor (respaldo determinista completo sin exigir señales CUI) de respuestas vacías válidas. En Etapa 2, `extraer_datos_audiencia_con_contexto_y_fuente` usa `expandir_abreviaciones_y_compacto_en_fecha` con la misma fecha de referencia del prompt (respetando el cruce enero/diciembre), envía `<FUENTE_DOCUMENTAL>` en la autoverificación selectiva cuando difiere de la narración, y calcula señales locales, calibración (`verificado_100`) y aprendizaje RL/alias (`texto_fuente_autentica`) directamente contra `fuente_documento`.
