# Filosofía de IA y Autoaprendizaje de Lokus (*AI & Self-Learning Philosophy*)

> **Principio fundamental:** *Nada en la memoria de Lokus es absoluto ni definitivo. Todo conocimiento —reglas, heurísticas, abreviaciones, estilo o criterios de completitud— debe poder aprenderse, verificarse con evidencia, reajustarse y desaprenderse continuamente a partir de la interacción real con cada usuario y defensor.*

---

## 1. Visión del sistema: agente no conservador y adaptable por defensor

Lokus asiste en la extracción, clasificación y registro de audiencias judiciales. En el mundo real de los juzgados y la Defensoría Pública, **las prácticas cambian con el tiempo y varían de un defensor a otro**:

- Un despacho o defensor deja de exigir la fecha futura de aplazamiento en observaciones aunque meses atrás sí la usara.
- Las abreviaciones y siglas cambian según el municipio, circuito o redacción de cada secretaria o remitente.
- La línea que separa una nota "lista para subir" de un caso con "falta de información" **no es universal**: lo que para un usuario es insuficiente (p. ej., falta número de radicado CUI o falta hora), para otro puede ser suficiente con el nombre y la fecha.

Por esta razón, **ninguna regla (`base-*` ni local) ni ninguna preferencia estadística se trata como verdad inmutable**:

1. **Nada inamovible:** Toda regla o heurística del sistema puede editarse, pausarse, invertirse, moverse de ámbito (`General *` ↔ defensor) u olvidarse por completo, propagando *tombstones* LWW y reinicios de ámbito en la sincronización para evitar que hábitos obsoletos resuciten.
2. **Especificidad real por defensor:** Cada defensor tiene su propio cuaderno, métricas por campo, perfil de completitud, calibrador de confianza y brazos heurísticos aislados. Un patrón aprendido o desaprendido para el Defensor A no contamina ni fuerza al Defensor B; el conocimiento compartido (`*`) actúa solo como punto de partida revisable mientras no exista evidencia local contraria.
3. **Postura inicialmente escéptica (*Cold-Start Skepticism*):** Cuando el agente no dispone de suficiente evidencia histórica verificada para un defensor o patrón, debe partir **cauteloso/desconfiado** y no proyectar una falsa seguridad. La confianza solo debe subir cuando la precisión demostrada —calidad, consistencia, relevancia y representatividad— lo respalde; si llegan correcciones contradictorias o deriva (*drift*), la confianza debe decaer rápido y permitir la abstención.
4. **Falta de información como criterio del usuario:** En **Procesos Masivos**, la IA aporta una estimación calibrada de confianza y suficiencia, ordenando de mayor a menor certeza los casos revisables y separando los dudosos; pero **la decisión final es del usuario** (aprobar, editar, añadir comentario opcional o marcar *"Falta info"*). Cada decisión retroalimenta tanto las reglas/preferencias como el perfil empírico de completitud de ese defensor.
5. **Interfaz y textos sin dogmas absolutos:** La interfaz (*Aprendizaje y memoria*) evita presentar reglas o hábitos (como la reprogramación futura en observaciones) como porcentajes fijos o absolutos. Muestra cada criterio de forma dinámica, modificable, invertible y reversible.

---

## 2. Principios complementarios del autoaprendizaje

### 2.1 Frecuencia no equivale a verdad
El sistema distingue entre los valores que aparecen con mucha frecuencia en el histórico (p. ej., un juzgado habitual o una hora frecuente) y los que corresponden al texto actual. La frecuencia orienta o sugiere (nunca alucina un juzgado inexistente en el texto cuando no hay indicio) y jamás anula evidencia explícita contraria.

### 2.2 Aprendizaje diferenciado según el tipo de señal
No todas las interacciones valen lo mismo como evidencia:
- **Aceptación silenciosa (`✓ Enviar` sin cambios):** refuerzo positivo suave sobre la predicción y su banda de confianza.
- **Edición manual de campos:** señal supervisada fuerte que identifica qué campo falló, distingue si la falla provino del modelo crudo o de una heurística post-LLM, y ajusta probabilidades e in-context few-shot sin esperar cientos de turnos.
- **Comentario o criterio explícito del usuario:** señal de alta prioridad (`origen = "usuario_directo"` o `nota_usuario`) que enseña desde la primera corrección (`N = 1`) y orienta qué regla o hábito debe adoptarse o abandonarse.
- **Descarte por falta de información (`✕ Falta info`):** señal negativa explícita para el detector de suficiencia y el perfil de completitud del defensor.

### 2.3 Aprendizaje contextual
Lokus no memoriza valores aislados: modela relaciones entre texto, municipio/prefijo DANE, despacho, tipo de audiencia, causal de aplazamiento, remitente y defensor mediante recuperación híbrida BM25 + trigramas + MMR y grafo de asociaciones incremental.

### 2.4 Reconocimiento de la incertidumbre y abstención válida
Completar campos por relleno cuando falta evidencia genera errores costosos (como inventar el Juzgado 3 Municipal). Reconocer incertidumbre, señalar `campos_dudosos`, preguntar cuando realmente falta contexto o abstenerse de subir un caso dudoso en procesos masivos es un comportamiento correcto y deseable.

### 2.5 Aprendizaje reversible sin hipersensibilidad destructiva
Todo criterio aprendido puede corregirse o revertirse cuando cambia la práctica real del usuario. Mediante decaimiento exponencial acotado (*ESS capping*), ventanas recientes (*EWMA* / *Page-Hinkley*) y cuarentena con evaluación en sombra, un único error atípico no borra todo el historial útil, pero **2 o más correcciones consistentes** bastan para desactivar un hábito o regla obsoleta en ese ámbito.

### 2.6 Evolución individual aislada entre defensores
El aprendizaje se aísla por clave normalizada de defensor. Lo que se comparte entre instalaciones (`aprendizaje_base.json` o paquetes `.lokus`) se integra como evidencia previa revisable, nunca como imposición sobre el criterio propio del defensor activo.

### 2.7 Confianza calibrada basada en evidencia (no confianza cruda del LLM)
El porcentaje que autodeclara un LLM suele estar mal calibrado (sobreconfianza en respuestas inventadas). En Lokus, la confianza mostrada al usuario se estima mediante un calibrador estadístico local entrenado con aciertos y correcciones reales, modulado por:
- Acuerdo o desacuerdo entre el modelo lenguaje y el motor estadístico local;
- Precisión reciente (*EWMA*) y soporte histórico real de ese defensor (**escepticismo en arranque en frío** cuando `n_evidencia` es bajo);
- Integridad y coherencia estructural de campos críticos (p. ej., presencia de dígitos de radicado CUI vs. solo nombre, consistencia `SI/NO` vs. observaciones, y modo `"auto" | "exigir" | "opcional"` definido por el usuario).

### 2.8 Transparencia e inspeccionabilidad
El usuario siempre puede ver por qué cambió un criterio, qué heurísticas, reglas, hechos o abreviaciones están activos para cada ámbito, editar sus textos en lenguaje natural, invertirlos, pausarlos o reiniciar el ámbito completo si desea empezar de cero.

---

## 3. Posición técnica: ¿Por qué calibración, contextual bandits y RLHF ligero antes que *Deep Reinforcement Learning* puro?

En las conversaciones de diseño se planteó investigar *Deep Reinforcement Learning (DRL)* frente al enfoque incremental propuesto como crítica constructiva. La arquitectura actual de Lokus **acepta la crítica práctica sin renunciar a la meta**:

- **Por qué no usar redes neuronales DRL (PPO / DQN / Actor-Critic profundo) desde el día 1:** En una app local de escritorio y móvil, cada defensor genera decenas o pocos cientos de audiencias revisadas (régimen de bajas muestras). Entrenar redes profundas con tan pocos episodios sería inestable, opaco, lento y propenso a olvidar catastróficamente. Además, el cuello de botella real no es explorar un entorno secuencial largo sino **clasificación contextual, estimación/calibración de confianza, alineación con preferencias cambiantes y atribución causal entre prompt y posprocesamiento**.
- **Qué mecanismos inspirados en RL sí aportan valor real inmediato en Lokus:**
  1. **Bandits contextuales / Bernoulli con decaimiento rápido** sobre heurísticas post-LLM (`BrazoHeuristica`) y reglas de prompt, con atribución de crédito comparando `raw_llm` vs. salida final para desactivar automáticamente heurísticas que dañen extracciones correctas.
  2. **Calibración logística online L2** (`CalibradorOnline`) aprendiendo directamente de envíos aprobados, ediciones y descartes por falta de información, con regularización hacia un prior conservador/escéptico cuando hay pocas muestras.
  3. **Aprendizaje inmediato en contexto desde `N = 1`** combinando recuperación contrastiva reciente del defensor, comentarios directos y re-evaluación bajo demanda de casos pendientes en lotes masivos.

Si en el futuro Lokus consolidara miles de trayectorias anonimizadas multi-usuario para aprender una política global de enrutamiento (cuándo abstenerse, cuándo preguntar y qué modelo o heurística activar), esa base calibrada y estructurada servirá como punto de partida natural para evaluar métodos de RL fuera de línea (*Offline RL*).
