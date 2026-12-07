<script>
  import {
    SlidersHorizontal,
    X,
    KeyRound,
    Brain,
    Eye,
    EyeOff,
    RefreshCw,
    AlertTriangle,
    ChevronDown,
    Sparkles,
    Trash2,
    BookOpen,
    Lightbulb,
    Gauge,
    Plus,
    Pencil,
    Pause,
    Play,
    RotateCcw,
    ArrowLeftRight,
    Check,
  } from "@lucide/svelte";
  import { MODELOS_GEMINI, MODELOS_OPENAI } from "../constants.js";

  let {
    settings = $bindable(),
    aiStatus,
    nuevaOpenAiKey = $bindable(""),
    nuevaGeminiKey = $bindable(""),
    mostrarOpenAiKey = $bindable(false),
    mostrarGeminiKey = $bindable(false),
    diagnosticoIa = null,
    cargandoDiagnosticoIa = false,
    ambitoDiagnosticoIa = "*",
    defensorArchivo = "",
    consolidandoIa = false,
    onRefrescarDiagnosticoIa = null,
    onConsolidarMemoriaIa = null,
    onAgregarHechoIa = null,
    onEliminarHechoIa = null,
    onEliminarItemPlaybookIa = null,
    onGestionarCriterioIa = null,
    onEliminarAliasIa = null,
    onConfigurarCompletitudCampoIa = null,
    onReiniciarMemoriaAmbito = null,
    onGuardarConfigIa,
    onCerrar,
  } = $props();

  let tabActiva = $state("conexion");
  let consolidandoAmbito = $state("");
  let eliminandoId = $state("");
  let nuevoHechoAmbito = $state("*");
  let nuevoHechoCategoria = $state("observaciones");
  let nuevoHechoTexto = $state("");
  let agregandoHecho = $state(false);
  let editandoCriterioKey = $state("");
  let textoEdicionCriterio = $state("");
  let procesandoCriterioKey = $state("");
  let procesandoCompletitudCampo = $state("");
  let confirmandoReinicioAmbito = $state(false);
  let reiniciandoAmbito = $state(false);
  let tabConexionEl = $state(null);
  let tabAprendizajeEl = $state(null);

  const SECCIONES_PLAYBOOK = [
    { clave: "siglas_y_despachos", titulo: "Siglas y despachos" },
    { clave: "criterios_realizada_motivo", titulo: "Criterios SI/NO y motivos" },
    { clave: "estilo_observaciones", titulo: "Estilo de observaciones" },
    { clave: "trampas_frecuentes", titulo: "Trampas frecuentes" },
  ];

  $effect(() => {
    if (!consolidandoIa) {
      consolidandoAmbito = "";
    }
  });

  const ETIQUETAS_CAMPO = {
    radicado: "Radicado / Procesado",
    tipo: "Tipo de audiencia",
    fecha: "Fecha",
    hora: "Hora",
    juzgado: "Juzgado",
    realizada: "Realizada (SI/NO)",
    motivo: "Motivo de aplazamiento",
    observaciones: "Observaciones",
    completitud: "Completitud / Campos obligatorios",
    general: "General",
  };

  function etiquetaCampoDiagnostico(campo) {
    const clave = String(campo || "").trim().toLowerCase();
    return ETIQUETAS_CAMPO[clave] || campo;
  }

  function obtenerEstadoCampo(m) {
    const evals = Number(m?.evaluaciones ?? 0);
    const ewma = Number(m?.precision_ewma ?? 0);
    const q10 = Number(m?.confianza_q10 ?? 0);

    if (evals === 0) {
      return {
        texto: "Sin datos",
        clase: "is-neutral",
        detalle: "Aún no se han evaluado extracciones en este campo.",
      };
    }
    if (m?.drift_activo) {
      return {
        texto: "En revisión",
        clase: "is-err",
        detalle: "Se detectó una caída reciente en la precisión (alerta de deriva).",
      };
    }
    if (evals < 3) {
      return {
        texto: "Aprendiendo",
        clase: "is-info",
        detalle: "Aún hay pocas evaluaciones para confirmar su fiabilidad.",
      };
    }
    if (ewma < 0.65 || q10 < 0.4) {
      return {
        texto: "Baja",
        clase: "is-err",
        detalle: "La IA suele requerir correcciones en este campo.",
      };
    }
    if (ewma < 0.85 || q10 < 0.65) {
      return {
        texto: "Mejorable",
        clase: "is-warn",
        detalle: "Precisión intermedia; seguirá mejorando con tus correcciones.",
      };
    }
    return {
      texto: "Confiable",
      clase: "is-ok",
      detalle: "Alta precisión sostenida en las últimas extracciones.",
    };
  }

  function textoEstadoMemoria(presion) {
    const p = Number(presion ?? 0);
    if (p >= 1.2) return "Listo para resumir";
    if (p >= 0.5) return "Acumulando cambios";
    return "Memoria al día";
  }

  function formatoReglaEstado(estado) {
    switch (String(estado || "").toLowerCase()) {
      case "activa":
        return { texto: "Activa", clase: "is-ok" };
      case "prueba":
        return { texto: "En prueba", clase: "is-warn" };
      case "cuarentena":
        return { texto: "En pausa", clase: "is-err" };
      default:
        return { texto: "Pendiente", clase: "is-neutral" };
    }
  }

  let reglasActivasTotal = $derived(
    (diagnosticoIa?.reglas_por_estado?.activa ?? 0) +
      (diagnosticoIa?.reglas_por_estado?.prueba ?? 0)
  );

  let totalEvalGlobal = $derived(
    (diagnosticoIa?.aciertos_totales ?? 0) +
      (diagnosticoIa?.correcciones_totales ?? 0)
  );

  let precisionGlobalTexto = $derived(
    totalEvalGlobal > 0
      ? `${Math.round(((diagnosticoIa?.aciertos_totales ?? 0) / totalEvalGlobal) * 100)}%`
      : "Sin datos"
  );

  let totalAbrevAprendidas = $derived(
    (diagnosticoIa?.alias_validados?.length ?? 0) +
      (diagnosticoIa?.patrones_abreviacion?.length ?? 0)
  );

  let ambitoEfectivo = $derived(
    String(diagnosticoIa?.ambito_activo || ambitoDiagnosticoIa || "*").trim() || "*"
  );

  let opcionesAmbito = $derived.by(() => {
    const mapa = new Map();
    mapa.set("*", "General (todos los defensores)");
    const defArch = String(defensorArchivo || "").trim();
    if (defArch) {
      mapa.set(defArch.toLowerCase(), defArch);
    }
    for (const d of diagnosticoIa?.defensores_resumen ?? []) {
      const clave = String(d?.clave || "").trim();
      if (clave && clave !== "*") {
        mapa.set(clave, d.nombre || clave);
      }
    }
    for (const p of diagnosticoIa?.presiones_por_defensor ?? []) {
      const clave = String(p?.clave || "").trim();
      if (clave && clave !== "*" && !mapa.has(clave)) {
        mapa.set(clave, p.nombre || clave);
      }
    }
    return Array.from(mapa.entries()).map(([clave, nombre]) => ({ clave, nombre }));
  });

  let criteriosDinamicos = $derived(diagnosticoIa?.criterios_dinamicos ?? []);
  let completitudCampos = $derived(diagnosticoIa?.completitud_campos ?? []);

  function etiquetaAmbitoMemoria(ambito) {
    const a = String(ambito || "").trim();
    if (!a || a === "*") return "General";
    const encontrado = (diagnosticoIa?.defensores_resumen ?? []).find(
      (d) => d.clave === a || d.nombre === a
    );
    return encontrado?.nombre || a;
  }

  function etiquetaTipoCriterio(c) {
    if (c?.tipo_objeto === "heuristica") return "Ajuste automático";
    if (c?.tipo_objeto === "hecho") {
      return c?.origen === "usuario_directo" ? "Fijado por ti" : "Criterio aprendido";
    }
    if (c?.tipo_objeto === "playbook") return "Guía aprendida";
    if (c?.tipo_objeto === "regla") {
      return c?.origen === "base_invariante" ? "Regla inicial" : "Aprendida de tus ediciones";
    }
    return "Criterio";
  }

  function claveCriterio(c) {
    return `${c?.tipo_objeto || ""}:${c?.id || ""}:${c?.ambito || "*"}`;
  }

  function destinoMoverAmbito(c) {
    const act = String(c?.ambito || "*").trim() || "*";
    if (act !== "*") return "*";
    if (ambitoEfectivo !== "*") return ambitoEfectivo;
    const defArch = String(defensorArchivo || "").trim();
    return defArch || "*";
  }

  function iniciarEdicionCriterio(c) {
    editandoCriterioKey = claveCriterio(c);
    textoEdicionCriterio = String(c?.texto || "");
  }

  function cancelarEdicionCriterio() {
    editandoCriterioKey = "";
    textoEdicionCriterio = "";
  }

  async function manejarAccionCriterio(c, accion, textoNuevo = null, ambitoNuevo = null) {
    if (!onGestionarCriterioIa || procesandoCriterioKey) return;
    const k = claveCriterio(c);
    procesandoCriterioKey = k;
    try {
      const ok = await onGestionarCriterioIa({
        accion,
        tipoObjeto: c.tipo_objeto,
        id: c.id,
        textoNuevo,
        ambitoNuevo,
        ambitoActual: ambitoEfectivo,
      });
      if (ok && accion === "editar") {
        cancelarEdicionCriterio();
      }
    } finally {
      procesandoCriterioKey = "";
    }
  }

  async function manejarCambiarAmbito(e) {
    const nuevo = String(e?.currentTarget?.value || "*").trim() || "*";
    confirmandoReinicioAmbito = false;
    cancelarEdicionCriterio();
    if (nuevo !== "*") {
      nuevoHechoAmbito = nuevo;
    } else {
      nuevoHechoAmbito = "*";
    }
    await onRefrescarDiagnosticoIa?.(nuevo);
  }

  async function manejarReiniciarAmbito() {
    if (!onReiniciarMemoriaAmbito || reiniciandoAmbito) return;
    reiniciandoAmbito = true;
    try {
      const ok = await onReiniciarMemoriaAmbito(ambitoEfectivo);
      if (ok) {
        confirmandoReinicioAmbito = false;
      }
    } finally {
      reiniciandoAmbito = false;
    }
  }

  async function manejarConfigCompletitud(campo, modo) {
    if (!onConfigurarCompletitudCampoIa || procesandoCompletitudCampo) return;
    procesandoCompletitudCampo = campo;
    try {
      await onConfigurarCompletitudCampoIa({
        ambito: ambitoEfectivo,
        campo,
        modo,
      });
    } finally {
      procesandoCompletitudCampo = "";
    }
  }

  async function manejarEliminarAlias(a) {
    if (!onEliminarAliasIa || !a || eliminandoId) return;
    const key = `alias:${a.campo}:${a.entrada_norm}:${a.canonico}`;
    eliminandoId = key;
    try {
      await onEliminarAliasIa({
        campo: a.campo,
        entradaNorm: a.entrada_norm,
        canonico: a.canonico,
        defensorAlcance: a.defensor_alcance || "*",
        ambitoActual: ambitoEfectivo,
      });
    } finally {
      eliminandoId = "";
    }
  }

  let playbookItemsActivos = $derived.by(() =>
    (diagnosticoIa?.playbook_items ?? []).filter((it) => it && it.activo !== false)
  );

  let playbookPorSeccion = $derived.by(() => {
    const items = playbookItemsActivos;
    return SECCIONES_PLAYBOOK.map((sec) => ({
      ...sec,
      items: items.filter((it) => (it.seccion || "trampas_frecuentes") === sec.clave),
    })).filter((g) => g.items.length > 0);
  });

  let hechosActivos = $derived.by(() =>
    (diagnosticoIa?.hechos_semanticos ?? []).filter((h) => h && h.activo !== false)
  );

  let eficienciaIa = $derived.by(() => {
    const t = diagnosticoIa?.telemetria_eficiencia ?? {};
    const extracciones = Number(t.extracciones_con_telemetria ?? 0);
    const tokensEntrada = Number(t.tokens_entrada_total ?? 0);
    const tokensCacheados = Number(t.tokens_cacheados_total ?? 0);
    const autoverifDisparadas = Number(t.autoverificaciones_disparadas ?? 0);
    const autoverifCambios = Number(t.autoverificaciones_con_cambio ?? 0);
    const pctCache =
      tokensEntrada > 0 ? Math.round((tokensCacheados / tokensEntrada) * 100) : null;
    return {
      extracciones,
      tokensEntrada,
      tokensCacheados,
      autoverifDisparadas,
      autoverifCambios,
      pctCache,
    };
  });

  let calibracionTelemetria = $derived.by(() => {
    const c = diagnosticoIa?.calibracion_telemetria;
    if (!c || typeof c !== "object") return null;
    return {
      muestrasEval: Number(c.muestras_eval ?? 0),
      brierConfianza: Number(c.brier_confianza ?? 0),
      eceConfianza: Number(c.ece_confianza ?? 0),
      brierSuficiencia: Number(c.brier_suficiencia ?? 0),
      confianzaMediaPredicha: Number(c.confianza_media_predicha ?? 0),
      tasaAciertoObservada: Number(c.tasa_acierto_observada ?? 0),
      sobreconfianzaNeta: Number(c.sobreconfianza_neta ?? 0),
    };
  });

  async function manejarEliminarItemPlaybook(itemId) {
    if (!itemId || !onEliminarItemPlaybookIa || eliminandoId) return;
    eliminandoId = itemId;
    try {
      await onEliminarItemPlaybookIa(itemId);
    } finally {
      eliminandoId = "";
    }
  }

  async function manejarEliminarHecho(hechoId) {
    if (!hechoId || !onEliminarHechoIa || eliminandoId) return;
    eliminandoId = hechoId;
    try {
      await onEliminarHechoIa(hechoId);
    } finally {
      eliminandoId = "";
    }
  }

  async function manejarAgregarHecho(e) {
    e?.preventDefault();
    const texto = nuevoHechoTexto.trim();
    if (!texto || !onAgregarHechoIa || agregandoHecho) return;
    agregandoHecho = true;
    try {
      const ok = await onAgregarHechoIa({
        ambito: nuevoHechoAmbito,
        categoria: nuevoHechoCategoria,
        contenido: texto,
      });
      if (ok !== false) {
        nuevoHechoTexto = "";
      }
    } finally {
      agregandoHecho = false;
    }
  }

  function manejarKeydownTab(e) {
    if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
      e.preventDefault();
      if (tabActiva === "conexion") {
        tabActiva = "aprendizaje";
        tabAprendizajeEl?.focus();
      } else {
        tabActiva = "conexion";
        tabConexionEl?.focus();
      }
    } else if (e.key === "Home") {
      e.preventDefault();
      tabActiva = "conexion";
      tabConexionEl?.focus();
    } else if (e.key === "End") {
      e.preventDefault();
      tabActiva = "aprendizaje";
      tabAprendizajeEl?.focus();
    }
  }
</script>

<div class="modal-header">
  <h2 id="dialog-heading" class="modal-title">
    <SlidersHorizontal size={15} />
    <span>Inteligencia Artificial y Aprendizaje</span>
  </h2>
  <button
    type="button"
    class="mini-icon-btn"
    aria-label="Cerrar"
    onclick={onCerrar}
  >
    <X size={15} />
  </button>
</div>

<div class="modal-body scroller ia-modal-body">
  <div class="ia-modal-tabs" role="tablist" aria-label="Secciones de Inteligencia Artificial">
    <button
      bind:this={tabConexionEl}
      id="ia-tab-conexion"
      type="button"
      role="tab"
      aria-selected={tabActiva === "conexion"}
      aria-controls="ia-panel-conexion"
      tabindex={tabActiva === "conexion" ? 0 : -1}
      class="ia-modal-tab {tabActiva === 'conexion' ? 'active' : ''}"
      onclick={() => (tabActiva = "conexion")}
      onkeydown={manejarKeydownTab}
    >
      <KeyRound size={14} />
      <span>Conexión y ajustes</span>
    </button>

    <button
      bind:this={tabAprendizajeEl}
      id="ia-tab-aprendizaje"
      type="button"
      role="tab"
      aria-selected={tabActiva === "aprendizaje"}
      aria-controls="ia-panel-aprendizaje"
      tabindex={tabActiva === "aprendizaje" ? 0 : -1}
      class="ia-modal-tab {tabActiva === 'aprendizaje' ? 'active' : ''}"
      onclick={() => (tabActiva = "aprendizaje")}
      onkeydown={manejarKeydownTab}
    >
      <Brain size={14} />
      <span>Aprendizaje y memoria</span>
      {#if diagnosticoIa?.drift_campos_activos?.length > 0}
        <span class="ia-diag-pill is-warn">Revisar</span>
      {:else if reglasActivasTotal > 0}
        <span class="ia-tab-badge">{reglasActivasTotal}</span>
      {/if}
    </button>
  </div>

  {#if tabActiva === "conexion"}
    <div
      id="ia-panel-conexion"
      role="tabpanel"
      aria-labelledby="ia-tab-conexion"
      class="ia-tab-panel"
    >
      <section class="ia-config-section">
        <h3 class="ia-section-title">Proveedor y clave de acceso</h3>

        <div class="ia-status-banner">
          {#if aiStatus.configured}
            <span class="ia-diag-pill is-ok">Conectado</span>
            <span class="ia-status-text">
              Activo:
              <strong>{aiStatus.provider === "gemini" ? "Google Gemini" : "OpenAI"}</strong>
              · {aiStatus.model}
            </span>
          {:else}
            <span class="ia-diag-pill is-warn">Sin clave API</span>
            <span class="ia-status-text">
              Configura una clave de OpenAI o Google Gemini para habilitar el autocompletado.
            </span>
          {/if}
        </div>

        <div class="field-group">
          <span class="field-label">Proveedor</span>
          <div class="segmented-control" role="radiogroup" aria-label="Proveedor de IA">
            <button
              type="button"
              role="radio"
              aria-checked={settings.provider === "openai"}
              class="segmented-option {settings.provider === 'openai' ? 'is-si' : ''}"
              onclick={() => (settings.provider = "openai")}
            >
              <span>OpenAI</span>
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={settings.provider === "gemini"}
              class="segmented-option {settings.provider === 'gemini' ? 'is-si' : ''}"
              onclick={() => (settings.provider = "gemini")}
            >
              <span>Google Gemini</span>
            </button>
          </div>
        </div>

        {#if settings.provider === "openai"}
          <div class="field-group">
            <div class="field-header">
              <label class="field-label" for="openai-model">Modelo de OpenAI</label>
              <span class="shortcut-hint">Selecciona uno o escríbelo abajo</span>
            </div>
            <div class="model-presets-wrap">
              {#each MODELOS_OPENAI as m}
                <button
                  type="button"
                  class="preset-btn {settings.openai_model === m ? 'active' : ''}"
                  onclick={() => (settings.openai_model = m)}
                >
                  {m}
                </button>
              {/each}
            </div>
            <input
              id="openai-model"
              type="text"
              class="input"
              bind:value={settings.openai_model}
              autocorrect="off"
              autocapitalize="none"
              spellcheck="false"
            />
          </div>

          <div class="field-group">
            <label class="field-label" for="openai-key">
              Clave API de OpenAI {aiStatus.has_openai_key ? `(${aiStatus.masked_openai_key} — guardada)` : ""}
            </label>
            <div class="input-with-icon">
              <input
                id="openai-key"
                type={mostrarOpenAiKey ? "text" : "password"}
                class="input has-trailing"
                bind:value={nuevaOpenAiKey}
                autocomplete="new-password"
                autocorrect="off"
                autocapitalize="none"
                spellcheck="false"
                placeholder={aiStatus.has_openai_key ? "Deja vacío para conservar la clave actual" : "sk-..."}
              />
              <button
                type="button"
                class="password-reveal-btn"
                aria-pressed={mostrarOpenAiKey}
                aria-label="Mostrar u ocultar clave"
                onclick={() => (mostrarOpenAiKey = !mostrarOpenAiKey)}
              >
                {#if mostrarOpenAiKey}
                  <EyeOff size={14} />
                {:else}
                  <Eye size={14} />
                {/if}
              </button>
            </div>
            <span class="shortcut-hint">
              Tu clave se guarda únicamente en este equipo y nunca se incluye en respaldos.
            </span>
          </div>
        {:else}
          <div class="field-group">
            <div class="field-header">
              <label class="field-label" for="gemini-model">Modelo de Google Gemini</label>
              <span class="shortcut-hint">Selecciona uno o escríbelo abajo</span>
            </div>
            <div class="model-presets-wrap">
              {#each MODELOS_GEMINI as m}
                <button
                  type="button"
                  class="preset-btn {settings.gemini_model === m ? 'active' : ''}"
                  onclick={() => (settings.gemini_model = m)}
                >
                  {m}
                </button>
              {/each}
            </div>
            <input
              id="gemini-model"
              type="text"
              class="input"
              bind:value={settings.gemini_model}
              autocorrect="off"
              autocapitalize="none"
              spellcheck="false"
            />
          </div>

          <div class="field-group">
            <label class="field-label" for="gemini-key">
              Clave API de Gemini {aiStatus.has_gemini_key ? `(${aiStatus.masked_gemini_key} — guardada)` : ""}
            </label>
            <div class="input-with-icon">
              <input
                id="gemini-key"
                type={mostrarGeminiKey ? "text" : "password"}
                class="input has-trailing"
                bind:value={nuevaGeminiKey}
                autocomplete="new-password"
                autocorrect="off"
                autocapitalize="none"
                spellcheck="false"
                placeholder={aiStatus.has_gemini_key ? "Deja vacío para conservar la clave actual" : "AIza..."}
              />
              <button
                type="button"
                class="password-reveal-btn"
                aria-pressed={mostrarGeminiKey}
                aria-label="Mostrar u ocultar clave"
                onclick={() => (mostrarGeminiKey = !mostrarGeminiKey)}
              >
                {#if mostrarGeminiKey}
                  <EyeOff size={14} />
                {:else}
                  <Eye size={14} />
                {/if}
              </button>
            </div>
            <span class="shortcut-hint">
              Tu clave se guarda únicamente en este equipo y nunca se incluye en respaldos.
            </span>
          </div>
        {/if}
      </section>

      <section class="ia-config-section">
        <h3 class="ia-section-title">Cómo aprende Lokus mientras trabajas</h3>

        <div class="ia-config-toggles">
          <label class="delete-archive-check">
            <input type="checkbox" bind:checked={settings.consolidacion_ia_activa} />
            <div>
              <strong>Organizar lo aprendido automáticamente</strong>
              <div class="shortcut-hint">
                Cuando acumulas varias correcciones, Lokus resume tus preferencias y elimina criterios repetidos en segundo plano.
              </div>
            </div>
          </label>

          <label class="delete-archive-check">
            <input type="checkbox" bind:checked={settings.usar_resumen_consolidado} />
            <div>
              <strong>Recordar tu estilo al llenar audiencias</strong>
              <div class="shortcut-hint">
                Aplica tus criterios y los del defensor activo tanto en Audiencias como en Procesos Masivos. Desactívalo si prefieres empezar sin historial previo.
              </div>
            </div>
          </label>
        </div>
      </section>

      <div class="ia-tab-shortcut-row">
        <button
          type="button"
          class="inline-action-link"
          onclick={() => (tabActiva = "aprendizaje")}
        >
          Ver lo que ha aprendido Lokus
        </button>
      </div>
    </div>
  {:else}
    <div
      id="ia-panel-aprendizaje"
      role="tabpanel"
      aria-labelledby="ia-tab-aprendizaje"
      class="ia-tab-panel"
    >
      <section class="ia-scope-card">
        <div class="ia-learn-header">
          <div class="ia-scope-heading">
            <span class="field-label">Memoria de</span>
            <select
              class="input ia-scope-select"
              aria-label="Ámbito de memoria de la IA"
              value={ambitoEfectivo}
              onchange={manejarCambiarAmbito}
              disabled={cargandoDiagnosticoIa || consolidandoIa || reiniciandoAmbito}
            >
              {#each opcionesAmbito as op (op.clave)}
                <option value={op.clave}>{op.nombre}</option>
              {/each}
            </select>
          </div>
          <div class="ia-scope-toolbar">
            <button
              type="button"
              class="btn btn-subtle ia-diag-refresh-btn"
              disabled={cargandoDiagnosticoIa || consolidandoIa}
              onclick={() => onRefrescarDiagnosticoIa?.(ambitoEfectivo)}
              title="Vuelve a leer las estadísticas guardadas en este equipo. No consume IA ni internet."
            >
              <RefreshCw size={12} />
              <span>{cargandoDiagnosticoIa ? "Cargando..." : "Recargar"}</span>
            </button>
            {#if onReiniciarMemoriaAmbito && !confirmandoReinicioAmbito}
              <button
                type="button"
                class="btn btn-subtle ia-reset-scope-btn"
                disabled={cargandoDiagnosticoIa || consolidandoIa || reiniciandoAmbito}
                onclick={() => (confirmandoReinicioAmbito = true)}
                title="Olvida reglas, hábitos y preferencias previas de este ámbito"
              >
                <RotateCcw size={12} />
                <span>Reiniciar ámbito</span>
              </button>
            {/if}
          </div>
        </div>
        <p class="shortcut-hint">
          Todo lo que ajustes aquí aplica a <strong>{etiquetaAmbitoMemoria(ambitoEfectivo)}</strong>.
          Nada es definitivo: puedes editar, pausar o borrar cualquier criterio en cualquier momento.
        </p>
      </section>

      {#if confirmandoReinicioAmbito}
        <div class="ia-reset-confirm-bar" role="alert">
          <span class="ia-reset-confirm-text">
            ¿Reiniciar memoria de <strong>{etiquetaAmbitoMemoria(ambitoEfectivo)}</strong>? Se limpiarán sus criterios y preferencias acumuladas.
          </span>
          <div class="ia-reset-confirm-actions">
            <button
              type="button"
              class="btn btn-subtle"
              disabled={reiniciandoAmbito}
              onclick={() => (confirmandoReinicioAmbito = false)}
            >
              Cancelar
            </button>
            <button
              type="button"
              class="btn btn-danger"
              disabled={reiniciandoAmbito}
              onclick={manejarReiniciarAmbito}
            >
              {reiniciandoAmbito ? "Reiniciando..." : "Confirmar reinicio"}
            </button>
          </div>
        </div>
      {/if}

      {#if !diagnosticoIa}
        <p class="ia-diag-empty">
          {cargandoDiagnosticoIa
            ? "Cargando métricas de aprendizaje..."
            : "Aún no hay telemetría registrada en esta sesión."}
        </p>
      {:else}
        <div class="ia-kpi-strip">
          <div class="ia-kpi-card">
            <span class="ia-kpi-label">Precisión global</span>
            <span class="ia-kpi-value">{precisionGlobalTexto}</span>
            <span class="ia-kpi-sub">
              {diagnosticoIa.aciertos_totales} aciertos · {diagnosticoIa.correcciones_totales} correcciones
            </span>
          </div>
          <div class="ia-kpi-card">
            <span class="ia-kpi-label">Reglas activas</span>
            <span class="ia-kpi-value">{reglasActivasTotal}</span>
            <span class="ia-kpi-sub">
              {totalAbrevAprendidas} abreviaciones aprendidas
            </span>
          </div>
          <div class="ia-kpi-card">
            <span class="ia-kpi-label">Perfiles de defensores</span>
            <span class="ia-kpi-value">{diagnosticoIa.perfiles_defensores ?? 0}</span>
            <span class="ia-kpi-sub">
              {diagnosticoIa.conexiones_grafo ?? 0} conexiones de juzgados
            </span>
          </div>
          <div class="ia-kpi-card">
            <span class="ia-kpi-label">Resúmenes creados</span>
            <span class="ia-kpi-value">{diagnosticoIa.consolidaciones_totales ?? 0}</span>
            <span class="ia-kpi-sub">
              {textoEstadoMemoria(diagnosticoIa.presion_consolidacion_global ?? 0)}
            </span>
          </div>
        </div>

        {#if diagnosticoIa.drift_campos_activos?.length > 0}
          <div class="ia-diag-drift-banner" role="status">
            <AlertTriangle size={14} />
            <span>
              Cambios recientes detectados en:
              <strong>
                {diagnosticoIa.drift_campos_activos.map(etiquetaCampoDiagnostico).join(", ")}
              </strong>
            </span>
          </div>
        {/if}

        {#if onAgregarHechoIa}
          <section class="ia-guide-card">
            <h3 class="ia-diag-subtitle ia-subtitle-with-icon">
              <Lightbulb size={13} />
              <span>Enséñale una instrucción a la IA</span>
            </h3>
            <p class="ia-diag-help-note">
              Escribe en español normal cómo quieres que Lokus llene o interprete un campo. Aplica desde la siguiente audiencia.
            </p>
            <form class="ia-add-fact-form" onsubmit={manejarAgregarHecho}>
              <div class="ia-add-fact-row">
                <select
                  class="input ia-add-fact-select"
                  aria-label="Alcance del criterio"
                  bind:value={nuevoHechoAmbito}
                >
                  <option value="*">Aplicar a: Todos los defensores</option>
                  {#if defensorArchivo}
                    <option value={defensorArchivo}>Solo: {defensorArchivo}</option>
                  {/if}
                </select>
                <select
                  class="input ia-add-fact-select"
                  aria-label="Campo del criterio"
                  bind:value={nuevoHechoCategoria}
                >
                  <option value="observaciones">Campo: Observaciones</option>
                  <option value="juzgado">Campo: Juzgado</option>
                  <option value="realizada">Campo: Realizada (SI/NO)</option>
                  <option value="motivo">Campo: Motivo de aplazamiento</option>
                  <option value="tipo">Campo: Tipo de audiencia</option>
                  <option value="completitud">Campo: Qué datos exigir en Masivos</option>
                  <option value="general">Campo: General</option>
                </select>
              </div>
              <div class="ia-add-fact-row">
                <input
                  type="text"
                  class="input ia-add-fact-input"
                  aria-label="Nuevo criterio permanente para la IA"
                  placeholder="Ej: No incluir fechas de aplazamiento futuro en observaciones"
                  bind:value={nuevoHechoTexto}
                  maxlength="240"
                />
                <button
                  type="submit"
                  class="btn btn-solid ia-add-fact-btn"
                  disabled={agregandoHecho || !nuevoHechoTexto.trim()}
                >
                  <Plus size={13} />
                  <span>{agregandoHecho ? "Guardando..." : "Guardar criterio"}</span>
                </button>
              </div>
            </form>
          </section>
        {/if}

        <section class="ia-diag-section">
          <h3 class="ia-diag-subtitle">
            Reglas y ajustes activos ({criteriosDinamicos.length})
          </h3>
          <p class="ia-diag-help-note">
            Son las preferencias y reglas que Lokus aplica hoy en <strong>{etiquetaAmbitoMemoria(ambitoEfectivo)}</strong>. Puedes editarlas, pausarlas o borrarlas aquí mismo.
          </p>
          {#if criteriosDinamicos.length > 0}
            <ul class="ia-diag-rules-list">
              {#each criteriosDinamicos as c (claveCriterio(c))}
                {@const keyCrit = claveCriterio(c)}
                {@const editandoEste = editandoCriterioKey === keyCrit}
                {@const destinoMover = destinoMoverAmbito(c)}
                {@const puedeMoverReal = c.puede_mover && destinoMover !== (c.ambito || "*")}
                <li class="ia-diag-rule-item {c.activo ? '' : 'is-paused'}">
                  <div class="ia-diag-rule-head">
                    <div class="ia-diag-chips">
                      <span class="ia-diag-pill {c.activo ? 'is-ok' : 'is-warn'}">
                        {c.activo ? "Activa" : "En pausa"}
                      </span>
                      <span class="ia-diag-pill {c.ambito === '*' ? 'is-neutral' : 'is-info'}">
                        {etiquetaAmbitoMemoria(c.ambito)}
                      </span>
                      <span class="ia-diag-pill is-neutral">
                        {etiquetaTipoCriterio(c)} · {etiquetaCampoDiagnostico(c.categoria)}
                      </span>
                    </div>
                    {#if onGestionarCriterioIa}
                      <div class="ia-crit-actions">
                        {#if c.puede_editar && !editandoEste}
                          <button
                            type="button"
                            class="btn btn-subtle ia-crit-btn"
                            aria-label="Editar criterio"
                            disabled={Boolean(procesandoCriterioKey)}
                            onclick={() => iniciarEdicionCriterio(c)}
                          >
                            <Pencil size={11} />
                            <span>Editar</span>
                          </button>
                        {/if}
                        {#if c.puede_invertir}
                          <button
                            type="button"
                            class="btn btn-subtle ia-crit-btn"
                            aria-label={c.activo ? "Pausar o invertir heurística" : "Reactivar heurística"}
                            disabled={Boolean(procesandoCriterioKey)}
                            onclick={() => manejarAccionCriterio(c, "invertir")}
                          >
                            {#if c.activo}
                              <Pause size={11} />
                              <span>Pausar</span>
                            {:else}
                              <Play size={11} />
                              <span>Activar</span>
                            {/if}
                          </button>
                        {:else if c.puede_pausar}
                          <button
                            type="button"
                            class="btn btn-subtle ia-crit-btn"
                            aria-label={c.activo ? "Pausar criterio" : "Reactivar criterio"}
                            disabled={Boolean(procesandoCriterioKey)}
                            onclick={() => manejarAccionCriterio(c, c.activo ? "pausar" : "reactivar")}
                          >
                            {#if c.activo}
                              <Pause size={11} />
                              <span>Pausar</span>
                            {:else}
                              <Play size={11} />
                              <span>Activar</span>
                            {/if}
                          </button>
                        {/if}
                        {#if puedeMoverReal}
                          <button
                            type="button"
                            class="btn btn-subtle ia-crit-btn"
                            aria-label="Cambiar alcance del criterio"
                            title={destinoMover === "*" ? "Aplicar a todos los defensores" : `Mover solo a ${etiquetaAmbitoMemoria(destinoMover)}`}
                            disabled={Boolean(procesandoCriterioKey)}
                            onclick={() => manejarAccionCriterio(c, "mover_ambito", null, destinoMover)}
                          >
                            <ArrowLeftRight size={11} />
                            <span>{destinoMover === "*" ? "A todos" : "Solo defensor"}</span>
                          </button>
                        {/if}
                        {#if c.puede_olvidar}
                          <button
                            type="button"
                            class="btn btn-subtle ia-crit-btn ia-crit-forget-btn"
                            aria-label="Olvidar criterio"
                            disabled={Boolean(procesandoCriterioKey)}
                            onclick={() => manejarAccionCriterio(c, "olvidar")}
                          >
                            <Trash2 size={11} />
                            <span>Olvidar</span>
                          </button>
                        {/if}
                      </div>
                    {/if}
                  </div>
                  {#if editandoEste}
                    <div class="ia-crit-edit-row">
                      <input
                        type="text"
                        class="input ia-crit-edit-input"
                        aria-label="Editar texto del criterio"
                        bind:value={textoEdicionCriterio}
                        maxlength="240"
                      />
                      <button
                        type="button"
                        class="btn btn-solid ia-crit-save-btn"
                        aria-label="Guardar edición de criterio"
                        disabled={Boolean(procesandoCriterioKey) || textoEdicionCriterio.trim().length < 6}
                        onclick={() => manejarAccionCriterio(c, "editar", textoEdicionCriterio)}
                      >
                        <Check size={12} />
                        <span>Guardar</span>
                      </button>
                      <button
                        type="button"
                        class="btn btn-subtle ia-crit-cancel-btn"
                        onclick={cancelarEdicionCriterio}
                      >
                        Cancelar
                      </button>
                    </div>
                  {:else}
                    <p class="ia-diag-rule-text">{c.texto}</p>
                  {/if}
                </li>
              {/each}
            </ul>
          {:else}
            <p class="ia-diag-empty">
              Todavía no hay reglas ni ajustes guardados para este ámbito.
            </p>
          {/if}

          {#if totalAbrevAprendidas > 0}
            <div class="ia-abrev-block">
              <span class="field-label">Abreviaciones y siglas que Lokus ya reconoce</span>
              <div class="ia-diag-chips">
                {#each diagnosticoIa.alias_validados ?? [] as a}
                  <span class="ia-diag-pill ia-alias-pill">
                    <span>{a.entrada_norm} &rarr; {a.canonico}</span>
                    {#if onEliminarAliasIa}
                      <button
                        type="button"
                        class="ia-pill-remove-btn"
                        aria-label="Olvidar abreviación {a.entrada_norm}"
                        title="Olvidar esta abreviación"
                        onclick={() => manejarEliminarAlias(a)}
                      >
                        <X size={10} />
                      </button>
                    {/if}
                  </span>
                {/each}
                {#each diagnosticoIa.patrones_abreviacion ?? [] as pat}
                  <span class="ia-diag-pill is-info">
                    {pat.patron_entrada} &rarr; {pat.patron_canonico}
                  </span>
                {/each}
              </div>
            </div>
          {/if}
        </section>

        <section class="ia-consolidate-card">
          <h3 class="ia-diag-subtitle">
            <Sparkles size={13} />
            <span>Resumir y ordenar memoria</span>
          </h3>
          <p class="shortcut-hint">
            Pide a la IA compactar tus correcciones acumuladas en un resumen breve y eliminar reglas duplicadas.
          </p>

          <div class="ia-consolidate-actions">
            <div class="ia-consolidate-option">
              <button
                type="button"
                class="btn btn-subtle ia-consolidate-btn"
                disabled={consolidandoIa || !aiStatus.configured || !defensorArchivo.trim()}
                onclick={() => {
                  consolidandoAmbito = "defensor";
                  onConsolidarMemoriaIa?.(defensorArchivo.trim());
                }}
              >
                <span>
                  {consolidandoIa && consolidandoAmbito === "defensor"
                    ? "Consolidando..."
                    : "Consolidar perfil del defensor"}
                </span>
              </button>
              <span class="shortcut-hint">
                {#if defensorArchivo.trim()}
                  Solo para {defensorArchivo.trim()} (su estilo y siglas habituales).
                {:else}
                  Abre una planilla con defensor asignado para habilitar esta opción.
                {/if}
              </span>
            </div>

            <div class="ia-consolidate-option">
              <button
                type="button"
                class="btn btn-subtle ia-consolidate-btn"
                disabled={consolidandoIa || !aiStatus.configured}
                onclick={() => {
                  consolidandoAmbito = "general";
                  onConsolidarMemoriaIa?.("*");
                }}
              >
                <span>
                  {consolidandoIa && consolidandoAmbito === "general"
                    ? "Consolidando..."
                    : "Consolidar reglas generales"}
                </span>
              </button>
              <span class="shortcut-hint">
                Reglas compartidas para todos los defensores (criterios comunes).
              </span>
            </div>
          </div>

          {#if !aiStatus.configured}
            <p class="shortcut-hint ia-consolidate-note">
              Requiere una clave API configurada en Conexión y ajustes.
            </p>
          {/if}

          <div class="ia-resumen-inline">
            <h4 class="ia-playbook-group-title">Perfiles resumidos</h4>
            {#if diagnosticoIa.perfiles_sinteticos?.length > 0}
              <ul class="ia-diag-rules-list">
                {#each diagnosticoIa.perfiles_sinteticos as p}
                  <li class="ia-diag-rule-item">
                    <div class="ia-diag-rule-head">
                      <span class="ia-diag-pill {p.ambito === '*' ? 'is-ok' : 'is-info'}">
                        {p.ambito === "*" ? "General (todos los defensores)" : (p.nombre_mostrar || p.ambito)}
                      </span>
                      <span class="ia-diag-rule-meta">
                        v{p.version ?? 1}{p.ultima_actualizacion ? ` · ${p.ultima_actualizacion.slice(0, 10)}` : ""}
                      </span>
                    </div>
                    <p class="ia-diag-rule-text">{p.resumen}</p>
                  </li>
                {/each}
              </ul>
            {:else}
              <p class="ia-diag-empty">
                Aún no hay resúmenes generados. Pulsa uno de los botones de arriba cuando acumules correcciones.
              </p>
            {/if}
          </div>
        </section>

        {#if diagnosticoIa.metricas_por_campo?.length > 0 || diagnosticoIa.metricas_por_modelo?.length > 0}
          <details class="ia-tech-details ia-perf-details">
            <summary class="ia-perf-summary">
              <span>Precisión por campo y modelos usados ({precisionGlobalTexto})</span>
              <ChevronDown size={13} class="ia-diag-chevron" />
            </summary>
            <div class="ia-diag-body ia-adv-stack">
              {#if diagnosticoIa.metricas_por_campo?.length > 0}
                <section class="ia-diag-section">
                  <h3 class="ia-diag-subtitle">Precisión por campo</h3>
                  <p class="ia-diag-help-note">
                    <strong>Acierto reciente</strong> muestra qué tan bien acertó en las últimas audiencias.
                    <strong>Fiabilidad mínima</strong> es una estimación prudente que sube conforme acumula más evaluaciones.
                  </p>
                  <div class="ia-diag-table-wrap">
                    <table class="ia-diag-table">
                      <thead>
                        <tr>
                          <th>Campo</th>
                          <th class="num">Revisadas</th>
                          <th class="num">Acierto reciente</th>
                          <th class="num">Fiabilidad mínima</th>
                          <th>Estado</th>
                        </tr>
                      </thead>
                      <tbody>
                        {#each diagnosticoIa.metricas_por_campo as m}
                          {@const estado = obtenerEstadoCampo(m)}
                          <tr>
                            <td>{etiquetaCampoDiagnostico(m.campo)}</td>
                            <td class="num" title="{m.aciertos} aciertos · {m.correcciones} correcciones">
                              {m.evaluaciones}
                            </td>
                            <td class="num {m.evaluaciones === 0 ? 'is-muted' : ''}">
                              {m.evaluaciones === 0 ? "—" : `${Math.round((m.precision_ewma ?? 0) * 100)}%`}
                            </td>
                            <td class="num {m.evaluaciones === 0 ? 'is-muted' : ''}">
                              {m.evaluaciones === 0 ? "—" : `${Math.round((m.confianza_q10 ?? 0) * 100)}%`}
                            </td>
                            <td>
                              <span class="ia-diag-pill {estado.clase}" title={estado.detalle}>
                                {estado.texto}
                              </span>
                            </td>
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>
                </section>
              {/if}

              {#if diagnosticoIa.metricas_por_modelo?.length > 0}
                <section class="ia-diag-section">
                  <h3 class="ia-diag-subtitle">Modelos evaluados</h3>
                  <div class="ia-diag-chips">
                    {#each diagnosticoIa.metricas_por_modelo as mod}
                      <span class="ia-diag-pill">
                        {mod.clave} · {Math.round((mod.precision_media ?? 0) * 100)}% acierto ({mod.aciertos}/{mod.evaluaciones})
                      </span>
                    {/each}
                  </div>
                </section>
              {/if}
            </div>
          </details>
        {/if}

        <details class="ia-tech-details ia-advanced-details">
          <summary class="ia-tech-summary">
            <span>Detalles técnicos y memoria interna (avanzado)</span>
            <ChevronDown size={13} class="ia-diag-chevron" />
          </summary>
          <div class="ia-diag-body ia-adv-stack">
            <section class="ia-diag-section ia-efficiency-section">
              <h3 class="ia-diag-subtitle ia-subtitle-with-icon">
                <Gauge size={13} />
                <span>Eficiencia de caché y verificación</span>
              </h3>
              <div class="ia-diag-metrics-row">
                <div
                  class="ia-diag-metric-box"
                  title="Tokens reutilizados desde caché: {eficienciaIa.tokensCacheados} de {eficienciaIa.tokensEntrada} tokens de entrada"
                >
                  <span class="ia-diag-metric-label">Tokens cacheados</span>
                  <span class="ia-diag-metric-value">
                    {eficienciaIa.pctCache !== null ? `${eficienciaIa.pctCache}%` : "Sin datos"}
                  </span>
                </div>
                <div
                  class="ia-diag-metric-box"
                  title="Autoverificaciones disparadas en {eficienciaIa.extracciones} extracciones medidas"
                >
                  <span class="ia-diag-metric-label">Autoverificaciones</span>
                  <span class="ia-diag-metric-value">{eficienciaIa.autoverifDisparadas}</span>
                </div>
                <div
                  class="ia-diag-metric-box"
                  title="Veces en que la autoverificación ajustó al menos un campo antes de mostrar el resultado"
                >
                  <span class="ia-diag-metric-label">Corregidas por revisión</span>
                  <span class="ia-diag-metric-value">{eficienciaIa.autoverifCambios}</span>
                </div>
              </div>
            </section>

            <section class="ia-diag-section ia-calibration-section">
              <h3 class="ia-diag-subtitle ia-subtitle-with-icon">
                <Gauge size={13} />
                <span>Calibración de confianza</span>
              </h3>
              {#if calibracionTelemetria && calibracionTelemetria.muestrasEval > 0}
                <div class="ia-diag-metrics-row">
                  <div
                    class="ia-diag-metric-box"
                    title="Error cuadrático medio de probabilidad (Brier) en confianza; menor es mejor"
                  >
                    <span class="ia-diag-metric-label">Brier confianza</span>
                    <span class="ia-diag-metric-value">
                      {calibracionTelemetria.brierConfianza.toFixed(3)}
                    </span>
                  </div>
                  <div
                    class="ia-diag-metric-box"
                    title="Error de calibración esperado (ECE) en 5 cubetas; menor es mejor"
                  >
                    <span class="ia-diag-metric-label">ECE confianza</span>
                    <span class="ia-diag-metric-value">
                      {calibracionTelemetria.eceConfianza.toFixed(3)}
                    </span>
                  </div>
                  <div
                    class="ia-diag-metric-box"
                    title="Brier de suficiencia de información; menor es mejor"
                  >
                    <span class="ia-diag-metric-label">Brier suficiencia</span>
                    <span class="ia-diag-metric-value">
                      {calibracionTelemetria.brierSuficiencia.toFixed(3)}
                    </span>
                  </div>
                  <div
                    class="ia-diag-metric-box"
                    title="Confianza media predicha frente a tasa real de acierto en {calibracionTelemetria.muestrasEval} evaluaciones"
                  >
                    <span class="ia-diag-metric-label">Media / Real</span>
                    <span class="ia-diag-metric-value">
                      {Math.round(calibracionTelemetria.confianzaMediaPredicha * 100)}% / {Math.round(calibracionTelemetria.tasaAciertoObservada * 100)}%
                    </span>
                  </div>
                  <div
                    class="ia-diag-metric-box"
                    title="Diferencia entre confianza media predicha y tasa real de acierto"
                  >
                    <span class="ia-diag-metric-label">Sobreconfianza neta</span>
                    <span class="ia-diag-metric-value">
                      {calibracionTelemetria.sobreconfianzaNeta >= 0 ? "+" : ""}{(calibracionTelemetria.sobreconfianzaNeta * 100).toFixed(1)}%
                    </span>
                  </div>
                  <div class="ia-diag-metric-box">
                    <span class="ia-diag-metric-label">Muestras evaluadas</span>
                    <span class="ia-diag-metric-value">{calibracionTelemetria.muestrasEval}</span>
                  </div>
                </div>
              {:else}
                <p class="ia-diag-empty">
                  Aún no hay evaluaciones suficientes para medir calibración de confianza en este ámbito.
                </p>
              {/if}
            </section>

            <section class="ia-diag-section ia-playbook-section">
              <h3 class="ia-diag-subtitle ia-subtitle-with-icon">
                <BookOpen size={13} />
                <span>Playbook estructurado ({playbookItemsActivos.length})</span>
              </h3>
              {#if playbookPorSeccion.length > 0}
                <div class="ia-playbook-groups">
                  {#each playbookPorSeccion as grupo}
                    <div class="ia-playbook-group">
                      <h4 class="ia-playbook-group-title">
                        {grupo.titulo} ({grupo.items.length})
                      </h4>
                      <ul class="ia-diag-rules-list">
                        {#each grupo.items as it (it.id)}
                          <li class="ia-diag-rule-item">
                            <div class="ia-diag-rule-head">
                              <div class="ia-diag-chips">
                                <span class="ia-diag-pill {it.ambito === '*' ? 'is-ok' : 'is-info'}">
                                  {etiquetaAmbitoMemoria(it.ambito)}
                                </span>
                                <span class="ia-diag-pill is-neutral">
                                  {it.util ?? 0} útil · {it.danino ?? 0} revisar
                                </span>
                              </div>
                              {#if onEliminarItemPlaybookIa}
                                <button
                                  type="button"
                                  class="mini-icon-btn ia-item-remove-btn"
                                  aria-label="Retirar ítem del Playbook"
                                  title="Retirar este ítem del Playbook"
                                  disabled={eliminandoId === it.id || consolidandoIa}
                                  onclick={() => manejarEliminarItemPlaybook(it.id)}
                                >
                                  <Trash2 size={12} />
                                </button>
                              {/if}
                            </div>
                            <p class="ia-diag-rule-text">{it.texto}</p>
                          </li>
                        {/each}
                      </ul>
                    </div>
                  {/each}
                </div>
              {:else}
                <p class="ia-diag-empty">
                  Aún no hay ítems en el Playbook estructurado. Al consolidar correcciones se organizan por sección aquí.
                </p>
              {/if}
            </section>

            <section class="ia-diag-section ia-facts-section">
              <h3 class="ia-diag-subtitle ia-subtitle-with-icon">
                <Lightbulb size={13} />
                <span>Hechos aprendidos ({hechosActivos.length})</span>
              </h3>
              {#if hechosActivos.length > 0}
                <ul class="ia-diag-rules-list">
                  {#each hechosActivos as hecho (hecho.id)}
                    <li class="ia-diag-rule-item">
                      <div class="ia-diag-rule-head">
                        <div class="ia-diag-chips">
                          <span class="ia-diag-pill {hecho.ambito === '*' ? 'is-ok' : 'is-info'}">
                            {etiquetaAmbitoMemoria(hecho.ambito)}
                          </span>
                          {#if hecho.categoria}
                            <span class="ia-diag-pill is-neutral">
                              {etiquetaCampoDiagnostico(hecho.categoria)}
                            </span>
                          {/if}
                          {#if hecho.origen === "usuario_directo"}
                            <span class="ia-diag-pill is-ok">Fijado por ti</span>
                          {/if}
                        </div>
                        {#if onEliminarHechoIa}
                          <button
                            type="button"
                            class="mini-icon-btn ia-item-remove-btn"
                            aria-label="Olvidar hecho aprendido"
                            title="Olvidar este hecho"
                            disabled={eliminandoId === hecho.id || consolidandoIa}
                            onclick={() => manejarEliminarHecho(hecho.id)}
                          >
                            <Trash2 size={12} />
                          </button>
                        {/if}
                      </div>
                      <p class="ia-diag-rule-text">{hecho.contenido}</p>
                    </li>
                  {/each}
                </ul>
              {:else}
                <p class="ia-diag-empty">
                  Aún no hay hechos individuales registrados en memoria.
                </p>
              {/if}
            </section>

            {#if diagnosticoIa.reglas_destacadas?.length > 0}
              <section class="ia-diag-section">
                <h3 class="ia-diag-subtitle">
                  Reglas internas en memoria ({diagnosticoIa.reglas_destacadas?.length ?? 0})
                </h3>
                <ul class="ia-diag-rules-list">
                  {#each diagnosticoIa.reglas_destacadas as r}
                    {@const estRegla = formatoReglaEstado(r.estado)}
                    <li class="ia-diag-rule-item">
                      <div class="ia-diag-rule-head">
                        <span class="ia-diag-pill {estRegla.clase}">
                          {estRegla.texto}
                        </span>
                        <span class="ia-diag-rule-meta">
                          {etiquetaCampoDiagnostico(r.campo_objetivo)}
                          {#if r.defensor_alcance && r.defensor_alcance !== "*"}
                            · {r.defensor_alcance}
                          {/if}
                          · Fiabilidad {Math.round((r.confianza_q10 ?? 0) * 100)}%
                          · {r.aciertos_directos} de {r.impresiones} aciertos
                        </span>
                      </div>
                      <p class="ia-diag-rule-text">{r.regla}</p>
                    </li>
                  {/each}
                </ul>
              </section>
            {/if}

            {#if completitudCampos.length > 0}
              <section class="ia-masivo-rules-card">
                <div class="ia-section-head-inline">
                  <h3 class="ia-diag-subtitle">Anulación manual de campos en Masivos (opcional)</h3>
                </div>
                <p class="ia-diag-help-note">
                  Normalmente no necesitas tocar esto: Lokus aprende automáticamente qué te falta según los casos que pasas con «Enviar así» o descartas con «Falta info».
                </p>
                <div class="ia-mode-legend">
                  <div class="ia-mode-legend-item">
                    <strong>Automático:</strong> Aprende de tus decisiones reales en lotes y audiencias.
                  </div>
                  <div class="ia-mode-legend-item">
                    <strong>Exigir:</strong> Fuerza a separar en «Falta información» si falta el campo.
                  </div>
                  <div class="ia-mode-legend-item">
                    <strong>Opcional:</strong> Nunca frena el caso aunque venga vacío.
                  </div>
                </div>
                <div class="ia-completeness-list">
                  {#each completitudCampos as fc (fc.campo)}
                    <div class="ia-completeness-row">
                      <div class="ia-completeness-info">
                        <span class="ia-completeness-name">{etiquetaCampoDiagnostico(fc.campo)}</span>
                        <span class="ia-completeness-meta">
                          {#if (fc.muestras ?? 0) > 0}
                            Presente en el {Math.round((fc.tasa_presencia ?? 0) * 100)}% de tus casos · {fc.muestras} registros
                          {:else}
                            Sin historial previo aún
                          {/if}
                        </span>
                      </div>
                      <div
                        class="segmented-control segmented-control-3 ia-completeness-seg"
                        role="group"
                        aria-label="Modo de completitud para {etiquetaCampoDiagnostico(fc.campo)}"
                      >
                        <button
                          type="button"
                          class="seg-btn {(fc.modo_usuario || 'auto') === 'auto' ? 'active' : ''}"
                          disabled={procesandoCompletitudCampo === fc.campo}
                          onclick={() => manejarConfigCompletitud(fc.campo, "auto")}
                        >
                          Automático
                        </button>
                        <button
                          type="button"
                          class="seg-btn {fc.modo_usuario === 'exigir' ? 'active' : ''}"
                          disabled={procesandoCompletitudCampo === fc.campo}
                          onclick={() => manejarConfigCompletitud(fc.campo, "exigir")}
                        >
                          Exigir
                        </button>
                        <button
                          type="button"
                          class="seg-btn {fc.modo_usuario === 'opcional' ? 'active' : ''}"
                          disabled={procesandoCompletitudCampo === fc.campo}
                          onclick={() => manejarConfigCompletitud(fc.campo, "opcional")}
                        >
                          Opcional
                        </button>
                      </div>
                    </div>
                  {/each}
                </div>
              </section>
            {/if}

            <div class="ia-diag-metrics-row">
              <div class="ia-diag-metric-box">
                <span class="ia-diag-metric-label">Ejemplos de acierto</span>
                <span class="ia-diag-metric-value">{diagnosticoIa.ejemplos_positivos_totales ?? 0}</span>
              </div>
              <div class="ia-diag-metric-box">
                <span class="ia-diag-metric-label">Inducciones IA</span>
                <span class="ia-diag-metric-value">{diagnosticoIa.llamadas_induccion_llm_total ?? 0}</span>
              </div>
              <div class="ia-diag-metric-box">
                <span class="ia-diag-metric-label">Patrones en cola</span>
                <span class="ia-diag-metric-value">
                  {diagnosticoIa.clusters_pendientes ?? 0}/{diagnosticoIa.clusters_listos ?? 0}
                </span>
              </div>
              <div class="ia-diag-metric-box">
                <span class="ia-diag-metric-label">Presión global</span>
                <span class="ia-diag-metric-value">
                  {(diagnosticoIa.presion_consolidacion_global ?? 0).toFixed(2)}
                </span>
              </div>
              <div class="ia-diag-metric-box">
                <span class="ia-diag-metric-label">Resp. a preguntas</span>
                <span class="ia-diag-metric-value">
                  {Math.round((diagnosticoIa.tasa_respuesta_aclaraciones ?? 1) * 100)}%
                </span>
              </div>
              <div class="ia-diag-metric-box">
                <span class="ia-diag-metric-label">Alias / Patrones</span>
                <span class="ia-diag-metric-value">
                  {diagnosticoIa.alias_validados?.length ?? 0} / {diagnosticoIa.patrones_abreviacion?.length ?? 0}
                </span>
              </div>
            </div>
          </div>
        </details>
      {/if}
    </div>
  {/if}
</div>

<div class="modal-footer">
  <button type="button" class="btn btn-subtle" onclick={onCerrar}>
    Cancelar
  </button>
  <button type="button" class="btn btn-solid" onclick={onGuardarConfigIa}>
    Guardar cambios
  </button>
</div>
