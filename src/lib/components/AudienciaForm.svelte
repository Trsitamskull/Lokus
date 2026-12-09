<script>
  import {
    Sparkles,
    CheckCircle2,
    XCircle,
    Edit3,
    HelpCircle,
    Plus,
    FilePlus2,
    Upload,
  } from "@lucide/svelte";
  import CustomSelect from "./CustomSelect.svelte";
  import DatePickerInput from "./DatePickerInput.svelte";
  import TimePickerInput from "./TimePickerInput.svelte";
  import {
    TIPOS_AUDIENCIA,
    MOTIVOS_LABELS,
    JUZGADOS_BASE,
    normalizarClaveCatalogo,
    esFechaCalendarioValida,
    obtenerFechaHoyStr,
  } from "../constants.js";

  let {
    archivoActual = null,
    sinPlanillas = false,
    registros = [],
    juzgadosGuardados = [],
    tiposGuardados = [],
    totales,
    aiStatus,
    textoIa = $bindable(""),
    procesandoIa = false,
    errorIa = "",
    modoEdicion = false,
    filaEditando = null,
    numeroEditando = null,
    radicado = $bindable(""),
    juzgadoSeleccionado = $bindable(""),
    juzgadoOtra = $bindable(""),
    tipoSeleccionado = $bindable(""),
    tipoOtra = $bindable(""),
    realizada = $bindable(""),
    fecha = $bindable(""),
    hora = $bindable(""),
    minuto = $bindable(""),
    motivoSeleccionado = $bindable(""),
    observaciones = $bindable(""),
    inputRadicadoEl = $bindable(null),
    formResetTick = 0,
    onSubmit,
    onCancelarEdicion,
    onLimpiar,
    onCrearArchivo = null,
    onAbrirImportar = null,
    onProcesarConIa,
    onAbrirConfigIa,
    onVerTodos,
    onEditarRegistro,
    onAgregarJuzgado,
    onEliminarJuzgado,
    onAgregarTipo,
    onEliminarTipo,
    aclaracionPendiente = null,
    respondiendoAclaracion = false,
    onResponderAclaracion,
    onOmitirAclaracion,
  } = $props();

  let iaTextareaEl = $state(null);
  let timePickerEl = $state(null);
  let notaAclaracion = $state("");
  let clarifyInputEl = $state(null);
  let guardandoJuzgadoOtra = $state(false);
  let guardandoTipoOtra = $state(false);
  let juzgadoOtraInputEl = $state(null);
  let tipoOtraInputEl = $state(null);
  let fechaTouched = $state(false);
  let horaTouched = $state(false);
  let intentoEnviar = $state(false);
  let ultimoResetTick = 0;
  let ultimoAclaracionId = "";

  const ETIQUETAS_CAMPO_IA = {
    realizada: "Realizada",
    motivo: "Motivo",
    juzgado: "Juzgado",
    tipo: "Tipo",
    observaciones: "Observaciones",
    radicado: "Radicado",
    fecha: "Fecha",
    hora: "Hora",
  };

  function etiquetaCampoIa(campo) {
    return ETIQUETAS_CAMPO_IA[campo] || campo;
  }

  function resumirValorDiff(val) {
    const limpio = (val || "").trim();
    if (!limpio) return "vacío";
    return limpio.length > 42 ? `${limpio.slice(0, 39).trimEnd()}...` : limpio;
  }

  $effect(() => {
    const idActual = aclaracionPendiente?.correccion_id || "";
    if (idActual !== ultimoAclaracionId) {
      ultimoAclaracionId = idActual;
      notaAclaracion = "";
    }
  });

  async function enviarNotaAclaracion() {
    if (respondiendoAclaracion) return;
    const texto = notaAclaracion.trim();
    if (!texto) return;
    const ok = await onResponderAclaracion?.(texto, false);
    if (ok !== false) {
      notaAclaracion = "";
    }
  }

  function enfocarCampoOtra(getInputEl, seleccionarNumero = true) {
    setTimeout(() => {
      const el = getInputEl();
      if (!el) return;
      el.focus();
      const val = el.value || "";
      if (seleccionarNumero) {
        const match = /\b\d+\b/.exec(val);
        if (match) {
          el.setSelectionRange(match.index, match.index + match[0].length);
          return;
        }
      }
      el.setSelectionRange(val.length, val.length);
    }, 15);
  }

  function usarJuzgadoComoPlantilla(nombre) {
    juzgadoSeleccionado = "Otra";
    juzgadoOtra = String(nombre || "").trim();
    enfocarCampoOtra(() => juzgadoOtraInputEl, true);
  }

  function usarTipoComoPlantilla(nombre) {
    tipoSeleccionado = "Otra";
    tipoOtra = String(nombre || "").trim();
    enfocarCampoOtra(() => tipoOtraInputEl, true);
  }

  async function guardarJuzgadoDesdeOtra() {
    const limpio = juzgadoOtra.trim().replace(/\s+/g, " ");
    if (!limpio || guardandoJuzgadoOtra) return;
    guardandoJuzgadoOtra = true;
    try {
      const resultado = onAgregarJuzgado ? await onAgregarJuzgado(limpio) : limpio;
      if (resultado === null || resultado === false) return;
      juzgadoSeleccionado =
        typeof resultado === "string" && resultado.trim() ? resultado.trim() : limpio;
      juzgadoOtra = "";
    } finally {
      guardandoJuzgadoOtra = false;
    }
  }

  async function guardarTipoDesdeOtra() {
    const limpio = tipoOtra.trim().replace(/\s+/g, " ");
    if (!limpio || guardandoTipoOtra) return;
    guardandoTipoOtra = true;
    try {
      const resultado = onAgregarTipo ? await onAgregarTipo(limpio) : limpio;
      if (resultado === null || resultado === false) return;
      tipoSeleccionado =
        typeof resultado === "string" && resultado.trim() ? resultado.trim() : limpio;
      tipoOtra = "";
    } finally {
      guardandoTipoOtra = false;
    }
  }

  async function marcarDatoExternoAclaracion() {
    if (respondiendoAclaracion) return;
    const ok = await onResponderAclaracion?.("Dato externo (no estaba en el texto)", true);
    if (ok !== false) {
      notaAclaracion = "";
    }
  }

  $effect(() => {
    if (formResetTick !== ultimoResetTick) {
      ultimoResetTick = formResetTick;
      fechaTouched = false;
      horaTouched = false;
      intentoEnviar = false;
    }
  });

  $effect(() => {
    if (!radicado && !fecha && !hora && !minuto && !realizada && !motivoSeleccionado) {
      fechaTouched = false;
      horaTouched = false;
      intentoEnviar = false;
    }
  });

  let errorFecha = $derived.by(() => {
    if (!(fechaTouched || intentoEnviar)) return "";
    if (!fecha.trim()) return "";
    return esFechaCalendarioValida(fecha)
      ? ""
      : "Ingresa una fecha válida en formato DD/MM/AAAA (2018–2050).";
  });

  let errorRealizada = $derived(
    intentoEnviar && !realizada ? "Selecciona si la audiencia se realizó o no." : ""
  );

  let errorMotivo = $derived(
    intentoEnviar && realizada === "NO" && !motivoSeleccionado
      ? "Selecciona la causal de aplazamiento."
      : ""
  );

  function manejarSubmitFormulario(e) {
    e.preventDefault();
    intentoEnviar = true;
    if (errorFecha) {
      document.getElementById("fecha")?.focus();
      return;
    }
    if (timePickerEl?.obtenerError(true)) {
      timePickerEl.focusHora();
      return;
    }
    if (errorRealizada || errorMotivo) {
      return;
    }
    onSubmit();
  }

  let opcionesJuzgado = $derived.by(() => {
    const vistos = new Set();
    const lista = [
      { value: "", label: "Sin especificar (dejar vacío)", templateable: false },
      {
        value: "Otra",
        label: "Otra (escribir nuevo o usar solo aquí)",
        templateable: false,
      },
    ];
    for (const j of juzgadosGuardados) {
      const k = normalizarClaveCatalogo(j);
      if (k && k !== "otra" && !vistos.has(k)) {
        vistos.add(k);
        lista.push({ value: j.trim(), label: j.trim(), deletable: true, templateable: true });
      }
    }
    for (const j of JUZGADOS_BASE) {
      const k = normalizarClaveCatalogo(j);
      if (k && k !== "otra" && !vistos.has(k)) {
        vistos.add(k);
        lista.push({ value: j.trim(), label: j.trim(), deletable: false, templateable: true });
      }
    }
    return lista;
  });

  let opcionesTipoAudiencia = $derived.by(() => {
    const vistos = new Set();
    const lista = [
      { value: "", label: "Sin especificar (dejar vacío)", templateable: false },
      {
        value: "Otra",
        label: "Otra (escribir nuevo o usar solo aquí)",
        templateable: false,
      },
    ];
    for (const t of tiposGuardados) {
      const k = normalizarClaveCatalogo(t);
      if (k && k !== "otra" && !vistos.has(k)) {
        vistos.add(k);
        lista.push({ value: t.trim(), label: t.trim(), deletable: true, templateable: true });
      }
    }
    for (const t of TIPOS_AUDIENCIA) {
      const k = normalizarClaveCatalogo(t);
      if (k && k !== "otra" && !vistos.has(k)) {
        vistos.add(k);
        lista.push({ value: t.trim(), label: t.trim(), deletable: false, templateable: true });
      }
    }
    return lista;
  });

  function ponerFechaHoy() {
    fecha = obtenerFechaHoyStr();
  }

  async function manejarExtraer() {
    if (!textoIa.trim()) {
      iaTextareaEl?.focus();
    }
    await onProcesarConIa();
  }
</script>

<div class="dossier-stack">
  <!-- FORMULARIO PRINCIPAL AMPLIO -->
  <form
    class="dossier-form-card"
    onsubmit={manejarSubmitFormulario}
  >
    <div class="dossier-card-head">
      <div>
        <h1 class="dossier-title">
          {modoEdicion ? `Editando registro #${numeroEditando}` : "Nueva Audiencia Judicial"}
        </h1>
        <p class="dossier-subtitle">
          {archivoActual
            ? "Los registros se ordenan automáticamente por fecha y hora al guardar"
            : "Selecciona o crea una planilla en el panel izquierdo para comenzar"}
        </p>
      </div>
    </div>

    {#if archivoActual === null && sinPlanillas && !modoEdicion}
      <div
        class="onboarding-banner"
        role="region"
        aria-label="Primeros pasos en Lokus"
      >
        <div class="onboarding-banner-head">
          <div class="onboarding-banner-icon" aria-hidden="true">
            <FilePlus2 size={18} strokeWidth={2} />
          </div>
          <div class="onboarding-banner-copy">
            <h2 class="onboarding-banner-title">Comienza creando tu primera planilla</h2>
            <p class="onboarding-banner-text">
              Lokus organiza tus audiencias en archivos Excel (.xlsx) por Defensor Público, o puedes restaurar un respaldo previo (.lokus) o desde Google Drive.
            </p>
          </div>
        </div>
        <div class="onboarding-banner-actions">
          <button
            type="button"
            class="btn btn-solid"
            onclick={() => onCrearArchivo?.()}
          >
            <FilePlus2 size={14} />
            <span>Crear primera planilla</span>
          </button>
          <button
            type="button"
            class="btn btn-subtle"
            onclick={() => onAbrirImportar?.()}
          >
            <Upload size={14} />
            <span>Importar respaldo (.lokus) / Drive</span>
          </button>
        </div>
      </div>
    {/if}

    {#if modoEdicion}
      <div class="dossier-banner-edit">
        <span>Editando registro #{numeroEditando}</span>
        <div class="action-with-shortcut">
          <span class="shortcut-hint">Esc</span>
          <button type="button" class="btn btn-subtle" onclick={onCancelarEdicion}>
            Cancelar edición
          </button>
        </div>
      </div>
    {:else if aiStatus.configured}
      <!-- CAJA DE TEXTO DE IA SIEMPRE VISIBLE ARRIBA -->
      <div class="extract-panel">
        <div class="extract-panel-head">
          <div class="extract-panel-title-wrap">
            <label for="ia-inline-textarea" class="field-label extract-label-ia">
              Texto de la audiencia (IA)
            </label>
            <span class="shortcut-hint">
              Pega la nota o el acta para rellenar el formulario
            </span>
          </div>
        </div>

        <textarea
          id="ia-inline-textarea"
          bind:this={iaTextareaEl}
          class="textarea"
          rows="3"
          bind:value={textoIa}
          placeholder="Pega aquí la nota de WhatsApp, correo o acta de la audiencia..."
          onkeydown={(e) => {
            if (e.ctrlKey && e.key === "Enter") {
              e.preventDefault();
              manejarExtraer();
            }
          }}
        ></textarea>
        {#if errorIa}
          <p class="field-error-msg">{errorIa}</p>
        {/if}

        <div class="extract-panel-actions">
          <div class="action-with-shortcut">
            <button
              type="button"
              class="btn btn-ia-action"
              disabled={procesandoIa}
              onclick={manejarExtraer}
              title="Extraer datos del texto al formulario ({aiStatus.model})"
            >
              <Sparkles size={14} strokeWidth={2.2} />
              <span>{procesandoIa ? "Extrayendo..." : "Autocompletar con IA"}</span>
            </button>
            <span class="shortcut-hint">Ctrl + Enter</span>
          </div>
          {#if textoIa.trim()}
            <button
              type="button"
              class="inline-action-link"
              disabled={procesandoIa}
              onclick={() => (textoIa = "")}
            >
              Borrar texto
            </button>
          {/if}
        </div>
      </div>
    {:else}
      <!-- AVISO SOLO CUANDO FALTA CONFIGURAR LA API DE IA -->
      <div class="extract-panel is-unconfigured">
        <div class="extract-panel-head">
          <span style="font-size: 12.5px; font-weight: 600; color: var(--accent-warm)">
            Configura una clave de OpenAI o Gemini para habilitar el autocompletado con IA
          </span>
          <button type="button" class="btn btn-ai-warm" onclick={onAbrirConfigIa}>
            Configurar API Key
          </button>
        </div>
      </div>
    {/if}

    {#if !modoEdicion && aclaracionPendiente}
      <div
        class="extract-panel ia-clarify-panel"
        role="region"
        aria-label="Aclaración de aprendizaje de la IA"
      >
        <div class="extract-panel-head">
          <div class="ia-clarify-title-wrap">
            <HelpCircle size={15} class="ia-clarify-icon" aria-hidden="true" />
            <span class="field-label ia-clarify-question">
              {aclaracionPendiente.pregunta}
            </span>
          </div>
          <button
            type="button"
            class="btn btn-subtle ia-clarify-skip-btn"
            disabled={respondiendoAclaracion}
            onclick={() => {
              notaAclaracion = "";
              onOmitirAclaracion?.();
            }}
          >
            Omitir
          </button>
        </div>

        {#if aclaracionPendiente.campos?.length > 0}
          <div class="ia-clarify-diff-strip">
            {#each aclaracionPendiente.campos.slice(0, 3) as c}
              <span
                class="ia-diag-pill ia-clarify-diff-pill"
                title={`${etiquetaCampoIa(c.campo)}: ${c.valor_ia || "vacío"} → ${c.valor_usuario || "vacío"}`}
              >
                <strong>{etiquetaCampoIa(c.campo)}:</strong>
                <span>{resumirValorDiff(c.valor_ia)} &rarr; {resumirValorDiff(c.valor_usuario)}</span>
              </span>
            {/each}
          </div>
        {/if}

        <div class="ia-clarify-chips" role="group" aria-label="Respuestas rápidas de aclaración">
          <button
            type="button"
            class="preset-btn ia-clarify-chip"
            disabled={respondiendoAclaracion}
            onclick={marcarDatoExternoAclaracion}
          >
            Dato externo (no estaba en el texto)
          </button>
          <button
            type="button"
            class="preset-btn ia-clarify-chip"
            disabled={respondiendoAclaracion}
            onclick={() => {
              notaAclaracion = "Criterio habitual de este defensor: ";
              clarifyInputEl?.focus();
            }}
          >
            Criterio de este defensor
          </button>
          <button
            type="button"
            class="preset-btn ia-clarify-chip"
            disabled={respondiendoAclaracion}
            onclick={() => {
              notaAclaracion = "Abreviación habitual: ";
              clarifyInputEl?.focus();
            }}
          >
            Sigla / abreviación habitual
          </button>
        </div>

        <div class="ia-clarify-row">
          <input
            type="text"
            class="input"
            bind:this={clarifyInputEl}
            bind:value={notaAclaracion}
            disabled={respondiendoAclaracion}
            placeholder="Nota breve opcional para recordarlo en próximas extracciones..."
            onkeydown={(e) => {
              if (!e.isComposing && e.key === "Enter") {
                e.preventDefault();
                enviarNotaAclaracion();
              }
            }}
          />
          <button
            type="button"
            class="btn btn-solid"
            disabled={respondiendoAclaracion || !notaAclaracion.trim()}
            onclick={enviarNotaAclaracion}
          >
            <span>{respondiendoAclaracion && notaAclaracion.trim() ? "Guardando..." : "Guardar regla"}</span>
          </button>
        </div>
      </div>
    {/if}

    <!-- FILA 1: RADICADO AMPLIO -->
    <div class="field-group">
      <div class="field-header">
        <label class="field-label" for="radicado">Radicado o Procesado</label>
      </div>
      <input
        id="radicado"
        name="radicado"
        type="text"
        class="input"
        bind:this={inputRadicadoEl}
        bind:value={radicado}
        autocorrect="off"
        autocapitalize="none"
        spellcheck="false"
        placeholder="Ej: JUAN PEREZ - 11001600000020250000100"
      />
    </div>

    <!-- FILA 2: DESPACHO Y TIPO DE AUDIENCIA -->
    <div class="dossier-row-2col">
      <div class="field-group">
        <div class="field-header">
          <label class="field-label" for="juzgado">Juzgado o Despacho Judicial</label>
          <span class="shortcut-hint">Opcional</span>
        </div>
        <CustomSelect
          id="juzgado"
          bind:value={juzgadoSeleccionado}
          options={opcionesJuzgado}
          placeholder="Sin especificar (opcional)..."
          searchPlaceholder="Filtrar por municipio o juzgado (ej: Valledupar 2 Circuito)..."
          templateHint='Pulsa copiar en cualquier opción para usarla como plantilla en "Otra"'
          onUseAsTemplate={usarJuzgadoComoPlantilla}
          onDeleteOption={onEliminarJuzgado}
          onchange={(v) => {
            if (v === "Otra") enfocarCampoOtra(() => juzgadoOtraInputEl, false);
          }}
        />
        {#if juzgadoSeleccionado === "Otra"}
          <div class="otra-inline-block">
            <div class="otra-inline-row">
              <input
                id="juzgado-otra"
                type="text"
                class="input"
                bind:this={juzgadoOtraInputEl}
                bind:value={juzgadoOtra}
                placeholder="Escribe o edita el juzgado..."
              />
              <button
                type="button"
                class="btn btn-subtle otra-add-btn"
                disabled={!juzgadoOtra.trim() || guardandoJuzgadoOtra}
                title="Guardar en mi lista permanente y seleccionarlo"
                aria-label="Guardar juzgado en la lista"
                onclick={guardarJuzgadoDesdeOtra}
              >
                <Plus size={15} strokeWidth={2.2} />
              </button>
            </div>
            <span class="shortcut-hint">
              Solo para esta audiencia, o pulsa + para guardarlo en tu lista.
            </span>
          </div>
        {/if}
      </div>

      <div class="field-group">
        <div class="field-header">
          <label class="field-label" for="tipo-audiencia">Tipo de Audiencia</label>
          <span class="shortcut-hint">Opcional</span>
        </div>
        <CustomSelect
          id="tipo-audiencia"
          bind:value={tipoSeleccionado}
          options={opcionesTipoAudiencia}
          placeholder="Sin especificar (opcional)..."
          searchPlaceholder="Filtrar tipo de audiencia..."
          templateHint='Pulsa copiar en cualquier opción para usarla como plantilla en "Otra"'
          onUseAsTemplate={usarTipoComoPlantilla}
          onDeleteOption={onEliminarTipo}
          onchange={(v) => {
            if (v === "Otra") enfocarCampoOtra(() => tipoOtraInputEl, false);
          }}
        />
        {#if tipoSeleccionado === "Otra"}
          <div class="otra-inline-block">
            <div class="otra-inline-row">
              <input
                id="tipo-otra"
                type="text"
                class="input"
                bind:this={tipoOtraInputEl}
                bind:value={tipoOtra}
                placeholder="Escribe o edita el tipo de audiencia..."
              />
              <button
                type="button"
                class="btn btn-subtle otra-add-btn"
                disabled={!tipoOtra.trim() || guardandoTipoOtra}
                title="Guardar en mi lista permanente y seleccionarlo"
                aria-label="Guardar tipo de audiencia en la lista"
                onclick={guardarTipoDesdeOtra}
              >
                <Plus size={15} strokeWidth={2.2} />
              </button>
            </div>
            <span class="shortcut-hint">
              Solo para esta audiencia, o pulsa + para guardarlo en tu lista.
            </span>
          </div>
        {/if}
      </div>
    </div>

    <!-- FILA 3: FECHA Y HORA -->
    <div class="dossier-row-2col">
      <div class="field-group">
        <div class="field-header">
          <label class="field-label" for="fecha">Fecha</label>
          <div class="field-header">
            <span class="shortcut-hint">Opcional</span>
            <button type="button" class="inline-action-link" onclick={() => { ponerFechaHoy(); fechaTouched = true; }}>
              Hoy
            </button>
          </div>
        </div>
        <DatePickerInput
          id="fecha"
          name="fecha"
          bind:value={fecha}
          {registros}
          invalid={Boolean(errorFecha)}
          describedBy={errorFecha ? "fecha-error-msg" : undefined}
          onBlur={() => (fechaTouched = true)}
          placeholder="DD/MM/AAAA (opcional)"
        />
        {#if errorFecha}
          <span id="fecha-error-msg" class="field-error-msg">{errorFecha}</span>
        {/if}
      </div>

      <TimePickerInput
        bind:this={timePickerEl}
        idHora="hora"
        idMinuto="minuto"
        errorId="hora-error-msg"
        bind:hora
        bind:minuto
        bind:touched={horaTouched}
        {intentoEnviar}
        resetTick={formResetTick}
      />
    </div>

    <div class="dossier-divider"></div>

    <!-- FILA 3: ESTADO DE REALIZACIÓN -->
    <div class="field-group">
      <span class="field-label">Resultado de la diligencia</span>
      <div
        class="segmented-control {errorRealizada ? 'is-invalid' : ''}"
        role="radiogroup"
        aria-label="¿Se realizó la audiencia?"
      >
        <button
          type="button"
          role="radio"
          aria-checked={realizada === "SI"}
          class="segmented-option {realizada === 'SI' ? 'is-si' : ''}"
          onclick={() => {
            realizada = "SI";
            motivoSeleccionado = "";
          }}
        >
          <CheckCircle2 size={15} strokeWidth={2} />
          <span>Realizada (SI)</span>
        </button>

        <button
          type="button"
          role="radio"
          aria-checked={realizada === "NO"}
          class="segmented-option {realizada === 'NO' ? 'is-no' : ''}"
          onclick={() => {
            realizada = "NO";
          }}
        >
          <XCircle size={15} strokeWidth={2} />
          <span>No realizada / Aplazada (NO)</span>
        </button>
      </div>
      {#if errorRealizada}
        <span class="field-error-msg">{errorRealizada}</span>
      {/if}
    </div>

    <!-- FILA 4: CAUSAL -->
    {#if realizada === "NO"}
      <div class="motivos-drawer {errorMotivo ? 'is-invalid' : ''}">
        <div class="field-header">
          <span class="field-label">Causal atribuible a (seleccione una)</span>
          <span class="shortcut-hint">Causales de aplazamiento</span>
        </div>
        <div class="motivos-grid" role="radiogroup" aria-label="Causal de no realización">
          {#each MOTIVOS_LABELS as m, idx}
            {@const isSelected = motivoSeleccionado === m}
            <button
              type="button"
              role="radio"
              aria-checked={isSelected}
              class="motivo-item {isSelected ? 'selected' : ''}"
              onclick={() => {
                motivoSeleccionado = motivoSeleccionado === m ? "" : m;
              }}
            >
              <span>{m}</span>
              <span class="motivo-badge">{totales.totales_motivos[idx] ?? 0}</span>
            </button>
          {/each}
        </div>
        {#if errorMotivo}
          <span class="field-error-msg">{errorMotivo}</span>
        {/if}
      </div>
    {/if}

    <!-- FILA 5: OBSERVACIONES -->
    <div class="field-group">
      <div class="field-header">
        <label class="field-label" for="observaciones">Observaciones</label>
        <span class="shortcut-hint">Opcional</span>
      </div>
      <textarea
        id="observaciones"
        class="textarea"
        rows="3"
        bind:value={observaciones}
        placeholder="Constancias, causas secundarias o fecha de reprogramación..."
      ></textarea>
    </div>

    <div class="dossier-divider"></div>

    <!-- ACCIONES FINALES: LIMPIAR Y REGISTRAR A LA DERECHA -->
    <div class="dossier-actions">
      <div class="dossier-actions-right">
        {#if !modoEdicion}
          <div class="action-with-shortcut">
            <span class="shortcut-hint">Ctrl + L</span>
            <button type="button" class="btn btn-subtle" onclick={onLimpiar}>
              Limpiar
            </button>
          </div>
        {/if}
        <div class="action-with-shortcut">
          <span class="shortcut-hint">Ctrl + S</span>
          <button type="submit" class="btn btn-solid dossier-submit-btn">
            <span>{modoEdicion ? "Guardar cambios" : "Registrar audiencia"}</span>
          </button>
        </div>
      </div>
    </div>
  </form>

  <!-- ACTIVIDAD RECIENTE ABAJO -->
  {#if registros.length > 0}
    <section class="dossier-recent-card">
      <div class="field-header">
        <span class="field-label">Últimos registros en {archivoActual?.replace(/\.xlsx$/i, "")}</span>
        <button type="button" class="inline-action-link" onclick={onVerTodos}>
          Ver todos ({registros.length}) →
        </button>
      </div>

      <div class="recent-strip-list">
        {#each registros.slice(0, 3) as r}
          <div class="recent-strip-row">
            <div class="recent-strip-meta">
              <strong style="overflow: hidden; text-overflow: ellipsis; white-space: nowrap">
                #{r.numero} · {r.radicado}
              </strong>
              <span class="shortcut-hint" style="overflow: hidden; text-overflow: ellipsis; white-space: nowrap">
                {r.fecha || "Sin fecha"} · {r.hora || "sin hora"}{r.tipo ? ` · ${r.tipo}` : ""}
              </span>
            </div>
            <div class="recent-strip-right">
              <span class={r.realizada === "SI" ? "tag-si" : "tag-no"}>
                {r.realizada}
              </span>
              <button
                type="button"
                class="mini-icon-btn"
                onclick={() => onEditarRegistro(r)}
                title="Editar este registro"
                aria-label="Editar este registro"
              >
                <Edit3 size={13} />
              </button>
            </div>
          </div>
        {/each}
      </div>
    </section>
  {/if}
</div>
