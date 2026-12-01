<script>
  import { untrack } from "svelte";
  import { X, Plus, CheckCircle2, XCircle, AlertTriangle, HelpCircle } from "@lucide/svelte";
  import CustomSelect from "./CustomSelect.svelte";
  import DatePickerInput from "./DatePickerInput.svelte";
  import {
    TIPOS_AUDIENCIA,
    MOTIVOS_LABELS,
    JUZGADOS_BASE,
    normalizarClaveCatalogo,
  } from "../constants.js";

  let {
    caso = null,
    modo = "enviar", // "enviar" | "editar_enviado"
    duplicadoInicial = null,
    juzgadosGuardados = [],
    tiposGuardados = [],
    guardando = false,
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
  let hora = $state("");
  let realizada = $state("SI");
  let motivo = $state("");
  let observaciones = $state("");
  let comentarioUsuario = $state("");
  let errorLocal = $state("");
  let dupPendiente = $state(null);
  let guardandoJuzgadoOtra = $state(false);
  let guardandoTipoOtra = $state(false);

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
      hora = p.hora || "";
      realizada = String(p.realizada || "SI").toUpperCase() === "NO" ? "NO" : "SI";
      motivo = p.motivo || "";
      observaciones = p.observaciones || "";
      comentarioUsuario = casoRef.comentario_usuario || "";
      errorLocal = "";
      dupPendiente = dupRef || casoRef.posible_duplicado || null;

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
      hora: hora.trim(),
      juzgado: juzFinal,
      realizada,
      motivo: realizada === "NO" ? motivo.trim() : "",
      observaciones: observaciones.trim(),
    };
  }

  async function manejarSubmit(permitirDuplicado = false) {
    if (!caso || guardando) return;
    errorLocal = "";
    const datosFinales = construirDatosFinales();
    if (!datosFinales.radicado) {
      errorLocal = "El campo Radicado / Procesado es obligatorio.";
      return;
    }
    if (realizada === "NO" && !datosFinales.motivo) {
      errorLocal = "Selecciona el motivo de aplazamiento.";
      return;
    }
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
        <span class="masivo-orig-label">Texto original del documento</span>
        <p class="masivo-orig-text">{caso.texto_original}</p>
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
        <div class="field">
          <label class="field-label" for="masivo-radicado">Radicado y procesado</label>
          <input id="masivo-radicado" type="text" class="input" bind:value={radicado} />
        </div>

        <div class="masivo-edit-row">
          <div class="field">
            <label class="field-label" for="masivo-fecha">Fecha</label>
            <DatePickerInput id="masivo-fecha" bind:value={fecha} />
          </div>
          <div class="field">
            <label class="field-label" for="masivo-hora">Hora (HH:MM)</label>
            <input
              id="masivo-hora"
              type="text"
              class="input"
              placeholder="Ej: 09:30"
              bind:value={hora}
            />
          </div>
        </div>

        <div class="field">
          <label class="field-label" for="masivo-tipo">Tipo de audiencia</label>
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

        <div class="field">
          <label class="field-label" for="masivo-juzgado">Juzgado</label>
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
          <div class="field">
            <span class="field-label">¿Se realizó?</span>
            <div class="segmented-control" role="group" aria-label="¿Se realizó la audiencia?">
              <button
                type="button"
                class="seg-btn {realizada === 'SI' ? 'active is-si' : ''}"
                onclick={() => {
                  realizada = "SI";
                  motivo = "";
                }}
              >
                <CheckCircle2 size={13} />
                <span>SI</span>
              </button>
              <button
                type="button"
                class="seg-btn {realizada === 'NO' ? 'active is-no' : ''}"
                onclick={() => (realizada = "NO")}
              >
                <XCircle size={13} />
                <span>NO</span>
              </button>
            </div>
          </div>

          {#if realizada === "NO"}
            <div class="field">
              <label class="field-label" for="masivo-motivo">Motivo</label>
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

        <div class="field">
          <label class="field-label" for="masivo-obs">Observaciones</label>
          <textarea id="masivo-obs" rows="2" class="input" bind:value={observaciones}></textarea>
        </div>

        <div class="field">
          <label class="field-label" for="masivo-comentario">
            Comentario opcional para la IA (enseña tu criterio al guardar)
          </label>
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
              <strong>Posible audiencia duplicada (registro #{dupPendiente.numero})</strong>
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
                Guardar de todas formas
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
      <button
        type="button"
        class="btn btn-solid"
        disabled={guardando}
        onclick={() => manejarSubmit(false)}
      >
        {guardando
          ? "Guardando..."
          : modo === "editar_enviado"
            ? "Guardar cambios"
            : "Guardar y enviar"}
      </button>
    </div>
  {/if}
</dialog>
