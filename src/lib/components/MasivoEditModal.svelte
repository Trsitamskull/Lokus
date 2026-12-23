<script>
  import { untrack } from "svelte";
  import { X, Plus, CheckCircle2, XCircle, AlertTriangle, HelpCircle } from "@lucide/svelte";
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
    parsearHoraHHMM,
    formatearHoraHHMM,
  } from "../constants.js";

  let {
    caso = null,
    modo = "enviar", // "enviar" | "editar_enviado"
    duplicadoInicial = null,
    juzgadosGuardados = [],
    tiposGuardados = [],
    registros = [],
    guardando = false,
    onGuardarSoloEdicion = null,
    onGuardar = null,
    onConfirmarDuplicado = null,
    onCerrar = null,
    onAgregarJuzgado = null,
    onEliminarJuzgado = null,
    onAgregarTipo = null,
    onEliminarTipo = null,
  } = $props();

  let dialogEl = $state(null);
  let radicado = $state("");
  let tipoSeleccionado = $state("");
  let tipoOtra = $state("");
  let juzgadoSeleccionado = $state("");
  let juzgadoOtra = $state("");
  let fecha = $state("");
  let hora24 = $state("");
  let minuto = $state("");
  let realizada = $state("SI");
  let motivo = $state("");
  let observaciones = $state("");
  let comentarioUsuario = $state("");
  let errorLocal = $state("");
  let dupPendiente = $state(null);
  let guardandoJuzgadoOtra = $state(false);
  let guardandoTipoOtra = $state(false);
  let fechaTouched = $state(false);
  let horaTouched = $state(false);
  let horaResetTick = $state(0);
  let timePickerEl = $state(null);
  let intentoEnviar = $state(false);
  let accionEnCurso = $state(""); // "" | "guardar" | "enviar"
  let tieneFuenteDistintaModal = $derived(
    Boolean(
      caso?.fuente_documento &&
        caso.fuente_documento.trim() &&
        caso.fuente_documento.trim() !== String(caso?.texto_original || "").trim()
    )
  );

  let errorFecha = $derived.by(() => {
    if (!(fechaTouched || intentoEnviar)) return "";
    if (!fecha.trim()) return "";
    return esFechaCalendarioValida(fecha)
      ? ""
      : "Ingresa una fecha válida en formato DD/MM/AAAA (2018–2050).";
  });

  let opcionesTipo = $derived.by(() => {
    const baseSinOtra = TIPOS_AUDIENCIA.filter((t) => t !== "Otra");
    const vistos = new Set(baseSinOtra.map((t) => normalizarClaveCatalogo(t)));
    const extras = [];
    for (const t of tiposGuardados) {
      const val = String(t || "").trim();
      const k = normalizarClaveCatalogo(val);
      if (!val || k === "otra" || vistos.has(k)) continue;
      vistos.add(k);
      extras.push(val);
    }
    const items = [
      ...extras.map((v) => ({ value: v, label: v, deletable: true, templateable: true })),
      ...baseSinOtra.map((v) => ({ value: v, label: v, deletable: false, templateable: true })),
    ].sort((a, b) => a.label.localeCompare(b.label, "es"));
    return [
      { value: "", label: "Sin especificar (dejar vacío)", deletable: false, templateable: false },
      ...items,
      {
        value: "Otra",
        label: "Otra (escribir nuevo o usar solo aquí)",
        deletable: false,
        templateable: false,
      },
    ];
  });

  let opcionesJuzgado = $derived.by(() => {
    const vistos = new Set(JUZGADOS_BASE.map((j) => normalizarClaveCatalogo(j)));
    const extras = [];
    for (const j of juzgadosGuardados) {
      const val = String(j || "").trim();
      const k = normalizarClaveCatalogo(val);
      if (!val || k === "otra" || vistos.has(k)) continue;
      vistos.add(k);
      extras.push(val);
    }
    const items = [
      ...extras.map((v) => ({ value: v, label: v, deletable: true, templateable: true })),
      ...JUZGADOS_BASE.map((v) => ({ value: v, label: v, deletable: false, templateable: true })),
    ].sort((a, b) => a.label.localeCompare(b.label, "es"));
    return [
      { value: "", label: "Sin especificar (dejar vacío)", deletable: false, templateable: false },
      ...items,
      {
        value: "Otra",
        label: "Otra (escribir nuevo o usar solo aquí)",
        deletable: false,
        templateable: false,
      },
    ];
  });

  let opcionesMotivo = $derived(MOTIVOS_LABELS);

  $effect(() => {
    if (caso && dialogEl && !dialogEl.open) {
      dialogEl.showModal();
    } else if (!caso && dialogEl?.open) {
      dialogEl.close();
    }
  });

  $effect(() => {
    const casoRef = caso;
    const dupRef = duplicadoInicial;
    if (!casoRef) return;
    untrack(() => {
      const p = casoRef.prediccion || {};
      radicado = p.radicado || "";
      fecha = p.fecha || "";
      const horaParsed = parsearHoraHHMM(p.hora || "");
      hora24 = horaParsed.hora;
      minuto = horaParsed.minuto;
      realizada = String(p.realizada || "SI").toUpperCase() === "NO" ? "NO" : "SI";
      motivo = p.motivo || "";
      observaciones = p.observaciones || "";
      comentarioUsuario = casoRef.comentario_usuario || "";
      errorLocal = "";
      dupPendiente = dupRef || casoRef.posible_duplicado || null;
      fechaTouched = false;
      horaTouched = false;
      horaResetTick += 1;
      intentoEnviar = false;

      const tipoRaw = String(p.tipo || "").trim();
      const tipoMatch = opcionesTipo.find(
        (t) => t.value && t.value !== "Otra" && normalizarClaveCatalogo(t.value) === normalizarClaveCatalogo(tipoRaw)
      );
      if (tipoMatch) {
        tipoSeleccionado = tipoMatch.value;
        tipoOtra = "";
      } else if (tipoRaw) {
        tipoSeleccionado = "Otra";
        tipoOtra = tipoRaw;
      } else {
        tipoSeleccionado = "";
        tipoOtra = "";
      }

      const juzRaw = String(p.juzgado || "").trim();
      const juzMatch = opcionesJuzgado.find(
        (j) => j.value && j.value !== "Otra" && normalizarClaveCatalogo(j.value) === normalizarClaveCatalogo(juzRaw)
      );
      if (juzMatch) {
        juzgadoSeleccionado = juzMatch.value;
        juzgadoOtra = "";
      } else if (juzRaw) {
        juzgadoSeleccionado = "Otra";
        juzgadoOtra = juzRaw;
      } else {
        juzgadoSeleccionado = "";
        juzgadoOtra = "";
      }
    });
  });

  async function guardarTipoDesdeOtra() {
    const limpio = String(tipoOtra || "").trim();
    if (!limpio || !onAgregarTipo || guardandoTipoOtra) return;
    guardandoTipoOtra = true;
    try {
      const resultado = await onAgregarTipo(limpio);
      if (!resultado) return;
      const canon = typeof resultado === "string" && resultado.trim() ? resultado.trim() : limpio;
      tipoSeleccionado = canon;
      tipoOtra = "";
    } finally {
      guardandoTipoOtra = false;
    }
  }

  async function guardarJuzgadoDesdeOtra() {
    const limpio = String(juzgadoOtra || "").trim();
    if (!limpio || !onAgregarJuzgado || guardandoJuzgadoOtra) return;
    guardandoJuzgadoOtra = true;
    try {
      const resultado = await onAgregarJuzgado(limpio);
      if (!resultado) return;
      const canon = typeof resultado === "string" && resultado.trim() ? resultado.trim() : limpio;
      juzgadoSeleccionado = canon;
      juzgadoOtra = "";
    } finally {
      guardandoJuzgadoOtra = false;
    }
  }

  function construirDatosFinales() {
    const tipoFinal =
      tipoSeleccionado === "Otra" ? tipoOtra.trim() : String(tipoSeleccionado || "").trim();
    const juzFinal =
      juzgadoSeleccionado === "Otra"
        ? juzgadoOtra.trim()
        : String(juzgadoSeleccionado || "").trim();
    return {
      radicado: radicado.trim(),
      tipo: tipoFinal,
      fecha: fecha.trim(),
      hora: formatearHoraHHMM(hora24, minuto),
      juzgado: juzFinal,
      realizada,
      motivo: realizada === "NO" ? motivo.trim() : "",
      observaciones: observaciones.trim(),
    };
  }

  async function manejarGuardarSoloCambios() {
    if (!caso || guardando) return;
    errorLocal = "";
    intentoEnviar = true;
    if (errorFecha) {
      document.getElementById("masivo-fecha")?.focus();
      return;
    }
    if (timePickerEl?.obtenerError(true)) {
      timePickerEl.focusHora();
      return;
    }
    const datosFinales = construirDatosFinales();
    accionEnCurso = "guardar";
    try {
      await onGuardarSoloEdicion?.({
        caso,
        datosFinales,
        comentarioUsuario: comentarioUsuario.trim(),
      });
    } catch (e) {
      errorLocal = String(e || "");
    } finally {
      accionEnCurso = "";
    }
  }

  async function manejarSubmit(permitirDuplicado = false) {
    if (!caso || guardando) return;
    errorLocal = "";
    intentoEnviar = true;
    if (errorFecha) {
      document.getElementById("masivo-fecha")?.focus();
      return;
    }
    if (timePickerEl?.obtenerError(true)) {
      timePickerEl.focusHora();
      return;
    }
    const datosFinales = construirDatosFinales();
    if (!datosFinales.radicado) {
      errorLocal = "El campo Radicado / Procesado es obligatorio.";
      return;
    }
    if (realizada === "NO" && !datosFinales.motivo) {
      errorLocal = "Selecciona el motivo de aplazamiento.";
      return;
    }
    accionEnCurso = modo === "editar_enviado" ? "guardar" : "enviar";
    try {
      await onGuardar?.({
        caso,
        datosFinales,
        comentarioUsuario: comentarioUsuario.trim(),
        permitirDuplicado,
      });
    } catch (e) {
      const msg = String(e || "");
      if (msg.startsWith("POSIBLE_DUPLICADO:")) {
        try {
          dupPendiente = JSON.parse(msg.slice("POSIBLE_DUPLICADO:".length));
        } catch {
          errorLocal = msg;
        }
      } else {
        errorLocal = msg;
      }
    } finally {
      accionEnCurso = "";
    }
  }
</script>

<dialog
  bind:this={dialogEl}
  class="modal-dialog masivo-edit-dialog"
  aria-labelledby="masivo-edit-heading"
  oncancel={(e) => {
    e.preventDefault();
    onCerrar?.();
  }}
  onclick={(e) => {
    if (e.target === dialogEl) onCerrar?.();
  }}
>
  {#if caso}
    <div class="modal-header">
      <h2 id="masivo-edit-heading" class="modal-title">
        <span>
          {modo === "editar_enviado"
            ? `Editar caso #${caso.indice + 1} en planilla`
            : `Revisar y editar caso #${caso.indice + 1}`}
        </span>
      </h2>
      <button type="button" class="mini-icon-btn" aria-label="Cerrar" onclick={() => onCerrar?.()}>
        <X size={15} />
      </button>
    </div>

    <div class="modal-body scroller">
      <div class="masivo-modal-origin">
        <span class="masivo-orig-label">
          {tieneFuenteDistintaModal ? "Texto organizado por IA" : "Texto original del documento"}
        </span>
        <p class="masivo-orig-text">{caso.texto_original}</p>
        {#if tieneFuenteDistintaModal}
          <details class="masivo-raw-details">
            <summary>Ver extracto original del documento</summary>
            <p class="masivo-raw-text">{caso.fuente_documento}</p>
          </details>
        {/if}
        {#if caso.pregunta_falta_info}
          <p class="masivo-missing-note">
            <HelpCircle size={13} />
            <span>{caso.pregunta_falta_info}</span>
          </p>
        {/if}
      </div>

      <form
        class="masivo-edit-form"
        onsubmit={(e) => {
          e.preventDefault();
          manejarSubmit(false);
        }}
      >
        <div class="field-group">
          <div class="field-header">
            <label class="field-label" for="masivo-radicado">Radicado y procesado</label>
            <span class="shortcut-hint">Obligatorio</span>
          </div>
          <input id="masivo-radicado" type="text" class="input" bind:value={radicado} />
        </div>

        <div class="masivo-edit-row">
          <div class="field-group">
            <div class="field-header">
              <label class="field-label" for="masivo-fecha">Fecha</label>
              <div class="field-header">
                <span class="shortcut-hint">Opcional</span>
                <button
                  type="button"
                  class="inline-action-link"
                  onclick={() => {
                    fecha = obtenerFechaHoyStr();
                    fechaTouched = true;
                  }}
                >
                  Hoy
                </button>
              </div>
            </div>
            <DatePickerInput
              id="masivo-fecha"
              name="masivo-fecha"
              bind:value={fecha}
              {registros}
              invalid={Boolean(errorFecha)}
              describedBy={errorFecha ? "masivo-fecha-error-msg" : undefined}
              onBlur={() => (fechaTouched = true)}
              placeholder="DD/MM/AAAA (opcional)"
            />
            {#if errorFecha}
              <span id="masivo-fecha-error-msg" class="field-error-msg">{errorFecha}</span>
            {/if}
          </div>

          <TimePickerInput
            bind:this={timePickerEl}
            idHora="masivo-hora"
            idMinuto="masivo-minuto"
            errorId="masivo-hora-error-msg"
            bind:hora={hora24}
            bind:minuto
            bind:touched={horaTouched}
            {intentoEnviar}
            resetTick={horaResetTick}
            showPresets={false}
          />
        </div>

        <div class="field-group">
          <div class="field-header">
            <label class="field-label" for="masivo-tipo">Tipo de audiencia</label>
            <span class="shortcut-hint">Opcional</span>
          </div>
          <CustomSelect
            id="masivo-tipo"
            bind:value={tipoSeleccionado}
            options={opcionesTipo}
            placeholder="Seleccionar tipo..."
            templateHint="Copiar a «Otra» para editar"
            onUseAsTemplate={(val) => {
              tipoSeleccionado = "Otra";
              tipoOtra = val;
            }}
            onDeleteOption={(val) => {
              if (tipoSeleccionado === val) tipoSeleccionado = "";
              onEliminarTipo?.(val);
            }}
          />
          {#if tipoSeleccionado === "Otra"}
            <div class="otra-inline-block">
              <div class="otra-inline-row">
                <input
                  type="text"
                  class="input"
                  aria-label="Especificar nuevo tipo de audiencia"
                  placeholder="Especifica el tipo de audiencia..."
                  bind:value={tipoOtra}
                />
                <button
                  type="button"
                  class="btn btn-subtle otra-add-btn"
                  title="Guardar en mi lista"
                  aria-label="Guardar nuevo tipo en mi lista"
                  disabled={!tipoOtra.trim() || guardandoTipoOtra}
                  onclick={guardarTipoDesdeOtra}
                >
                  <Plus size={15} />
                </button>
              </div>
              <p class="otra-hint">
                Pulsa + para guardarlo en tu lista, o guárdalo solo en esta audiencia.
              </p>
            </div>
          {/if}
        </div>

        <div class="field-group">
          <div class="field-header">
            <label class="field-label" for="masivo-juzgado">Juzgado</label>
            <span class="shortcut-hint">Opcional</span>
          </div>
          <CustomSelect
            id="masivo-juzgado"
            bind:value={juzgadoSeleccionado}
            options={opcionesJuzgado}
            placeholder="Seleccionar juzgado..."
            templateHint="Copiar a «Otra» para editar"
            onUseAsTemplate={(val) => {
              juzgadoSeleccionado = "Otra";
              juzgadoOtra = val;
            }}
            onDeleteOption={(val) => {
              if (juzgadoSeleccionado === val) juzgadoSeleccionado = "";
              onEliminarJuzgado?.(val);
            }}
          />
          {#if juzgadoSeleccionado === "Otra"}
            <div class="otra-inline-block">
              <div class="otra-inline-row">
                <input
                  type="text"
                  class="input"
                  aria-label="Escribir nombre completo del juzgado"
                  placeholder="Escribir nombre completo del juzgado..."
                  bind:value={juzgadoOtra}
                />
                <button
                  type="button"
                  class="btn btn-subtle otra-add-btn"
                  title="Guardar en mi lista"
                  aria-label="Guardar nuevo juzgado en mi lista"
                  disabled={!juzgadoOtra.trim() || guardandoJuzgadoOtra}
                  onclick={guardarJuzgadoDesdeOtra}
                >
                  <Plus size={15} />
                </button>
              </div>
              <p class="otra-hint">
                Pulsa + para guardarlo en tu lista, o guárdalo solo en esta audiencia.
              </p>
            </div>
          {/if}
        </div>

        <div class="masivo-edit-row">
          <div class="field-group">
            <span class="field-label">¿Se realizó?</span>
            <div
              class="segmented-control"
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
                  motivo = "";
                }}
              >
                <CheckCircle2 size={15} strokeWidth={2} />
                <span>SI</span>
              </button>
              <button
                type="button"
                role="radio"
                aria-checked={realizada === "NO"}
                class="segmented-option {realizada === 'NO' ? 'is-no' : ''}"
                onclick={() => (realizada = "NO")}
              >
                <XCircle size={15} strokeWidth={2} />
                <span>NO</span>
              </button>
            </div>
          </div>

          {#if realizada === "NO"}
            <div class="field-group">
              <div class="field-header">
                <label class="field-label" for="masivo-motivo">Motivo</label>
                <span class="shortcut-hint">Causal</span>
              </div>
              <CustomSelect
                id="masivo-motivo"
                bind:value={motivo}
                options={opcionesMotivo}
                searchable={false}
                placeholder="Motivo..."
              />
            </div>
          {/if}
        </div>

        <div class="field-group">
          <div class="field-header">
            <label class="field-label" for="masivo-obs">Observaciones</label>
            <span class="shortcut-hint">Opcional</span>
          </div>
          <textarea id="masivo-obs" rows="2" class="input" bind:value={observaciones}></textarea>
        </div>

        <div class="field-group">
          <div class="field-header">
            <label class="field-label" for="masivo-comentario">
              Comentario para la IA (enseña tu criterio al guardar)
            </label>
            <span class="shortcut-hint">Opcional</span>
          </div>
          <input
            id="masivo-comentario"
            type="text"
            class="input"
            placeholder="Ej: En este despacho no anotar fecha futura"
            bind:value={comentarioUsuario}
            maxlength="240"
          />
        </div>

        {#if errorLocal}
          <p class="form-error" role="alert">{errorLocal}</p>
        {/if}

        {#if dupPendiente}
          <div class="duplicado-card" role="alert">
            <div class="masivo-dup-title">
              <AlertTriangle size={14} />
              <strong>
                Posible audiencia duplicada (
                {Number(dupPendiente.fila_excel || 0) === 0
                  ? `caso #${dupPendiente.numero} del lote`
                  : `registro #${dupPendiente.numero} en planilla`}
                )
              </strong>
            </div>
            <p class="duplicado-meta">
              {dupPendiente.radicado}
              {#if dupPendiente.fecha || dupPendiente.hora}
                · {dupPendiente.fecha || "Sin fecha"} {dupPendiente.hora || ""}
              {/if}
              {#if dupPendiente.tipo}
                · {dupPendiente.tipo}
              {/if}
              {#if dupPendiente.juzgado}
                · {dupPendiente.juzgado}
              {/if}
            </p>
            <div class="masivo-dup-actions">
              {#if modo === "enviar" && onConfirmarDuplicado}
                <button
                  type="button"
                  class="btn btn-subtle masivo-dup-btn"
                  disabled={guardando}
                  onclick={() => onConfirmarDuplicado(caso, comentarioUsuario.trim())}
                >
                  Sí, duplicado
                </button>
              {/if}
              <button
                type="button"
                class="btn btn-subtle"
                disabled={guardando}
                onclick={() => manejarSubmit(true)}
              >
                {modo === "enviar" ? "Enviar de todas formas" : "Guardar de todas formas"}
              </button>
            </div>
          </div>
        {/if}
      </form>
    </div>

    <div class="modal-footer">
      <button type="button" class="btn btn-subtle" onclick={() => onCerrar?.()}>
        Cancelar
      </button>
      {#if modo === "enviar" && onGuardarSoloEdicion}
        <button
          type="button"
          class="btn btn-subtle"
          disabled={guardando}
          onclick={manejarGuardarSoloCambios}
        >
          {guardando && accionEnCurso === "guardar" ? "Guardando..." : "Guardar cambios"}
        </button>
        <button
          type="button"
          class="btn btn-solid"
          disabled={guardando}
          onclick={() => manejarSubmit(false)}
        >
          {guardando && accionEnCurso === "enviar" ? "Enviando..." : "Enviar"}
        </button>
      {:else}
        <button
          type="button"
          class="btn btn-solid"
          disabled={guardando}
          onclick={() => manejarSubmit(false)}
        >
          {guardando ? "Guardando..." : "Guardar cambios"}
        </button>
      {/if}
    </div>
  {/if}
</dialog>
