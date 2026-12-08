<script>
  import {
    Upload,
    Sparkles,
    Check,
    X,
    Pencil,
    MessageSquare,
    AlertTriangle,
    HelpCircle,
    RotateCcw,
    Trash2,
    FileText,
    RefreshCw,
    CheckCheck,
    ChevronDown,
    Info,
  } from "@lucide/svelte";
  import MasivoEditModal from "./MasivoEditModal.svelte";

  let {
    archivosDisponibles = [],
    archivoActual = null,
    defensorArchivo = "",
    aiStatus = { configured: false },
    juzgadosGuardados = [],
    tiposGuardados = [],
    lote = null,
    capacidadPlanilla = null,
    procesando = false,
    onCambiarArchivoDestino = null,
    onPrepararYProcesar = null,
    onEnviarCaso = null,
    onEnviarSeguros = null,
    onRechazarCaso = null,
    onConfirmarDuplicado = null,
    onReevaluarPendientes = null,
    onEditarRecienEnviado = null,
    onDeshacerEnvio = null,
    onLimpiarLote = null,
    onAbrirConfigIa = null,
    onAgregarJuzgado = null,
    onEliminarJuzgado = null,
    onAgregarTipo = null,
    onEliminarTipo = null,
  } = $props();

  let subTab = $state("por_revisar"); // "por_revisar" | "falta_info" | "enviados"
  let textoPegado = $state("");
  let archivosAdjuntos = $state([]); // Array<{ nombre: string, b64: string }>
  let dragActivo = $state(false);
  let errorEntrada = $state("");
  let archivoDestinoSeleccionado = $state("");
  let comentariosAbiertos = $state({});
  let comentariosTexto = $state({});
  let casoEnEdicion = $state(null);
  let modoEdicionModal = $state("enviar");
  let dupModalInicial = $state(null);
  let enviandoId = $state("");
  let enviandoBatch = $state(false);
  let menuEnviarAbierto = $state(false);
  let menuEnviarWrapEl = $state(null);
  let fileInputEl = $state(null);

  $effect(() => {
    const fallback = lote?.archivo_destino || archivoActual || archivosDisponibles[0] || "";
    if (!archivoDestinoSeleccionado || !archivosDisponibles.includes(archivoDestinoSeleccionado)) {
      archivoDestinoSeleccionado = fallback;
    }
  });

  function uint8ABase64(bytes) {
    let bin = "";
    const chunk = 0x8000;
    for (let i = 0; i < bytes.length; i += chunk) {
      bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
    }
    return btoa(bin);
  }

  async function cargarArchivosDesdeLista(fileList) {
    errorEntrada = "";
    const files = Array.from(fileList || []);
    if (files.length === 0) return;

    const nuevos = [];
    const errores = [];
    for (const file of files) {
      const nombre = String(file.name || "");
      const lower = nombre.toLowerCase();
      if (lower.endsWith(".doc")) {
        errores.push(`${nombre}: el formato antiguo .doc no es compatible.`);
        continue;
      }
      if (
        !lower.endsWith(".pdf") &&
        !lower.endsWith(".docx") &&
        !lower.endsWith(".txt") &&
        !lower.endsWith(".md") &&
        !lower.endsWith(".csv")
      ) {
        errores.push(`${nombre}: formato no soportado (usa .pdf, .docx, .txt, .md o .csv).`);
        continue;
      }
      try {
        const buf = await file.arrayBuffer();
        nuevos.push({ nombre, b64: uint8ABase64(new Uint8Array(buf)) });
      } catch (e) {
        errores.push(`No se pudo leer ${nombre}: ${e?.message || e}`);
      }
    }

    if (nuevos.length > 0) {
      const mapa = new Map(archivosAdjuntos.map((a) => [a.nombre, a]));
      for (const item of nuevos) {
        mapa.set(item.nombre, item);
      }
      archivosAdjuntos = Array.from(mapa.values());
    }
    if (errores.length > 0) {
      errorEntrada = errores.join(" ");
    }
  }

  async function manejarInputFile(e) {
    const inputEl = e.currentTarget;
    const files = Array.from(inputEl?.files || []);
    if (inputEl) inputEl.value = "";
    await cargarArchivosDesdeLista(files);
  }

  async function manejarDrop(e) {
    e.preventDefault();
    dragActivo = false;
    if (e.dataTransfer?.files?.length) {
      await cargarArchivosDesdeLista(e.dataTransfer.files);
    }
  }

  async function iniciarAnalisisLote() {
    errorEntrada = "";
    const destino = archivoDestinoSeleccionado || archivoActual || "";
    if (!destino) {
      errorEntrada = "Selecciona una planilla de destino.";
      return;
    }
    if (!textoPegado.trim() && archivosAdjuntos.length === 0) {
      errorEntrada = "Pega texto de audiencias o adjunta uno o más archivos .pdf, .docx, .txt, .md o .csv.";
      return;
    }
    await onPrepararYProcesar?.({
      archivoDestino: destino,
      textoDirecto: textoPegado.trim() ? textoPegado : null,
      archivoNombre: archivosAdjuntos[0]?.nombre || null,
      archivoB64: archivosAdjuntos[0]?.b64 || null,
      archivos:
        archivosAdjuntos.length > 0
          ? archivosAdjuntos.map((a) => ({ nombre: a.nombre, contenido_b64: a.b64 }))
          : null,
    });
    subTab = "por_revisar";
  }

  let casosPorRevisar = $derived(
    (lote?.casos ?? [])
      .filter((c) => c.estado === "por_revisar" || c.estado === "error")
      .slice()
      .sort((a, b) => (b.confianza_porcentaje ?? 0) - (a.confianza_porcentaje ?? 0))
  );

  let casosFaltaInfo = $derived(
    (lote?.casos ?? [])
      .filter((c) => c.estado === "falta_info")
      .slice()
      .sort((a, b) => (b.confianza_porcentaje ?? 0) - (a.confianza_porcentaje ?? 0))
  );

  let casosRecienEnviados = $derived(
    (lote?.casos ?? []).filter((c) => c.estado === "enviado")
  );

  let casosElegiblesLote = $derived(
    casosPorRevisar.filter(
      (c) =>
        c.estado === "por_revisar" &&
        !c.posible_duplicado &&
        Boolean(c.prediccion?.radicado?.trim())
    )
  );

  let casosSeguros100 = $derived(
    casosElegiblesLote.filter(
      (c) => (c.confianza_porcentaje ?? 0) === 100 && c.verificado_100 !== false
    )
  );

  let casosSeguros95 = $derived(
    casosElegiblesLote.filter((c) => (c.confianza_porcentaje ?? 0) >= 95)
  );

  let bloqueoEnvio = $derived(enviandoBatch || Boolean(enviandoId));

  let mostrarBannerReevaluacion = $derived(
    !procesando &&
      (lote?.ediciones_desde_ultima_reevaluacion ?? 0) >= 3 &&
      casosPorRevisar.length + casosFaltaInfo.length > 0
  );

  $effect(() => {
    if (subTab !== "por_revisar" || procesando || casosSeguros95.length === 0) {
      menuEnviarAbierto = false;
    }
  });

  $effect(() => {
    if (!menuEnviarAbierto || typeof window === "undefined") return;
    const onPointerDown = (e) => {
      if (menuEnviarWrapEl && !menuEnviarWrapEl.contains(e.target)) {
        menuEnviarAbierto = false;
      }
    };
    const onKeyDown = (e) => {
      if (e.key === "Escape") {
        menuEnviarAbierto = false;
        e.stopPropagation();
      }
    };
    window.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  });

  function infoConfianza(pct) {
    const n = Number(pct ?? 0);
    if (n >= 100) {
      return { cls: "is-perfect", label: "100% · Todo verificado" };
    }
    if (n >= 95) {
      return { cls: "is-high", label: `${n}% · Seguro (riesgo mínimo)` };
    }
    if (n >= 90) {
      return { cls: "is-review", label: `${n}% · Seguro (revisar)` };
    }
    if (n >= 80) {
      return { cls: "is-mid", label: `${n}% · Poco seguro (revisar)` };
    }
    return { cls: "is-low", label: `${n}% · Baja seguridad` };
  }

  function toggleComentario(casoId) {
    comentariosAbiertos = {
      ...comentariosAbiertos,
      [casoId]: !comentariosAbiertos[casoId],
    };
  }

  async function manejarEnviarDirecto(c) {
    if (!c?.prediccion || bloqueoEnvio) return;
    if (c.posible_duplicado) {
      dupModalInicial = c.posible_duplicado;
      modoEdicionModal = "enviar";
      casoEnEdicion = c;
      return;
    }
    enviandoId = c.id;
    try {
      const com = String(comentariosTexto[c.id] || c.comentario_usuario || "").trim();
      await onEnviarCaso?.({
        caso: c,
        datosFinales: c.prediccion,
        comentarioUsuario: com || null,
        permitirDuplicado: false,
      });
    } catch (err) {
      const msg = String(err || "");
      if (msg.startsWith("POSIBLE_DUPLICADO:")) {
        try {
          dupModalInicial = JSON.parse(msg.slice("POSIBLE_DUPLICADO:".length));
        } catch {
          dupModalInicial = null;
        }
        modoEdicionModal = "enviar";
        casoEnEdicion = c;
      } else {
        dupModalInicial = null;
        modoEdicionModal = "enviar";
        casoEnEdicion = c;
        errorEntrada = msg;
      }
    } finally {
      enviandoId = "";
    }
  }

  async function manejarEnviarSeguros(lista = casosSeguros95) {
    if (!Array.isArray(lista) || lista.length === 0 || procesando || bloqueoEnvio) {
      return;
    }
    menuEnviarAbierto = false;
    enviandoBatch = true;
    try {
      const res = await onEnviarSeguros?.(lista);
      if (res?.stoppedCaso) {
        dupModalInicial = res.duplicado || res.stoppedCaso.posible_duplicado || null;
        modoEdicionModal = "enviar";
        casoEnEdicion = res.stoppedCaso;
      }
    } finally {
      enviandoBatch = false;
    }
  }

  async function manejarRechazar(c) {
    if (!c || bloqueoEnvio) return;
    enviandoId = c.id;
    try {
      const com = String(comentariosTexto[c.id] || c.comentario_usuario || "").trim();
      await onRechazarCaso?.({
        caso: c,
        comentarioUsuario: com || null,
      });
    } finally {
      enviandoId = "";
    }
  }

  async function manejarConfirmarDuplicado(c, comentarioOverride = null) {
    if (!c || bloqueoEnvio) return;
    enviandoId = c.id;
    try {
      const rawCom =
        comentarioOverride !== null
          ? comentarioOverride
          : comentariosTexto[c.id] || c.comentario_usuario || "";
      const com = String(rawCom).trim();
      await onConfirmarDuplicado?.({
        caso: c,
        comentarioUsuario: com || null,
      });
      if (casoEnEdicion?.id === c.id) {
        casoEnEdicion = null;
        dupModalInicial = null;
      }
    } finally {
      enviandoId = "";
    }
  }

  async function manejarGuardarModal({ caso, datosFinales, comentarioUsuario, permitirDuplicado }) {
    if (!caso || bloqueoEnvio) return;
    enviandoId = caso.id;
    try {
      if (modoEdicionModal === "editar_enviado") {
        await onEditarRecienEnviado?.({
          caso,
          datosFinales,
          comentarioUsuario,
          permitirDuplicado,
        });
      } else {
        await onEnviarCaso?.({
          caso,
          datosFinales,
          comentarioUsuario,
          permitirDuplicado,
        });
      }
      casoEnEdicion = null;
      dupModalInicial = null;
    } finally {
      enviandoId = "";
    }
  }

  async function manejarDeshacer(c) {
    if (!c || bloqueoEnvio) return;
    enviandoId = c.id;
    try {
      await onDeshacerEnvio?.(c);
    } finally {
      enviandoId = "";
    }
  }
</script>

<section class="masivo-workspace" aria-label="Procesamiento masivo de audiencias">
  <div class="card masivo-setup-card">
    <div class="masivo-setup-head">
      <div>
        <h1 class="masivo-title">Procesos Masivos</h1>
        <p class="masivo-subtitle">
          Sube uno o varios PDF, Word (.docx), .txt, .md o .csv, o pega múltiples casos; revisa de mayor a menor confianza y envía con un clic.
        </p>
      </div>
      <div class="masivo-dest-group">
        <div class="field masivo-dest-field">
          <label class="field-label" for="masivo-planilla-dest">Planilla de destino</label>
          <select
            id="masivo-planilla-dest"
            class="input"
            aria-label="Planilla de destino"
            value={archivoDestinoSeleccionado}
            disabled={procesando}
            onchange={(e) => {
              archivoDestinoSeleccionado = e.currentTarget.value;
              onCambiarArchivoDestino?.(archivoDestinoSeleccionado);
            }}
          >
            {#if archivosDisponibles.length === 0}
              <option value="">Sin planillas creadas</option>
            {/if}
            {#each archivosDisponibles as arch (arch)}
              <option value={arch}>{arch}</option>
            {/each}
          </select>
        </div>
        {#if capacidadPlanilla}
          <div class="masivo-cap-pill {capacidadPlanilla.disponibles <= 10 ? 'is-low' : ''}">
            <strong>{capacidadPlanilla.registros_actuales}/{capacidadPlanilla.capacidad_maxima}</strong>
            <span>({capacidadPlanilla.disponibles} libres)</span>
          </div>
        {/if}
      </div>
    </div>

    {#if !aiStatus?.configured}
      <div class="masivo-ai-alert" role="status">
        <AlertTriangle size={14} />
        <span>Configura una clave API de OpenAI o Gemini para procesar lotes con IA.</span>
        {#if onAbrirConfigIa}
          <button type="button" class="inline-action-link" onclick={onAbrirConfigIa}>
            Configurar IA
          </button>
        {/if}
      </div>
    {/if}

    <div
      class="masivo-input-area {dragActivo ? 'is-dragging' : ''}"
      role="region"
      aria-label="Zona para cargar archivo o pegar audiencias"
      ondragover={(e) => {
        e.preventDefault();
        dragActivo = true;
      }}
      ondragleave={() => (dragActivo = false)}
      ondrop={manejarDrop}
    >
      <div class="masivo-upload-bar">
        <input
          bind:this={fileInputEl}
          type="file"
          multiple
          accept=".pdf,.docx,.txt,.md,.csv,application/pdf,application/vnd.openxmlformats-officedocument.wordprocessingml.document,text/plain,text/markdown,text/csv,text/comma-separated-values"
          class="sr-only-input"
          aria-label="Adjuntar archivos de audiencias (.pdf, .docx, .txt, .md o .csv)"
          onchange={manejarInputFile}
        />
        <button
          type="button"
          class="btn btn-subtle"
          disabled={procesando}
          onclick={() => fileInputEl?.click()}
        >
          <Upload size={14} />
          <span>Adjuntar PDF / Word / TXT / MD / CSV</span>
        </button>

        {#each archivosAdjuntos as adj (adj.nombre)}
          <span class="masivo-file-chip">
            <FileText size={13} />
            <span class="masivo-file-chip-name" title={adj.nombre}>{adj.nombre}</span>
            <button
              type="button"
              class="ia-pill-remove-btn"
              aria-label={`Quitar archivo ${adj.nombre}`}
              onclick={() => {
                archivosAdjuntos = archivosAdjuntos.filter((a) => a.nombre !== adj.nombre);
              }}
            >
              <X size={11} />
            </button>
          </span>
        {/each}
        {#if archivosAdjuntos.length === 0 && defensorArchivo}
          <span class="shortcut-hint">Contexto activo: {defensorArchivo}</span>
        {/if}
      </div>

      <textarea
        class="input masivo-textarea"
        rows="4"
        aria-label="Texto con múltiples audiencias"
        placeholder="Pega aquí todas las audiencias del documento (numeradas, separadas por líneas en blanco o texto corrido)..."
        bind:value={textoPegado}
        disabled={procesando}
      ></textarea>
    </div>

    {#if errorEntrada}
      <p class="form-error" role="alert">{errorEntrada}</p>
    {/if}

    <div class="masivo-setup-actions">
      <button
        type="button"
        class="btn btn-solid"
        disabled={procesando || !archivoDestinoSeleccionado || (!textoPegado.trim() && archivosAdjuntos.length === 0)}
        onclick={iniciarAnalisisLote}
      >
        <Sparkles size={14} />
        <span>{procesando ? "Analizando lote..." : "Analizar lote"}</span>
      </button>
      {#if lote}
        <button
          type="button"
          class="btn btn-subtle"
          disabled={procesando}
          onclick={() => {
            textoPegado = "";
            archivosAdjuntos = [];
            onLimpiarLote?.();
          }}
        >
          <Trash2 size={13} />
          <span>Nuevo lote</span>
        </button>
      {/if}
    </div>

    {#if procesando && lote}
      <div class="masivo-progress-wrap" role="status">
        <div class="masivo-progress-head">
          <span>Procesando casos con IA ({lote.procesados} de {lote.total_casos})...</span>
          <span>
            {lote.total_casos > 0 ? Math.round((lote.procesados / lote.total_casos) * 100) : 0}%
          </span>
        </div>
        <div class="masivo-progress-track" aria-hidden="true">
          <div
            class="masivo-progress-fill"
            style="width: {lote.total_casos > 0 ? Math.round((lote.procesados / lote.total_casos) * 100) : 0}%"
          ></div>
        </div>
      </div>
    {/if}
  </div>

  {#if mostrarBannerReevaluacion}
    <div class="masivo-reeval-banner" role="status">
      <div class="masivo-reeval-text">
        <RefreshCw size={14} />
        <span>
          Ya corregiste o comentaste <strong>{lote.ediciones_desde_ultima_reevaluacion}</strong> casos.
          Puedes re-evaluar los {casosPorRevisar.length + casosFaltaInfo.length} pendientes con lo aprendido.
        </span>
      </div>
      <button
        type="button"
        class="btn btn-subtle"
        onclick={() => onReevaluarPendientes?.()}
      >
        Re-evaluar pendientes
      </button>
    </div>
  {/if}

  {#if lote}
    <div class="masivo-subtabs-bar">
      <div class="masivo-subtabs" role="tablist" aria-label="Bandejas de revisión masiva">
        <button
          type="button"
          role="tab"
          aria-selected={subTab === "por_revisar"}
          class="masivo-subtab {subTab === 'por_revisar' ? 'active' : ''}"
          onclick={() => (subTab = "por_revisar")}
        >
          <span>Por revisar</span>
          <span class="tab-count">{casosPorRevisar.length}</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={subTab === "falta_info"}
          class="masivo-subtab {subTab === 'falta_info' ? 'active' : ''}"
          onclick={() => (subTab = "falta_info")}
        >
          <span>Falta información</span>
          <span class="tab-count">{casosFaltaInfo.length}</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={subTab === "enviados"}
          class="masivo-subtab {subTab === 'enviados' ? 'active' : ''}"
          onclick={() => (subTab = "enviados")}
        >
          <span>Recién enviados</span>
          <span class="tab-count">{casosRecienEnviados.length}</span>
        </button>
      </div>

      {#if subTab === "por_revisar" && !procesando && (casosSeguros95.length > 0 || enviandoBatch)}
        <div class="masivo-batch-send-wrap" bind:this={menuEnviarWrapEl}>
          <button
            type="button"
            class="btn btn-solid masivo-batch-send-trigger"
            aria-haspopup="menu"
            aria-expanded={menuEnviarAbierto}
            disabled={procesando || bloqueoEnvio}
            onclick={() => (menuEnviarAbierto = !menuEnviarAbierto)}
          >
            <CheckCheck size={14} />
            <span>{enviandoBatch ? "Enviando..." : "Enviar"}</span>
            <span class="masivo-batch-count">{casosSeguros95.length}</span>
            <ChevronDown size={14} />
          </button>

          {#if menuEnviarAbierto}
            <div class="masivo-batch-send-menu" role="menu" aria-label="Opciones de envío masivo">
              <button
                type="button"
                role="menuitem"
                class="masivo-batch-menu-item"
                disabled={casosSeguros100.length === 0 || bloqueoEnvio}
                onclick={() => {
                  menuEnviarAbierto = false;
                  manejarEnviarSeguros(casosSeguros100);
                }}
              >
                <span class="masivo-batch-menu-row">
                  <span class="masivo-batch-menu-title">Solo 100% seguros</span>
                  <span class="masivo-batch-menu-count">({casosSeguros100.length})</span>
                </span>
                <span class="masivo-batch-menu-sub">Todo verificado sin dudas</span>
              </button>
              <button
                type="button"
                role="menuitem"
                class="masivo-batch-menu-item"
                disabled={casosSeguros95.length === 0 || bloqueoEnvio}
                onclick={() => {
                  menuEnviarAbierto = false;
                  manejarEnviarSeguros(casosSeguros95);
                }}
              >
                <span class="masivo-batch-menu-row">
                  <span class="masivo-batch-menu-title">100% y ≥ 95% seguros</span>
                  <span class="masivo-batch-menu-count">({casosSeguros95.length})</span>
                </span>
                <span class="masivo-batch-menu-sub">Incluye casos con riesgo mínimo</span>
              </button>
            </div>
          {/if}
        </div>
      {/if}
    </div>

    <div class="masivo-cases-list">
      {#if subTab === "por_revisar"}
        {#if casosPorRevisar.length === 0}
          <p class="masivo-empty-state">
            No quedan casos por revisar en este lote.
          </p>
        {:else}
          {#each casosPorRevisar as c (c.id)}
            {@const p = c.prediccion}
            {@const conf = infoConfianza(c.confianza_porcentaje)}
            <article class="card masivo-case-card" data-caso-id={c.id}>
              <div class="masivo-case-head">
                <div class="masivo-case-badges">
                  <span class="masivo-case-num">Caso #{c.indice + 1}</span>
                  {#if c.estado === "error"}
                    <span class="masivo-conf-pill is-low">Error IA</span>
                  {:else}
                    <span class="masivo-conf-pill {conf.cls}">
                      {conf.label}
                    </span>
                  {/if}
                  {#if c.posible_duplicado}
                    <span class="masivo-warn-pill">
                      Posible duplicado (#{c.posible_duplicado.numero})
                    </span>
                  {/if}
                  {#if c.campos_dudosos?.length > 0}
                    <span class="masivo-warn-pill">
                      Revisar: {c.campos_dudosos.join(", ")}
                    </span>
                  {/if}
                </div>
              </div>

              {#if c.estado !== "error" && c.razones_incertidumbre?.length > 0 && (c.confianza_porcentaje ?? 0) < 100}
                <p class="masivo-uncertainty-note">
                  <Info size={12} />
                  <span>{c.razones_incertidumbre.join(" · ")}</span>
                </p>
              {/if}

              <div class="masivo-orig-box">
                <span class="masivo-orig-label">Texto original</span>
                <p class="masivo-orig-text">{c.texto_original}</p>
              </div>

              {#if c.error_msg}
                <p class="form-error">{c.error_msg}</p>
              {:else if p}
                <div class="masivo-fields-wrap">
                  <div class="masivo-field-kv">
                    <span class="masivo-k">Radicado</span>
                    <span class="masivo-v">{p.radicado || "—"}</span>
                  </div>
                  <div class="masivo-field-kv">
                    <span class="masivo-k">Tipo</span>
                    <span class="masivo-v">{p.tipo || "—"}</span>
                  </div>
                  <div class="masivo-field-kv">
                    <span class="masivo-k">Juzgado</span>
                    <span class="masivo-v">{p.juzgado || "—"}</span>
                  </div>
                  <div class="masivo-field-kv">
                    <span class="masivo-k">Fecha / Hora</span>
                    <span class="masivo-v">{p.fecha || "—"} {p.hora || ""}</span>
                  </div>
                  <div class="masivo-field-kv">
                    <span class="masivo-k">Realizada</span>
                    <span class="masivo-v">
                      <span class="badge {p.realizada === 'SI' ? 'badge-si' : 'badge-no'}">
                        {p.realizada || "—"}
                      </span>
                      {#if p.realizada === "NO" && p.motivo}
                        <span class="masivo-motivo-inline">· {p.motivo}</span>
                      {/if}
                    </span>
                  </div>
                  <div class="masivo-field-kv masivo-field-wide">
                    <span class="masivo-k">Observaciones</span>
                    <span class="masivo-v">{p.observaciones || "—"}</span>
                  </div>
                </div>
              {/if}

              {#if comentariosAbiertos[c.id]}
                <div class="masivo-comment-row">
                  <input
                    type="text"
                    class="input"
                    aria-label="Comentario opcional para la IA caso #{c.indice + 1}"
                    placeholder="Comentario opcional para la IA (se enviará junto con este caso)..."
                    value={comentariosTexto[c.id] ?? c.comentario_usuario ?? ""}
                    oninput={(e) => {
                      comentariosTexto = {
                        ...comentariosTexto,
                        [c.id]: e.currentTarget.value,
                      };
                    }}
                  />
                </div>
              {/if}

              <div class="masivo-case-actions">
                <button
                  type="button"
                  class="btn btn-subtle"
                  onclick={() => toggleComentario(c.id)}
                >
                  <MessageSquare size={13} />
                  <span>{comentariosAbiertos[c.id] ? "Ocultar comentario" : "Comentar"}</span>
                </button>
                <button
                  type="button"
                  class="btn btn-subtle"
                  disabled={bloqueoEnvio}
                  onclick={() => {
                    dupModalInicial = null;
                    modoEdicionModal = "enviar";
                    casoEnEdicion = c;
                  }}
                >
                  <Pencil size={13} />
                  <span>Editar</span>
                </button>
                <button
                  type="button"
                  class="btn btn-subtle masivo-reject-btn"
                  disabled={bloqueoEnvio}
                  onclick={() => manejarRechazar(c)}
                >
                  <X size={13} />
                  <span>Falta info</span>
                </button>
                {#if c.posible_duplicado}
                  <button
                    type="button"
                    class="btn btn-subtle masivo-dup-btn"
                    disabled={bloqueoEnvio}
                    onclick={() => manejarConfirmarDuplicado(c)}
                  >
                    <CheckCheck size={13} />
                    <span>Sí, duplicado</span>
                  </button>
                {/if}
                <button
                  type="button"
                  class="btn btn-solid"
                  disabled={!p || bloqueoEnvio}
                  onclick={() => manejarEnviarDirecto(c)}
                >
                  <Check size={13} />
                  <span>{enviandoId === c.id ? "Enviando..." : "Enviar"}</span>
                </button>
              </div>
            </article>
          {/each}
        {/if}
      {:else if subTab === "falta_info"}
        {#if casosFaltaInfo.length === 0}
          <p class="masivo-empty-state">
            No hay casos retenidos por falta de información.
          </p>
        {:else}
          {#each casosFaltaInfo as c (c.id)}
            {@const p = c.prediccion}
            {@const conf = infoConfianza(c.confianza_porcentaje)}
            <article class="card masivo-case-card is-missing" data-caso-id={c.id}>
              <div class="masivo-case-head">
                <div class="masivo-case-badges">
                  <span class="masivo-case-num">Caso #{c.indice + 1}</span>
                  <span class="masivo-conf-pill {conf.cls}">
                    {conf.label} · Información incompleta
                  </span>
                </div>
              </div>

              {#if c.razones_incertidumbre?.length > 0 && (c.confianza_porcentaje ?? 0) < 100}
                <p class="masivo-uncertainty-note">
                  <Info size={12} />
                  <span>{c.razones_incertidumbre.join(" · ")}</span>
                </p>
              {/if}

              <div class="masivo-orig-box">
                <span class="masivo-orig-label">Texto original</span>
                <p class="masivo-orig-text">{c.texto_original}</p>
              </div>

              {#if p}
                <div class="masivo-fields-wrap">
                  <div class="masivo-field-kv">
                    <span class="masivo-k">Radicado</span>
                    <span class="masivo-v">{p.radicado || "—"}</span>
                  </div>
                  <div class="masivo-field-kv">
                    <span class="masivo-k">Tipo</span>
                    <span class="masivo-v">{p.tipo || "—"}</span>
                  </div>
                  <div class="masivo-field-kv">
                    <span class="masivo-k">Juzgado</span>
                    <span class="masivo-v">{p.juzgado || "—"}</span>
                  </div>
                  <div class="masivo-field-kv">
                    <span class="masivo-k">Fecha / Hora</span>
                    <span class="masivo-v">{p.fecha || "—"} {p.hora || ""}</span>
                  </div>
                </div>
              {/if}

              <p class="masivo-missing-note">
                <HelpCircle size={13} />
                <span>
                  {c.pregunta_falta_info || "Faltan datos clave para registrar esta audiencia en la planilla."}
                </span>
              </p>

              {#if comentariosAbiertos[c.id]}
                <div class="masivo-comment-row">
                  <input
                    type="text"
                    class="input"
                    aria-label="Motivo del descarte caso #{c.indice + 1}"
                    placeholder="Explica qué dato faltaba para enseñarle a la IA..."
                    value={comentariosTexto[c.id] ?? c.comentario_usuario ?? ""}
                    oninput={(e) => {
                      comentariosTexto = {
                        ...comentariosTexto,
                        [c.id]: e.currentTarget.value,
                      };
                    }}
                  />
                </div>
              {/if}

              <div class="masivo-case-actions">
                <button
                  type="button"
                  class="btn btn-subtle"
                  onclick={() => toggleComentario(c.id)}
                >
                  <MessageSquare size={13} />
                  <span>Comentar</span>
                </button>
                <button
                  type="button"
                  class="btn btn-subtle"
                  disabled={bloqueoEnvio}
                  onclick={() => {
                    dupModalInicial = null;
                    modoEdicionModal = "enviar";
                    casoEnEdicion = c;
                  }}
                >
                  <Pencil size={13} />
                  <span>Editar y enviar</span>
                </button>
                <button
                  type="button"
                  class="btn btn-danger"
                  disabled={bloqueoEnvio}
                  onclick={() => manejarRechazar(c)}
                >
                  <X size={13} />
                  <span>Confirmar falta de info</span>
                </button>
                {#if p?.radicado?.trim()}
                  <button
                    type="button"
                    class="btn btn-solid"
                    disabled={bloqueoEnvio}
                    title="Guardar así y enseñar a la IA que este caso sí es válido sin el dato faltante"
                    onclick={() => manejarEnviarDirecto(c)}
                  >
                    <Check size={13} />
                    <span>Enviar así</span>
                  </button>
                {/if}
              </div>
            </article>
          {/each}
        {/if}
      {:else}
        {#if casosRecienEnviados.length === 0}
          <p class="masivo-empty-state">
            Todavía no has enviado casos desde este lote.
          </p>
        {:else}
          {#each casosRecienEnviados as c (c.id)}
            {@const p = c.prediccion}
            <article class="card masivo-case-card is-sent" data-caso-id={c.id}>
              <div class="masivo-case-head">
                <div class="masivo-case-badges">
                  <span class="masivo-case-num">Caso #{c.indice + 1}</span>
                  <span class="masivo-conf-pill is-high">Enviado a {c.archivo_destino || lote.archivo_destino}</span>
                </div>
              </div>
              {#if p}
                <div class="masivo-fields-wrap">
                  <div class="masivo-field-kv">
                    <span class="masivo-k">Radicado</span>
                    <span class="masivo-v">{p.radicado}</span>
                  </div>
                  <div class="masivo-field-kv">
                    <span class="masivo-k">Tipo</span>
                    <span class="masivo-v">{p.tipo || "—"}</span>
                  </div>
                  <div class="masivo-field-kv">
                    <span class="masivo-k">Juzgado</span>
                    <span class="masivo-v">{p.juzgado || "—"}</span>
                  </div>
                  <div class="masivo-field-kv">
                    <span class="masivo-k">Fecha / Realizada</span>
                    <span class="masivo-v">{p.fecha || "—"} · {p.realizada}</span>
                  </div>
                </div>
              {/if}
              {#if c.comentario_usuario}
                <p class="shortcut-hint">Nota enviada a IA: "{c.comentario_usuario}"</p>
              {/if}
              <div class="masivo-case-actions">
                <button
                  type="button"
                  class="btn btn-subtle"
                  disabled={bloqueoEnvio}
                  onclick={() => {
                    dupModalInicial = null;
                    modoEdicionModal = "editar_enviado";
                    casoEnEdicion = c;
                  }}
                >
                  <Pencil size={13} />
                  <span>Editar en planilla</span>
                </button>
                <button
                  type="button"
                  class="btn btn-subtle masivo-reject-btn"
                  disabled={bloqueoEnvio}
                  onclick={() => manejarDeshacer(c)}
                >
                  <RotateCcw size={13} />
                  <span>Deshacer envío</span>
                </button>
              </div>
            </article>
          {/each}
        {/if}
      {/if}
    </div>
  {/if}
</section>

<MasivoEditModal
  caso={casoEnEdicion}
  modo={modoEdicionModal}
  duplicadoInicial={dupModalInicial}
  {juzgadosGuardados}
  {tiposGuardados}
  guardando={bloqueoEnvio}
  onGuardar={manejarGuardarModal}
  onConfirmarDuplicado={(casoModal, com) => manejarConfirmarDuplicado(casoModal, com)}
  onCerrar={() => {
    casoEnEdicion = null;
    dupModalInicial = null;
  }}
  {onAgregarJuzgado}
  {onEliminarJuzgado}
  {onAgregarTipo}
  {onEliminarTipo}
/>
