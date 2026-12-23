import {
  DEMO_PAGES,
  TEXTO_IA_DEMO,
  calcularTotalesRegistros,
  construirEstadisticasDemo,
  crearEstadoInicialDemo,
  crearLoteMasivoDemo,
} from "./demoFixtures.js";

const VALID_PAGE_IDS = new Set(DEMO_PAGES.map((p) => p.id));

export function parsearOpcionesDemo(searchOrParams) {
  const params =
    searchOrParams instanceof URLSearchParams
      ? searchOrParams
      : new URLSearchParams(String(searchOrParams || ""));
  const rawPage = String(params.get("page") || "formulario").trim();
  const page = VALID_PAGE_IDS.has(rawPage) ? rawPage : "formulario";
  const rawTheme = String(params.get("theme") || "dark").trim().toLowerCase();
  const theme = rawTheme === "light" ? "light" : "dark";
  const empty = params.get("empty") === "1" || page === "onboarding";
  const bar = params.get("bar") !== "0";
  const pageInfo = DEMO_PAGES.find((p) => p.id === page) || DEMO_PAGES[0];
  return {
    page,
    theme,
    empty,
    conAclaracion: Boolean(pageInfo?.conAclaracion),
    bar,
  };
}

function normalizarTextoCmp(texto = "") {
  return String(texto || "")
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/\s+/g, " ")
    .trim()
    .toLowerCase();
}

function crearDiagnosticoDemo(estado) {
  const ambitosFiltro = (ambito) =>
    estado.ambitoDiagnosticoActual === "*" ||
    ambito === "*" ||
    ambito === estado.ambitoDiagnosticoActual;

  return {
    aciertos_totales: estado.aciertos,
    correcciones_totales: estado.totalCorrecciones,
    ejemplos_positivos_totales: 16,
    llamadas_induccion_llm_total: 2,
    clusters_pendientes: 1,
    clusters_listos: 0,
    perfiles_defensores: estado.defensores.length,
    conexiones_grafo: 18,
    drift_campos_activos: [],
    enfriamiento_aclaracion: 0,
    reglas_por_estado: { activa: 3, prueba: 1 },
    metricas_por_campo: [
      {
        campo: "realizada",
        evaluaciones: 20,
        aciertos: 19,
        correcciones: 1,
        precision_ewma: 0.95,
        confianza_q10: 0.78,
        drift_activo: false,
      },
      {
        campo: "motivo",
        evaluaciones: 18,
        aciertos: 16,
        correcciones: 2,
        precision_ewma: 0.89,
        confianza_q10: 0.67,
        drift_activo: false,
      },
      {
        campo: "juzgado",
        evaluaciones: 20,
        aciertos: 18,
        correcciones: 2,
        precision_ewma: 0.9,
        confianza_q10: 0.7,
        drift_activo: false,
      },
    ],
    metricas_por_modelo: [
      {
        clave: `${estado.provider}:${
          estado.provider === "gemini" ? estado.geminiModel : estado.openaiModel
        }`,
        evaluaciones: 20,
        aciertos: 18,
        correcciones: 2,
        precision_media: 0.9,
      },
    ],
    calibracion_telemetria: {
      muestras_eval: 20,
      brier_confianza: 0.062,
      ece_confianza: 0.038,
      brier_suficiencia: 0.054,
      confianza_media_predicha: 0.89,
      tasa_acierto_observada: 0.9,
      sobreconfianza_neta: -0.01,
    },
    preferencias_estilo: {
      incluir_causas_secundarias_prob: 0.72,
      incluir_reprogramacion_prob: 0.85,
      se_fija_aplazamiento_prob: 0.5,
      instalada_reprogramada_si_prob: 0.35,
    },
    alias_validados: estado.aliasValidados.filter((a) =>
      ambitosFiltro(a.defensor_alcance)
    ),
    reglas_destacadas: estado.reglasDestacadas,
    consolidaciones_totales: estado.consolidacionesTotales,
    presion_consolidacion_global: estado.presionGlobal,
    presiones_por_defensor: [
      {
        clave: "*",
        nombre: "General (transversal)",
        presion: estado.presionGlobal,
        correcciones_sin_consolidar: 1,
        notas_sin_consolidar: 0,
        extracciones_desde_ultima: 6,
        ultima_consolidacion: estado.ultimaConsolidacion?.fecha || "",
      },
      {
        clave: "elena vargas",
        nombre: "Dra. Elena Vargas",
        presion: 1.35,
        correcciones_sin_consolidar: 2,
        notas_sin_consolidar: 1,
        extracciones_desde_ultima: 5,
        ultima_consolidacion: "",
      },
    ],
    ultima_consolidacion: estado.ultimaConsolidacion,
    perfiles_sinteticos: estado.perfilesSinteticos,
    playbook_items: estado.playbookItems,
    hechos_semanticos: estado.hechosSemanticos,
    telemetria_eficiencia: {
      extracciones_con_telemetria: 14,
      autoverificaciones_disparadas: 2,
      autoverificaciones_con_cambio: 1,
      tokens_entrada_total: 15200,
      tokens_cacheados_total: 9800,
    },
    tasa_respuesta_aclaraciones: 0.85,
    ambito_activo: estado.ambitoDiagnosticoActual,
    criterios_dinamicos: [
      ...estado.hechosSemanticos
        .filter((h) => h.activo !== false && ambitosFiltro(h.ambito || "*"))
        .map((h) => ({
          id: h.id,
          tipo_objeto: "hecho",
          ambito: h.ambito || "*",
          categoria: h.categoria || "general",
          texto: h.contenido,
          origen: h.origen || "aclaracion_usuario",
          activo: true,
          estado: "activo",
          confianza: h.confianza ?? 0.9,
          puede_editar: true,
          puede_pausar: false,
          puede_invertir: false,
          puede_olvidar: true,
          puede_mover: true,
        })),
      ...estado.playbookItems
        .filter((it) => ambitosFiltro(it.ambito || "*"))
        .map((it) => ({
          id: it.id,
          tipo_objeto: "playbook",
          ambito: it.ambito || "*",
          categoria: it.seccion || "general",
          texto: it.texto,
          origen: "playbook",
          activo: it.activo !== false,
          estado: it.activo === false ? "pausada_usuario" : "activo",
          confianza: 0.85,
          puede_editar: true,
          puede_pausar: true,
          puede_invertir: false,
          puede_olvidar: true,
          puede_mover: true,
        })),
      ...estado.heuristicas.map((h) => ({
        ...h,
        tipo_objeto: "heuristica",
        ambito: estado.ambitoDiagnosticoActual,
        origen: "heuristica_adaptativa",
        puede_editar: false,
        puede_pausar: true,
        puede_invertir: true,
        puede_olvidar: false,
        puede_mover: false,
      })),
    ],
    completitud_campos: estado.completitudCampos,
    defensores_resumen: [
      {
        clave: "elena vargas",
        nombre: "Dra. Elena Vargas",
        aciertos: 13,
        correcciones: 2,
        tasa_acierto: 0.867,
        por_campo: [],
      },
      {
        clave: "mateo rios",
        nombre: "Dr. Mateo Ríos",
        aciertos: 5,
        correcciones: 1,
        tasa_acierto: 0.833,
        por_campo: [],
      },
    ],
  };
}

function construirConfigPublicaDemo(estado) {
  const model =
    estado.provider === "gemini" ? estado.geminiModel : estado.openaiModel;
  return {
    provider: estado.provider,
    openai_model: estado.openaiModel,
    gemini_model: estado.geminiModel,
    theme: estado.theme,
    defensores: estado.defensores,
    juzgados: estado.juzgados,
    tipos_audiencia: estado.tiposAudiencia,
    consolidacion_ia_activa: estado.consolidacionIaActiva,
    usar_resumen_consolidado: estado.usarResumenConsolidado,
    status: {
      configured: true,
      provider: estado.provider,
      model,
      has_openai_key: true,
      has_gemini_key: false,
      masked_openai_key: "demo-offline-local",
      masked_gemini_key: "",
    },
  };
}

function construirResumenAprendizajeDemo(estado, huboCorreccion = false) {
  return {
    aciertos: estado.aciertos,
    total_correcciones: estado.totalCorrecciones,
    total_reglas: estado.totalReglas,
    pendientes_exportar: estado.pendientesExportar,
    pendientes_ia: estado.pendientesIa,
    pendientes_uso: estado.pendientesUso,
    total_audiencias_contabilizadas: estado.totalAudienciasContabilizadas,
    puede_exportar: true,
    hubo_correccion: huboCorreccion,
    aclaracion_pendiente: estado.aclaracionPendiente,
  };
}

function construirEstadoDriveDemo(estado) {
  return {
    conectado: estado.driveConectado,
    email: estado.driveEmail,
    nombre: estado.driveNombre,
    foto_url: estado.driveFotoUrl,
    auto_sync: estado.driveAutoSync,
    client_id_configurado: true,
    tiene_client_id_embebido: true,
    client_id_custom: "",
    ultima_sincronizacion: estado.driveUltimaSync,
    ultimo_error: "",
  };
}

function extraerAudienciaOfflineDemo(texto = "") {
  const raw = String(texto || "").trim();
  const radMatch = raw.match(/\b(\d{15,23})\b/);
  const radicadoNum = radMatch ? radMatch[1] : "110016000000202600205";
  const lower = normalizarTextoCmp(raw);
  const noRealizada =
    lower.includes("no realizada") ||
    lower.includes("fracas") ||
    lower.includes("aplaz") ||
    lower.includes("suspend");

  let motivo = "";
  if (noRealizada) {
    if (lower.includes("fiscal")) motivo = "Fiscalía";
    else if (lower.includes("usuario")) motivo = "Usuario";
    else if (lower.includes("inpec")) motivo = "INPEC";
    else motivo = "Juez";
  }

  return {
    radicado: `ANDRÉS EJEMPLO TORRES - ${radicadoNum}`,
    tipo_audiencia: "Audiencia de juicio oral",
    tipo_otra: "",
    fecha: "14/11/2026",
    hora: "09",
    minuto: "30",
    juzgado: "Juzgado 2 Penal del Circuito Demo",
    se_realizo: noRealizada ? "NO" : "SI",
    motivo,
    observaciones: noRealizada
      ? `Audiencia no realizada según nota demo (${motivo}).`
      : "Audiencia de juicio oral realizada sin novedad con práctica testimonial.",
    reglas_inyectadas: [],
    ejemplos_inyectados: [],
    prediccion_local: {
      realizada: noRealizada ? "NO" : "SI",
      realizada_confianza: 0.91,
      motivo: motivo || null,
      motivo_confianza: motivo ? 0.82 : 0.25,
      juzgado_sugerido: "Juzgado 2 Penal del Circuito Demo",
      tipo_sugerido: "Audiencia de juicio oral",
      radicado_sugerido: null,
      muestras_entrenamiento: 20,
      realizadas_clases_vistas: 2,
      realizada_soporte_clase: 12,
      motivos_clases_vistas: 3,
      motivo_soporte_clase: 4,
      knn_realizada_acuerdo: true,
      knn_motivo_acuerdo: true,
      drift_realizada: false,
      drift_motivo: false,
    },
  };
}

function crearStorageMemoriaDemo(inicial = {}) {
  const store = new Map(
    Object.entries(inicial).map(([k, v]) => [String(k), String(v)])
  );
  return {
    get length() {
      return store.size;
    },
    clear() {
      store.clear();
    },
    getItem(key) {
      const k = String(key);
      return store.has(k) ? store.get(k) : null;
    },
    key(index) {
      const i = Number(index);
      if (!Number.isInteger(i) || i < 0 || i >= store.size) return null;
      return Array.from(store.keys())[i] ?? null;
    },
    removeItem(key) {
      store.delete(String(key));
    },
    setItem(key, value) {
      store.set(String(key), String(value));
    },
  };
}

function sincronizarLotePorRutas(estado, mapearRuta) {
  if (!estado.loteMasivo) return;
  const nuevoDestinoLote = mapearRuta(String(estado.loteMasivo.archivo_destino || ""));
  if (nuevoDestinoLote === null) {
    estado.loteMasivo = null;
    return;
  }
  estado.loteMasivo = {
    ...estado.loteMasivo,
    archivo_destino: nuevoDestinoLote,
    casos: estado.loteMasivo.casos.map((c) => {
      const dest = String(c.archivo_destino || "");
      const mapeado = dest ? mapearRuta(dest) : nuevoDestinoLote;
      return mapeado === null ? c : { ...c, archivo_destino: mapeado };
    }),
  };
}

function clonarRegistrosDemo(registros = []) {
  return registros.map((r) => ({ ...r }));
}

function limpiarRegistroParaUi(reg) {
  const { _demo_id: _omit, ...resto } = reg;
  return resto;
}

function sincronizarFilasCasosEnviados(estado, nombreArchivo) {
  if (!estado.loteMasivo) return;
  const regs = estado.registrosPorArchivo[nombreArchivo] || [];
  const filaPorId = new Map();
  for (const r of regs) {
    if (r._demo_id) filaPorId.set(r._demo_id, r.fila_excel);
  }
  estado.loteMasivo = {
    ...estado.loteMasivo,
    casos: estado.loteMasivo.casos.map((c) => {
      if (
        c.estado !== "enviado" ||
        (c.archivo_destino || estado.loteMasivo.archivo_destino) !== nombreArchivo
      ) {
        return c;
      }
      if (c.huella_excel && filaPorId.has(c.huella_excel)) {
        return { ...c, fila_excel: filaPorId.get(c.huella_excel) };
      }
      const { fila_excel: _f, huella_excel: _h, ...resto } = c;
      return resto;
    }),
  };
}

function agregarRegistroDemoEnPlanilla(estado, nombreArchivo, datos, demoId) {
  const actual = estado.registrosPorArchivo[nombreArchivo] || [];
  const nextNum = actual.length + 1;
  const nextFila = 11 + actual.length;
  const tipoFinal =
    String(datos?.tipo || "").trim() === "Otra"
      ? String(datos?.tipo_otra || "Otra").trim()
      : String(datos?.tipo || "Audiencia preliminar").trim();
  const nuevoRegistro = {
    _demo_id: demoId,
    numero: nextNum,
    fila_excel: nextFila,
    radicado: String(datos?.radicado || "REGISTRO DEMO").trim(),
    tipo: tipoFinal,
    fecha: String(datos?.fecha || "18/11/2026").trim(),
    hora: String(datos?.hora || "").trim(),
    juzgado: String(datos?.juzgado || "").trim(),
    realizada: String(datos?.realizada || "SI").trim().toUpperCase(),
    motivo: String(datos?.motivo || "").trim(),
    observaciones: String(datos?.observaciones || "").trim(),
  };
  const actualizado = [...actual, nuevoRegistro];
  estado.registrosPorArchivo[nombreArchivo] = actualizado;
  return {
    registro: nuevoRegistro,
    totales: calcularTotalesRegistros(actualizado),
  };
}

function esperarMs(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function esperarElemento(selector, timeoutMs = 6000) {
  const inicio = Date.now();
  while (Date.now() - inicio < timeoutMs) {
    const el = document.querySelector(selector);
    if (el) return el;
    await esperarMs(40);
  }
  return null;
}

async function esperarElementoRequerido(selector, etiqueta, timeoutMs = 4000) {
  const el = await esperarElemento(selector, timeoutMs);
  if (!el) {
    throw new Error(
      `No apareció la vista demo '${etiqueta}' (selector esperado: ${selector}).`
    );
  }
  return el;
}

function buscarBotonPorTexto(selector, textoBuscado) {
  const objetivo = textoBuscado.trim().toLowerCase();
  const nodos = Array.from(document.querySelectorAll(selector));
  return (
    nodos.find((el) => {
      const span = el.querySelector("span");
      const texto = (span?.textContent || el.textContent || "").trim().toLowerCase();
      return texto === objetivo || texto.startsWith(objetivo);
    }) || null
  );
}

async function seleccionarTabPrincipal(nombreTab) {
  const btn = buscarBotonPorTexto('.topbar-nav button[role="tab"]', nombreTab);
  if (!btn) {
    throw new Error(`No se encontró la pestaña principal '${nombreTab}'.`);
  }
  btn.click();
  await esperarMs(60);
}

async function seleccionarSubTabMasivo(nombreTab) {
  const btn = buscarBotonPorTexto('.masivo-subtabs button[role="tab"]', nombreTab);
  if (!btn) {
    throw new Error(`No se encontró la subpestaña masiva '${nombreTab}'.`);
  }
  btn.click();
  await esperarMs(60);
}

async function aplicarEscenarioDemo(pageId, opts) {
  await esperarElementoRequerido(".topbar-nav", "barra superior");
  if (!opts.empty) {
    await esperarElementoRequerido(".active-doc-name", "planilla activa", 3000);
  }

  switch (pageId) {
    case "formulario":
      await esperarElementoRequerido("#ia-inline-textarea", "formulario principal");
      break;
    case "onboarding":
      await esperarElementoRequerido(".onboarding-banner", "onboarding sin planillas");
      break;
    case "formulario-ia": {
      const textarea = await esperarElementoRequerido(
        "#ia-inline-textarea",
        "entrada de texto IA"
      );
      textarea.value = TEXTO_IA_DEMO;
      textarea.dispatchEvent(new Event("input", { bubbles: true }));
      const btnIa = buscarBotonPorTexto(
        ".extract-panel-actions button",
        "Autocompletar con IA"
      );
      if (!btnIa) {
        throw new Error("No se encontró el botón 'Autocompletar con IA'.");
      }
      btnIa.click();
      await esperarElementoRequerido(
        ".ia-clarify-panel",
        "panel de aclaración de IA"
      );
      break;
    }
    case "listado":
      await seleccionarTabPrincipal("Registros");
      await esperarElementoRequerido(".records-table", "tabla de registros");
      break;
    case "masivo":
      await seleccionarTabPrincipal("Procesos Masivos");
      await esperarElementoRequerido(".masivo-case-card", "casos masivos por revisar");
      break;
    case "masivo-duplicados":
      await seleccionarTabPrincipal("Procesos Masivos");
      await esperarElementoRequerido(".masivo-subtabs", "subpestañas masivas");
      await seleccionarSubTabMasivo("Duplicados");
      await esperarElementoRequerido(".masivo-dup-compare", "comparación de duplicados");
      break;
    case "masivo-falta-info":
      await seleccionarTabPrincipal("Procesos Masivos");
      await esperarElementoRequerido(".masivo-subtabs", "subpestañas masivas");
      await seleccionarSubTabMasivo("Falta información");
      await esperarElementoRequerido(
        ".masivo-case-card.is-missing",
        "casos con falta de información"
      );
      break;
    case "masivo-editar": {
      await seleccionarTabPrincipal("Procesos Masivos");
      await esperarElementoRequerido(".masivo-case-card", "casos masivos");
      const btnEditar = buscarBotonPorTexto(".masivo-case-actions button", "Editar");
      if (!btnEditar) {
        throw new Error("No se encontró el botón 'Editar' en Procesos Masivos.");
      }
      btnEditar.click();
      await esperarElementoRequerido(
        ".masivo-edit-dialog[open]",
        "modal de edición masiva"
      );
      break;
    }
    case "estadisticas":
      await seleccionarTabPrincipal("Estadísticas");
      await esperarElementoRequerido(".stats-kpi-grid", "tablero de estadísticas");
      break;
    case "config-ia": {
      const btnCfg = await esperarElementoRequerido(
        'button[aria-label="Configuración de IA"]',
        "botón de configuración IA"
      );
      btnCfg.click();
      const tabMem = await esperarElementoRequerido(
        "#ia-tab-aprendizaje",
        "pestaña Aprendizaje y memoria"
      );
      tabMem.click();
      await esperarElementoRequerido(
        "#ia-panel-aprendizaje",
        "panel Aprendizaje y memoria"
      );
      break;
    }
    case "portabilidad": {
      const btnPkg = await esperarElementoRequerido(
        'button[aria-label="Exportar o importar datos"]',
        "botón Exportar o importar"
      );
      btnPkg.click();
      await esperarElementoRequerido("dialog[open]", "modal de portabilidad");
      break;
    }
    case "atajos":
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "F1", bubbles: true }));
      await esperarElementoRequerido("dialog[open]", "modal de atajos F1");
      break;
    default:
      break;
  }
}

function instalarBarraDemo(opts) {
  if (document.getElementById("lokus-demo-bar")) return;

  const style = document.createElement("style");
  style.id = "lokus-demo-bar-style";
  style.textContent = `
    #lokus-demo-bar {
      position: fixed;
      right: 12px;
      bottom: 12px;
      z-index: 9999;
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
      max-width: calc(100vw - 24px);
      padding: 6px 8px;
      border-radius: 8px;
      background: var(--bg-elevated);
      border: 1px solid var(--border-strong);
      color: var(--text-primary);
      font: 500 12px/1.2 var(--font-sans);
    }
    #lokus-demo-bar .lokus-demo-pill {
      padding: 2px 6px;
      border-radius: 4px;
      background: var(--accent-soft);
      color: var(--accent-primary);
      font-weight: 700;
      letter-spacing: 0.04em;
      text-transform: uppercase;
      font-size: 10px;
    }
    #lokus-demo-bar select,
    #lokus-demo-bar button {
      background: var(--bg-input);
      color: var(--text-primary);
      border: 1px solid var(--border-strong);
      border-radius: 6px;
      padding: 4px 8px;
      font: inherit;
      cursor: pointer;
    }
    #lokus-demo-bar button:hover,
    #lokus-demo-bar select:hover {
      border-color: var(--accent-primary);
    }
  `;
  document.head.appendChild(style);

  const bar = document.createElement("aside");
  bar.id = "lokus-demo-bar";
  bar.setAttribute("aria-label", "Controles de modo demo offline");

  const badge = document.createElement("span");
  badge.className = "lokus-demo-pill";
  badge.textContent = "DEMO OFFLINE";

  const select = document.createElement("select");
  select.setAttribute("aria-label", "Escenario de demostración");
  for (const page of DEMO_PAGES) {
    const opt = document.createElement("option");
    opt.value = page.id;
    opt.textContent = page.label;
    if (page.id === opts.page) opt.selected = true;
    select.appendChild(opt);
  }
  select.addEventListener("change", () => {
    const url = new URL(window.location.href);
    url.searchParams.set("demo", "1");
    url.searchParams.set("page", select.value);
    url.searchParams.set("theme", opts.theme);
    url.searchParams.delete("empty");
    window.location.assign(url.toString());
  });

  const btnTheme = document.createElement("button");
  btnTheme.type = "button";
  btnTheme.textContent = opts.theme === "dark" ? "Tema claro" : "Tema oscuro";
  btnTheme.addEventListener("click", () => {
    const nextTheme = opts.theme === "dark" ? "light" : "dark";
    const url = new URL(window.location.href);
    url.searchParams.set("demo", "1");
    url.searchParams.set("page", opts.page);
    url.searchParams.set("theme", nextTheme);
    window.location.assign(url.toString());
  });

  const btnReset = document.createElement("button");
  btnReset.type = "button";
  btnReset.textContent = "Reiniciar";
  btnReset.addEventListener("click", () => {
    window.location.reload();
  });

  const btnHide = document.createElement("button");
  btnHide.type = "button";
  btnHide.setAttribute("aria-label", "Ocultar barra demo");
  btnHide.textContent = "Ocultar";
  btnHide.addEventListener("click", () => {
    bar.remove();
  });

  bar.append(badge, select, btnTheme, btnReset, btnHide);
  document.body.appendChild(bar);
}

export function iniciarModoDemo(searchOrParams) {
  const opts = parsearOpcionesDemo(searchOrParams);
  const estado = crearEstadoInicialDemo({
    empty: opts.empty,
    conAclaracion: opts.conAclaracion,
    theme: opts.theme,
  });

  try {
    const memoriaStorage = crearStorageMemoriaDemo({ "color-scheme": opts.theme });
    Object.defineProperty(window, "localStorage", {
      value: memoriaStorage,
      configurable: true,
    });
  } catch (_) {}
  document.documentElement.setAttribute("data-theme", opts.theme);
  delete document.documentElement.dataset.lokusDemoReady;

  const callbacks = new Map();
  let nextCallbackId = 1;
  let seqHechoDemo = estado.hechosSemanticos.length;
  let seqRegistroDemo = 100;
  let seqImportDemo = 0;
  let seqLoteDemo = 1;
  const eventListeners = new Map();

  function emitirEvento(eventName, payload) {
    const setIds = eventListeners.get(eventName);
    if (!setIds) return;
    for (const cbId of setIds) {
      const fn = callbacks.get(cbId);
      if (typeof fn === "function") {
        try {
          fn({ event: eventName, id: cbId, payload });
        } catch (err) {
          console.warn("[Lokus Demo] Error al entregar evento:", eventName, err);
        }
      }
    }
  }

  window.__TAURI_INTERNALS__ = {
    transformCallback(callback) {
      const id = nextCallbackId++;
      callbacks.set(id, callback);
      return id;
    },
    unregisterCallback(id) {
      callbacks.delete(id);
    },
    invoke: async (cmd, args = {}) => {
      switch (cmd) {
        case "plugin:event|listen": {
          const eventName = String(args.event || "");
          const handlerId = Number(args.handler || 0);
          if (eventName && handlerId) {
            if (!eventListeners.has(eventName)) {
              eventListeners.set(eventName, new Set());
            }
            eventListeners.get(eventName).add(handlerId);
          }
          return handlerId;
        }
        case "plugin:event|unlisten": {
          const eventName = String(args.event || "");
          const eventId = Number(args.eventId || args.id || 0);
          if (eventName && eventListeners.has(eventName)) {
            eventListeners.get(eventName).delete(eventId);
          }
          callbacks.delete(eventId);
          return null;
        }
        case "cmd_obtener_config":
          return construirConfigPublicaDemo(estado);
        case "cmd_guardar_config": {
          const cfg = args.config || {};
          if (cfg.provider) estado.provider = cfg.provider;
          if (cfg.openai_model) estado.openaiModel = cfg.openai_model;
          if (cfg.gemini_model) estado.geminiModel = cfg.gemini_model;
          if (cfg.theme) estado.theme = cfg.theme;
          if (typeof cfg.consolidacion_ia_activa === "boolean") {
            estado.consolidacionIaActiva = cfg.consolidacion_ia_activa;
          }
          if (typeof cfg.usar_resumen_consolidado === "boolean") {
            estado.usarResumenConsolidado = cfg.usar_resumen_consolidado;
          }
          return construirConfigPublicaDemo(estado);
        }
        case "cmd_guardar_tema":
          estado.theme = args.tema === "light" ? "light" : "dark";
          return { status: construirConfigPublicaDemo(estado).status };
        case "cmd_listar_archivos":
          return [...estado.archivos];
        case "cmd_listar_carpetas":
          return [...estado.carpetas];
        case "cmd_obtener_orden_carpetas":
          return [...estado.ordenCarpetas];
        case "cmd_guardar_orden_carpetas":
          estado.ordenCarpetas = Array.isArray(args.orden)
            ? [...args.orden]
            : estado.ordenCarpetas;
          return [...estado.ordenCarpetas];
        case "cmd_obtener_colores_carpetas":
          return { ...estado.coloresCarpetas };
        case "cmd_guardar_color_carpeta":
          if (args.ruta) {
            estado.coloresCarpetas[String(args.ruta)] = String(args.color || "azul");
          }
          return { ...estado.coloresCarpetas };
        case "cmd_crear_carpeta": {
          const ruta = String(args.ruta || "").trim();
          if (!ruta) throw "El nombre de la carpeta no puede estar vacío.";
          if (!estado.carpetas.includes(ruta)) {
            estado.carpetas.push(ruta);
            estado.ordenCarpetas.push(ruta);
          }
          estado.coloresCarpetas[ruta] = String(args.color || "azul");
          return ruta;
        }
        case "cmd_renombrar_carpeta": {
          const actual = String(args.actual || "");
          const nueva = String(args.nueva || "").trim();
          const pref = `${actual}/`;
          const renombrarRuta = (r) =>
            r === actual ? nueva : r.startsWith(pref) ? `${nueva}/${r.slice(pref.length)}` : r;

          estado.carpetas = estado.carpetas.map(renombrarRuta);
          estado.ordenCarpetas = estado.ordenCarpetas.map(renombrarRuta);
          estado.archivos = estado.archivos.map((a) =>
            a.startsWith(pref) ? `${nueva}/${a.slice(pref.length)}` : a
          );

          const nuevosRegistros = {};
          for (const [k, v] of Object.entries(estado.registrosPorArchivo)) {
            const nk = k.startsWith(pref) ? `${nueva}/${k.slice(pref.length)}` : k;
            nuevosRegistros[nk] = v;
          }
          estado.registrosPorArchivo = nuevosRegistros;

          const nuevosDefensores = {};
          for (const [k, v] of Object.entries(estado.defensoresPorArchivo)) {
            const nk = k.startsWith(pref) ? `${nueva}/${k.slice(pref.length)}` : k;
            nuevosDefensores[nk] = v;
          }
          estado.defensoresPorArchivo = nuevosDefensores;

          const nuevosColores = {};
          for (const [k, v] of Object.entries(estado.coloresCarpetas)) {
            nuevosColores[renombrarRuta(k)] = v;
          }
          estado.coloresCarpetas = nuevosColores;

          const nuevosRespaldos = {};
          for (const [k, v] of Object.entries(estado.respaldosPorArchivo || {})) {
            const nk = k.startsWith(pref) ? `${nueva}/${k.slice(pref.length)}` : k;
            nuevosRespaldos[nk] = v;
          }
          estado.respaldosPorArchivo = nuevosRespaldos;

          sincronizarLotePorRutas(estado, (dest) =>
            dest.startsWith(pref) ? `${nueva}/${dest.slice(pref.length)}` : dest
          );
          return nueva;
        }
        case "cmd_eliminar_carpeta": {
          const ruta = String(args.ruta || "");
          const pref = `${ruta}/`;
          estado.carpetas = estado.carpetas.filter((c) => c !== ruta && !c.startsWith(pref));
          estado.ordenCarpetas = estado.ordenCarpetas.filter(
            (c) => c !== ruta && !c.startsWith(pref)
          );
          estado.archivos = estado.archivos.filter((a) => !a.startsWith(pref));
          for (const k of Object.keys(estado.registrosPorArchivo)) {
            if (k.startsWith(pref)) delete estado.registrosPorArchivo[k];
          }
          for (const k of Object.keys(estado.defensoresPorArchivo)) {
            if (k.startsWith(pref)) delete estado.defensoresPorArchivo[k];
          }
          for (const k of Object.keys(estado.coloresCarpetas)) {
            if (k === ruta || k.startsWith(pref)) delete estado.coloresCarpetas[k];
          }
          for (const k of Object.keys(estado.respaldosPorArchivo || {})) {
            if (k.startsWith(pref)) delete estado.respaldosPorArchivo[k];
          }
          sincronizarLotePorRutas(estado, (dest) =>
            dest.startsWith(pref) ? null : dest
          );
          return null;
        }
        case "cmd_crear_archivo": {
          const defTrim = String(args.defensor || "").trim();
          if (!defTrim) throw "Debes asignar un Defensor Público para crear la planilla.";
          const base = String(args.nombre || "planilla_demo")
            .trim()
            .replace(/\.xlsx$/i, "");
          const rel = args.carpeta ? `${args.carpeta}/${base}.xlsx` : `${base}.xlsx`;
          if (!estado.archivos.includes(rel)) {
            estado.archivos.unshift(rel);
          }
          estado.defensoresPorArchivo[rel] = defTrim;
          estado.registrosPorArchivo[rel] = estado.registrosPorArchivo[rel] || [];
          return rel;
        }
        case "cmd_renombrar_archivo": {
          const actual = String(args.actual || "");
          const baseLimpia = String(args.nuevoNombre || "")
            .trim()
            .replace(/\.xlsx$/i, "");
          if (!baseLimpia) throw "El nombre del archivo no es válido o está vacío.";
          const carpeta = args.carpetaDestino ?? (actual.includes("/") ? actual.slice(0, actual.lastIndexOf("/")) : "");
          const nuevaRuta = carpeta ? `${carpeta}/${baseLimpia}.xlsx` : `${baseLimpia}.xlsx`;
          estado.archivos = estado.archivos.map((a) => (a === actual ? nuevaRuta : a));
          if (actual !== nuevaRuta) {
            estado.registrosPorArchivo[nuevaRuta] = estado.registrosPorArchivo[actual] || [];
            delete estado.registrosPorArchivo[actual];
            estado.defensoresPorArchivo[nuevaRuta] = estado.defensoresPorArchivo[actual] || "";
            delete estado.defensoresPorArchivo[actual];
            if (estado.respaldosPorArchivo?.[actual]) {
              estado.respaldosPorArchivo[nuevaRuta] = estado.respaldosPorArchivo[actual];
              delete estado.respaldosPorArchivo[actual];
            }
            sincronizarLotePorRutas(estado, (dest) =>
              dest === actual ? nuevaRuta : dest
            );
          }
          return nuevaRuta;
        }
        case "cmd_mover_archivo": {
          const actual = String(args.nombre || "");
          const base = actual.includes("/") ? actual.slice(actual.lastIndexOf("/") + 1) : actual;
          const dest = String(args.carpetaDestino || "").trim();
          const nuevaRuta = dest ? `${dest}/${base}` : base;
          estado.archivos = estado.archivos.map((a) => (a === actual ? nuevaRuta : a));
          if (actual !== nuevaRuta) {
            estado.registrosPorArchivo[nuevaRuta] = estado.registrosPorArchivo[actual] || [];
            delete estado.registrosPorArchivo[actual];
            estado.defensoresPorArchivo[nuevaRuta] = estado.defensoresPorArchivo[actual] || "";
            delete estado.defensoresPorArchivo[actual];
            if (estado.respaldosPorArchivo?.[actual]) {
              estado.respaldosPorArchivo[nuevaRuta] = estado.respaldosPorArchivo[actual];
              delete estado.respaldosPorArchivo[actual];
            }
            sincronizarLotePorRutas(estado, (destRuta) =>
              destRuta === actual ? nuevaRuta : destRuta
            );
          }
          return nuevaRuta;
        }
        case "cmd_eliminar_archivo": {
          const nombre = String(args.nombre || "");
          estado.archivos = estado.archivos.filter((a) => a !== nombre);
          delete estado.registrosPorArchivo[nombre];
          delete estado.defensoresPorArchivo[nombre];
          if (estado.respaldosPorArchivo) {
            delete estado.respaldosPorArchivo[nombre];
          }
          sincronizarLotePorRutas(estado, (dest) =>
            dest === nombre ? null : dest
          );
          return null;
        }
        case "cmd_descargar_archivo":
          return `/tmp/lokus_demo_${String(args.nombre || "planilla.xlsx").split("/").pop()}`;
        case "cmd_leer_archivo": {
          const nombre = String(args.nombre || "");
          const registros = estado.registrosPorArchivo[nombre] || [];
          return {
            registros: registros.map(limpiarRegistroParaUi),
            totales: calcularTotalesRegistros(registros),
            defensor: estado.defensoresPorArchivo[nombre] || "",
          };
        }
        case "cmd_actualizar_defensor_archivo": {
          const target = String(args.nombreArchivo || args.nombre || "");
          const def = String(args.defensor || "").trim();
          if (target) estado.defensoresPorArchivo[target] = def;
          return def;
        }
        case "cmd_guardar_audiencia": {
          const target = String(args.nombreArchivo || estado.archivos[0] || "");
          return agregarRegistroDemoEnPlanilla(
            estado,
            target,
            args.datos,
            `demo-reg-${++seqRegistroDemo}`
          ).totales;
        }
        case "cmd_actualizar_audiencia": {
          const target = String(args.nombreArchivo || estado.archivos[0] || "");
          const regs = estado.registrosPorArchivo[target] || [];
          const fila = Number(args.filaExcel || 0);
          const actualizados = regs.map((r) =>
            r.fila_excel === fila
              ? {
                  ...r,
                  radicado: String(args.datos?.radicado || r.radicado),
                  tipo:
                    args.datos?.tipo === "Otra"
                      ? String(args.datos?.tipo_otra || r.tipo)
                      : String(args.datos?.tipo || r.tipo),
                  fecha: String(args.datos?.fecha || r.fecha),
                  hora: String(args.datos?.hora || ""),
                  juzgado: String(args.datos?.juzgado || ""),
                  realizada: String(args.datos?.realizada || r.realizada),
                  motivo: String(args.datos?.motivo || ""),
                  observaciones: String(args.datos?.observaciones || ""),
                }
              : r
          );
          estado.registrosPorArchivo[target] = actualizados;
          return calcularTotalesRegistros(actualizados);
        }
        case "cmd_eliminar_registro": {
          const target = String(args.nombreArchivo || estado.archivos[0] || "");
          const fila = Number(args.filaExcel || 0);
          const filtrados = (estado.registrosPorArchivo[target] || [])
            .filter((r) => r.fila_excel !== fila)
            .map((r, idx) => ({ ...r, numero: idx + 1, fila_excel: 11 + idx }));
          estado.registrosPorArchivo[target] = filtrados;
          sincronizarFilasCasosEnviados(estado, target);
          return calcularTotalesRegistros(filtrados);
        }
        case "cmd_listar_respaldos": {
          const nombre = String(args.nombreArchivo || "");
          if (!estado.respaldosPorArchivo?.[nombre]) {
            return [];
          }
          return [
            {
              archivo: "respaldo_demo_inicial.xlsx",
              fecha_legible: "15/11/2026 14:20",
              tamano_bytes: 24576,
            },
          ];
        }
        case "cmd_restaurar_respaldo": {
          const nombre = String(args.nombreArchivo || "");
          const respaldo = estado.respaldosPorArchivo?.[nombre];
          if (!respaldo) {
            throw "No hay respaldo disponible para esta planilla en el modo demo.";
          }
          const restaurados = clonarRegistrosDemo(respaldo);
          estado.registrosPorArchivo[nombre] = restaurados;
          sincronizarFilasCasosEnviados(estado, nombre);
          return calcularTotalesRegistros(restaurados);
        }
        case "cmd_obtener_estadisticas":
          return construirEstadisticasDemo(estado, args);
        case "cmd_eliminar_estadistica_archivada":
          return null;
        case "cmd_agregar_defensor": {
          const limpio = String(args.nombre || "").trim();
          if (limpio && !estado.defensores.includes(limpio)) {
            estado.defensores.push(limpio);
          }
          return { defensores: [...estado.defensores] };
        }
        case "cmd_renombrar_defensor": {
          const actual = String(args.actual || "").trim();
          const nuevo = String(args.nuevo || "").trim();
          if (!nuevo) throw "El nuevo nombre del defensor no puede estar vacío.";
          estado.defensores = estado.defensores.map((d) => (d === actual ? nuevo : d));
          return { defensores: [...estado.defensores] };
        }
        case "cmd_eliminar_defensor": {
          const target = String(args.nombre || "").trim().toLowerCase();
          estado.defensores = estado.defensores.filter((d) => d.toLowerCase() !== target);
          return { defensores: [...estado.defensores] };
        }
        case "cmd_agregar_juzgado": {
          const limpio = String(args.nombre || "").trim();
          if (limpio && !estado.juzgados.includes(limpio)) estado.juzgados.push(limpio);
          return { juzgados: [...estado.juzgados] };
        }
        case "cmd_eliminar_juzgado": {
          const target = String(args.nombre || "").trim().toLowerCase();
          estado.juzgados = estado.juzgados.filter((j) => j.toLowerCase() !== target);
          return { juzgados: [...estado.juzgados] };
        }
        case "cmd_agregar_tipo_audiencia": {
          const limpio = String(args.nombre || "").trim();
          if (limpio && !estado.tiposAudiencia.includes(limpio)) {
            estado.tiposAudiencia.push(limpio);
          }
          return { tipos_audiencia: [...estado.tiposAudiencia] };
        }
        case "cmd_eliminar_tipo_audiencia": {
          const target = String(args.nombre || "").trim().toLowerCase();
          estado.tiposAudiencia = estado.tiposAudiencia.filter(
            (t) => t.toLowerCase() !== target
          );
          return { tipos_audiencia: [...estado.tiposAudiencia] };
        }
        case "cmd_autocompletar_ia":
          return extraerAudienciaOfflineDemo(args.texto);
        case "cmd_registrar_resultado_ia": {
          estado.totalAudienciasContabilizadas += 1;
          estado.aciertos += 1;
          return construirResumenAprendizajeDemo(estado, false);
        }
        case "cmd_responder_aclaracion_ia": {
          estado.aclaracionPendiente = null;
          estado.pendientesIa = Math.max(0, estado.pendientesIa - 1);
          estado.hechosSemanticos = [
            {
              id: `demo-hecho-${++seqHechoDemo}`,
              ambito: "*",
              categoria: "general",
              contenido: String(args.nota || "Preferencia confirmada en demo"),
              confianza: 0.95,
              activo: true,
              origen: args.esDatoExterno ? "dato_externo" : "aclaracion_usuario",
              ultima_actualizacion: "2026-11-18T10:00:00-05:00",
            },
            ...estado.hechosSemanticos,
          ];
          return construirResumenAprendizajeDemo(estado, false);
        }
        case "cmd_descartar_aclaracion_ia":
          estado.aclaracionPendiente = null;
          return construirResumenAprendizajeDemo(estado, false);
        case "cmd_resumen_aprendizaje_ia":
          return construirResumenAprendizajeDemo(estado, false);
        case "cmd_diagnostico_aprendizaje_ia":
          estado.ambitoDiagnosticoActual = String(args?.ambito || "*").trim() || "*";
          return crearDiagnosticoDemo(estado);
        case "cmd_consolidar_memoria_ia": {
          estado.consolidacionesTotales += 1;
          estado.presionGlobal = 0.15;
          const ambito = String(args?.ambito || "*").trim() || "*";
          estado.ultimaConsolidacion = {
            id: `demo-cons-${estado.consolidacionesTotales}`,
            fecha: "2026-11-18T11:00:00-05:00",
            ambito,
            nombre_ambito: ambito === "*" ? "General (transversal)" : ambito,
            modelo: `${estado.provider}:${estado.openaiModel}`,
            acciones_reglas: [],
            resumen_actualizado: "Memoria demo consolidada sin conexión externa.",
            sugerencias_build: [],
            telemetria_disparo: {
              ambito,
              presion: estado.presionGlobal,
              umbral_adaptativo: 4.5,
              probabilidad_disparo: 1,
              muestra_rng: 0,
              manual: true,
              razones: ["consolidacion_demo"],
            },
          };
          return crearDiagnosticoDemo(estado);
        }
        case "cmd_gestionar_criterio_ia": {
          const { accion, tipoObjeto, id, textoNuevo, ambitoNuevo } = args;
          if (tipoObjeto === "heuristica") {
            estado.heuristicas = estado.heuristicas.map((h) =>
              h.id === id
                ? {
                    ...h,
                    activo:
                      accion === "reactivar" ? true : accion === "pausar" ? false : !h.activo,
                    estado: accion === "pausar" ? "pausada_usuario" : "activa_usuario",
                  }
                : h
            );
          } else if (tipoObjeto === "hecho") {
            if (accion === "olvidar" || accion === "eliminar") {
              estado.hechosSemanticos = estado.hechosSemanticos.filter((h) => h.id !== id);
            } else if (accion === "editar" && textoNuevo) {
              estado.hechosSemanticos = estado.hechosSemanticos.map((h) =>
                h.id === id ? { ...h, contenido: String(textoNuevo).trim() } : h
              );
            } else if (accion === "mover_ambito" && ambitoNuevo) {
              estado.hechosSemanticos = estado.hechosSemanticos.map((h) =>
                h.id === id ? { ...h, ambito: ambitoNuevo } : h
              );
            }
          } else if (tipoObjeto === "playbook") {
            if (accion === "olvidar" || accion === "eliminar") {
              estado.playbookItems = estado.playbookItems.filter((p) => p.id !== id);
            } else if (accion === "pausar" || accion === "reactivar") {
              estado.playbookItems = estado.playbookItems.map((p) =>
                p.id === id ? { ...p, activo: accion === "reactivar" } : p
              );
            } else if (accion === "mover_ambito" && ambitoNuevo) {
              estado.playbookItems = estado.playbookItems.map((p) =>
                p.id === id ? { ...p, ambito: ambitoNuevo } : p
              );
            } else if (accion === "editar" && textoNuevo) {
              estado.playbookItems = estado.playbookItems.map((p) =>
                p.id === id ? { ...p, texto: String(textoNuevo).trim() } : p
              );
            }
          }
          return crearDiagnosticoDemo(estado);
        }
        case "cmd_agregar_hecho_ia":
          estado.hechosSemanticos = [
            {
              id: `demo-hecho-${++seqHechoDemo}`,
              ambito: args.ambito || "*",
              categoria: args.categoria || "general",
              contenido: String(args.contenido || "").trim(),
              origen: "usuario_directo",
              confianza: 1.0,
              activo: true,
              ultima_actualizacion: "2026-11-18T10:30:00-05:00",
            },
            ...estado.hechosSemanticos,
          ];
          return crearDiagnosticoDemo(estado);
        case "cmd_eliminar_hecho_ia":
          estado.hechosSemanticos = estado.hechosSemanticos.filter(
            (h) => h.id !== args.hechoId
          );
          return crearDiagnosticoDemo(estado);
        case "cmd_eliminar_item_playbook_ia":
          estado.playbookItems = estado.playbookItems.filter(
            (p) => p.id !== args.itemId
          );
          return crearDiagnosticoDemo(estado);
        case "cmd_eliminar_alias_ia":
          estado.aliasValidados = estado.aliasValidados.filter(
            (a) =>
              !(a.campo === args.campo && a.entrada_norm === args.entradaNorm)
          );
          return crearDiagnosticoDemo(estado);
        case "cmd_configurar_completitud_campo_ia":
          estado.completitudCampos = estado.completitudCampos.map((fc) =>
            fc.campo === args.campo ? { ...fc, modo_usuario: args.modo } : fc
          );
          return crearDiagnosticoDemo(estado);
        case "cmd_reiniciar_memoria_ambito": {
          const ambito = String(args?.ambito || "*").trim() || "*";
          if (ambito === "*") {
            estado.hechosSemanticos = [];
            estado.playbookItems = [];
            estado.aliasValidados = [];
            estado.reglasDestacadas = [];
            estado.perfilesSinteticos = [];
            estado.ultimaConsolidacion = null;
            estado.aciertos = 0;
            estado.totalCorrecciones = 0;
            estado.totalReglas = 0;
            estado.presionGlobal = 0;
            estado.consolidacionesTotales = 0;
            estado.heuristicas = estado.heuristicas.map((h) => ({
              ...h,
              activo: true,
              estado: "predeterminada",
            }));
          } else {
            estado.hechosSemanticos = estado.hechosSemanticos.filter(
              (h) => h.ambito !== ambito
            );
            estado.playbookItems = estado.playbookItems.filter(
              (p) => p.ambito !== ambito
            );
            estado.perfilesSinteticos = estado.perfilesSinteticos.filter(
              (p) => p.ambito !== ambito
            );
            estado.aliasValidados = estado.aliasValidados.filter(
              (a) => a.defensor_alcance !== ambito
            );
            estado.reglasDestacadas = estado.reglasDestacadas.filter(
              (r) => r.defensor_alcance !== ambito
            );
          }
          return crearDiagnosticoDemo(estado);
        }
        case "cmd_exportar_aprendizaje_ia":
          estado.pendientesExportar = 0;
          return "/tmp/lokus_demo_ia.lokus.json";
        case "cmd_exportar_paquete":
          return "/tmp/lokus_demo_respaldo.lokus";
        case "cmd_inspeccionar_importacion":
          return {
            tipo_paquete: "completo",
            exportado: "2026-11-15T12:00:00-05:00",
            version_app: "7.1.0",
            total_carpetas: 2,
            total_planillas: 2,
            planillas_nuevas: 1,
            planillas_conflicto_id: 0,
            planillas_conflicto_ruta: 0,
            total_resumenes: 0,
            resumenes_nuevos: 0,
            resumenes_ya_en_disco: 0,
            resumenes_ya_archivados: 0,
            trae_configuracion: true,
            defensores_en_paquete: 2,
            juzgados_en_paquete: 3,
            tipos_en_paquete: 0,
            trae_aprendizaje_ia: true,
            ia_reglas_en_paquete: 4,
            ia_reglas_nuevas: 1,
            ia_reglas_actualizables: 1,
            ia_correcciones_en_paquete: 3,
            ia_correcciones_nuevas: 1,
            ia_alias_en_paquete: 2,
            ia_alias_nuevos: 0,
            ia_perfiles_en_paquete: 1,
            ia_perfiles_actualizables: 0,
            ia_ya_sincronizada: false,
          };
        case "cmd_importar_paquete": {
          seqImportDemo += 1;
          let carpetasCreadas = 0;
          for (const carpeta of ["2026", "2026/Noviembre"]) {
            if (!estado.carpetas.includes(carpeta)) {
              estado.carpetas.push(carpeta);
              estado.ordenCarpetas.push(carpeta);
              estado.coloresCarpetas[carpeta] = carpeta === "2026" ? "azul" : "amber";
              carpetasCreadas += 1;
            }
          }
          const rutaImportada = `2026/Noviembre/importada_demo_${seqImportDemo}.xlsx`;
          if (!estado.archivos.includes(rutaImportada)) {
            estado.archivos.unshift(rutaImportada);
          }
          const defensorImport = estado.defensores[0] || "Dra. Elena Vargas";
          estado.defensoresPorArchivo[rutaImportada] = defensorImport;
          const regsImport = [
            {
              _demo_id: `demo-reg-${++seqRegistroDemo}`,
              numero: 1,
              fila_excel: 11,
              radicado: "PAQUETE DEMO IMPORTADO - 110016000000202600901",
              tipo: "Audiencia de acusación",
              fecha: "19/11/2026",
              hora: "10:30",
              juzgado: "Juzgado 2 Penal Municipal Demo",
              realizada: "SI",
              motivo: "",
              observaciones: "Registro sintético incorporado desde paquete demo.",
            },
          ];
          estado.registrosPorArchivo[rutaImportada] = regsImport;
          estado.respaldosPorArchivo[rutaImportada] = clonarRegistrosDemo(regsImport);
          return {
            tipo_paquete: "completo",
            carpetas_creadas: carpetasCreadas,
            planillas_importadas: 1,
            planillas_reemplazadas: 0,
            planillas_omitidas: 0,
            resumenes_importados: 0,
            resumenes_reemplazados: 0,
            resumenes_omitidos: 0,
            config_fusionada: true,
            ia_fusionada: true,
            ia_reglas_nuevas: 1,
            ia_reglas_actualizadas: 1,
            ia_correcciones_nuevas: 1,
            ia_ejemplos_nuevos: 0,
            ia_alias_nuevos: 0,
            ia_perfiles_actualizados: 0,
            ia_consolidaciones_nuevas: 0,
          };
        }
        case "cmd_obtener_estado_drive":
          return construirEstadoDriveDemo(estado);
        case "cmd_guardar_config_drive":
          if (typeof args.autoSync === "boolean") estado.driveAutoSync = args.autoSync;
          return construirEstadoDriveDemo(estado);
        case "cmd_conectar_drive_desktop":
          estado.driveConectado = true;
          estado.driveEmail = "demo@example.invalid";
          estado.driveNombre = "Elena Vargas (Demo)";
          estado.driveUltimaSync = "2026-11-18T11:15:00-05:00";
          return construirEstadoDriveDemo(estado);
        case "cmd_desconectar_drive":
          estado.driveConectado = false;
          estado.driveEmail = "";
          estado.driveNombre = "";
          estado.driveUltimaSync = "";
          return construirEstadoDriveDemo(estado);
        case "cmd_sincronizar_drive":
          estado.driveUltimaSync = "2026-11-18T11:20:00-05:00";
          return {
            sincronizado_en: estado.driveUltimaSync,
            planillas_subidas: 1,
            planillas_descargadas: 0,
            conflictos_respaldados: 0,
            carpetas_creadas: 0,
            resumenes_fusionados: 0,
            ia_subida: true,
            ia_cambios_fusionados: 1,
            uso_subido: true,
            uso_instancias_fusionadas: 1,
            config_fusionada: false,
            sin_cambios: false,
            resumen_mensaje: "Simulación Drive al día (sin red externa).",
          };
        case "cmd_sincronizar_drive_al_cerrar":
          return true;
        case "cmd_obtener_capacidad_planilla": {
          const destino = String(
            args.nombreArchivo ||
              args.archivoDestino ||
              estado.loteMasivo?.archivo_destino ||
              estado.archivos[0] ||
              ""
          );
          const actuales = (estado.registrosPorArchivo[destino] || []).length;
          return {
            registros_actuales: actuales,
            capacidad_maxima: 100,
            disponibles: Math.max(0, 100 - actuales),
          };
        }
        case "cmd_obtener_lote_masivo_activo":
          return estado.loteMasivo;
        case "cmd_preparar_lote_masivo": {
          const destino = String(args.archivoDestino || estado.archivos[0] || "");
          if (!destino || !estado.archivos.includes(destino)) {
            throw "La planilla de destino seleccionada no existe.";
          }
          emitirEvento("masivo://preparacion", {
            mensaje: "Simulando organización previa de audiencias...",
            bloque_actual: 1,
            total_bloques: 1,
          });
          const nuevoLote = crearLoteMasivoDemo(destino, {
            incluirEnviado: false,
            defensor:
              estado.defensoresPorArchivo[destino] ||
              estado.defensores[0] ||
              "Dra. Elena Vargas",
            loteId: `lote-demo-${++seqLoteDemo}`,
            fuenteNombre: args.archivoNombre || "Texto pegado (Demo)",
          });
          estado.loteMasivo = {
            ...nuevoLote,
            procesados: 0,
          };
          return estado.loteMasivo;
        }
        case "cmd_procesar_lote_masivo": {
          if (!estado.loteMasivo) return null;
          estado.loteMasivo = {
            ...estado.loteMasivo,
            procesados: estado.loteMasivo.total_casos,
          };
          emitirEvento("masivo://progreso", {
            lote_id: estado.loteMasivo.id,
            procesados: estado.loteMasivo.procesados,
            total: estado.loteMasivo.total_casos,
          });
          return estado.loteMasivo;
        }
        case "cmd_guardar_edicion_caso_masivo": {
          if (!estado.loteMasivo) throw "No hay lote masivo activo.";
          const datos = args.datosFinales || {};
          const radOk = Boolean(String(datos.radicado || "").trim());
          const realVal = String(datos.realizada || "SI").trim().toUpperCase();
          const motOk = realVal !== "NO" || Boolean(String(datos.motivo || "").trim());
          const listo = radOk && (realVal === "SI" || realVal === "NO") && motOk;
          estado.loteMasivo = {
            ...estado.loteMasivo,
            casos: estado.loteMasivo.casos.map((c) => {
              if (c.id !== args.casoId) return c;
              return {
                ...c,
                prediccion_original: c.prediccion_original || c.prediccion || null,
                prediccion: { ...datos },
                comentario_usuario: String(args.comentarioUsuario || "").trim(),
                estado: listo ? "por_revisar" : "falta_info",
                posible_falta_info: !listo,
                pregunta_falta_info: listo ? "" : c.pregunta_falta_info || "",
                campos_dudosos: listo ? [] : c.campos_dudosos || [],
              };
            }),
          };
          return estado.loteMasivo;
        }
        case "cmd_enviar_caso_masivo": {
          if (!estado.loteMasivo) throw "No hay lote masivo activo.";
          const casoObj = estado.loteMasivo.casos.find((c) => c.id === args.casoId);
          const target =
            casoObj?.archivo_destino ||
            estado.loteMasivo.archivo_destino ||
            estado.archivos[0];
          if (!target || !estado.archivos.includes(target)) {
            throw "La planilla de destino ya no existe.";
          }
          const { registro, totales } = agregarRegistroDemoEnPlanilla(
            estado,
            target,
            args.datosFinales,
            `demo-reg-${++seqRegistroDemo}`
          );
          estado.loteMasivo = {
            ...estado.loteMasivo,
            ediciones_desde_ultima_reevaluacion:
              estado.loteMasivo.ediciones_desde_ultima_reevaluacion +
              (String(args.comentarioUsuario || "").trim() ? 1 : 0),
            casos: estado.loteMasivo.casos.map((c) =>
              c.id === args.casoId
                ? {
                    ...c,
                    estado: "enviado",
                    fila_excel: registro.fila_excel,
                    huella_excel: registro._demo_id,
                    prediccion: args.datosFinales,
                    comentario_usuario: args.comentarioUsuario || c.comentario_usuario || "",
                  }
                : c
            ),
          };
          return {
            lote: estado.loteMasivo,
            totales,
            capacidad: {
              registros_actuales: totales.num_registros,
              capacidad_maxima: 100,
              disponibles: Math.max(0, 100 - totales.num_registros),
            },
          };
        }
        case "cmd_rechazar_caso_masivo": {
          if (!estado.loteMasivo) return null;
          const rechazado = estado.loteMasivo.casos.find((c) => c.id === args.casoId);
          const numRechazado = rechazado ? Number(rechazado.indice) + 1 : -1;
          estado.loteMasivo = {
            ...estado.loteMasivo,
            ediciones_desde_ultima_reevaluacion:
              estado.loteMasivo.ediciones_desde_ultima_reevaluacion + 1,
            casos: estado.loteMasivo.casos.map((c) => {
              if (c.id === args.casoId) return { ...c, estado: "descartado" };
              if (
                c.posible_duplicado &&
                Number(c.posible_duplicado.fila_excel || 0) === 0 &&
                Number(c.posible_duplicado.numero || 0) === numRechazado
              ) {
                return { ...c, posible_duplicado: null };
              }
              return c;
            }),
          };
          return estado.loteMasivo;
        }
        case "cmd_confirmar_duplicado_masivo": {
          if (!estado.loteMasivo) return null;
          const confirmado = estado.loteMasivo.casos.find((c) => c.id === args.casoId);
          const numConf = confirmado ? Number(confirmado.indice) + 1 : -1;
          estado.loteMasivo = {
            ...estado.loteMasivo,
            casos: estado.loteMasivo.casos.map((c) => {
              if (c.id === args.casoId) {
                return {
                  ...c,
                  estado: "descartado_duplicado",
                  comentario_usuario:
                    args.comentarioUsuario || c.comentario_usuario || "",
                };
              }
              if (
                c.posible_duplicado &&
                Number(c.posible_duplicado.fila_excel || 0) === 0 &&
                Number(c.posible_duplicado.numero || 0) === numConf
              ) {
                return { ...c, posible_duplicado: null };
              }
              return c;
            }),
          };
          return estado.loteMasivo;
        }
        case "cmd_descartar_no_audiencia_masivo": {
          if (!estado.loteMasivo) return null;
          const desc = estado.loteMasivo.casos.find((c) => c.id === args.casoId);
          const numDesc = desc ? Number(desc.indice) + 1 : -1;
          estado.loteMasivo = {
            ...estado.loteMasivo,
            casos: estado.loteMasivo.casos.map((c) => {
              if (c.id === args.casoId) {
                return {
                  ...c,
                  estado: "descartado_no_audiencia",
                  comentario_usuario:
                    args.comentarioUsuario || c.comentario_usuario || "",
                };
              }
              if (
                c.posible_duplicado &&
                Number(c.posible_duplicado.fila_excel || 0) === 0 &&
                Number(c.posible_duplicado.numero || 0) === numDesc
              ) {
                return { ...c, posible_duplicado: null };
              }
              return c;
            }),
          };
          return estado.loteMasivo;
        }
        case "cmd_reevaluar_pendientes_masivo":
          if (!estado.loteMasivo) return null;
          estado.loteMasivo = {
            ...estado.loteMasivo,
            ediciones_desde_ultima_reevaluacion: 0,
          };
          return estado.loteMasivo;
        case "cmd_editar_recien_enviado_masivo": {
          if (!estado.loteMasivo) throw "No hay lote activo.";
          const casoPrev = estado.loteMasivo.casos.find((c) => c.id === args.casoId);
          const target =
            casoPrev?.archivo_destino ||
            estado.loteMasivo.archivo_destino ||
            estado.archivos[0];
          if (!target || !estado.archivos.includes(target)) {
            throw "La planilla de destino ya no existe.";
          }
          const regs = estado.registrosPorArchivo[target] || [];
          const idxReg = casoPrev?.huella_excel
            ? regs.findIndex((r) => r._demo_id === casoPrev.huella_excel)
            : -1;
          if (idxReg < 0) {
            throw "El registro enviado ya no existe en la planilla.";
          }
          estado.registrosPorArchivo[target] = regs.map((r, idx) =>
            idx === idxReg
              ? {
                  ...r,
                  radicado: String(args.datosFinales?.radicado || r.radicado),
                  tipo:
                    args.datosFinales?.tipo === "Otra"
                      ? String(args.datosFinales?.tipo_otra || r.tipo)
                      : String(args.datosFinales?.tipo || r.tipo),
                  fecha: String(args.datosFinales?.fecha || r.fecha),
                  hora: String(args.datosFinales?.hora || ""),
                  juzgado: String(args.datosFinales?.juzgado || ""),
                  realizada: String(args.datosFinales?.realizada || r.realizada),
                  motivo: String(args.datosFinales?.motivo || ""),
                  observaciones: String(args.datosFinales?.observaciones || ""),
                }
              : r
          );
          estado.loteMasivo = {
            ...estado.loteMasivo,
            casos: estado.loteMasivo.casos.map((c) =>
              c.id === args.casoId
                ? {
                    ...c,
                    prediccion: args.datosFinales,
                    comentario_usuario:
                      args.comentarioUsuario || c.comentario_usuario || "",
                  }
                : c
            ),
          };
          const totales = calcularTotalesRegistros(
            estado.registrosPorArchivo[target] || []
          );
          return {
            lote: estado.loteMasivo,
            totales,
            capacidad: {
              registros_actuales: totales.num_registros,
              capacidad_maxima: 100,
              disponibles: Math.max(0, 100 - totales.num_registros),
            },
          };
        }
        case "cmd_deshacer_envio_masivo": {
          if (!estado.loteMasivo) throw "No hay lote activo.";
          const casoDeshecho = estado.loteMasivo.casos.find((c) => c.id === args.casoId);
          const target =
            casoDeshecho?.archivo_destino ||
            estado.loteMasivo.archivo_destino ||
            estado.archivos[0];
          if (!target || !estado.archivos.includes(target)) {
            throw "La planilla de destino ya no existe.";
          }
          const regs = estado.registrosPorArchivo[target] || [];
          const existeRegistro = casoDeshecho?.huella_excel
            ? regs.some((r) => r._demo_id === casoDeshecho.huella_excel)
            : false;
          if (!existeRegistro) {
            throw "El registro enviado ya no existe en la planilla.";
          }
          estado.registrosPorArchivo[target] = regs
            .filter((r) => r._demo_id !== casoDeshecho.huella_excel)
            .map((r, idx) => ({ ...r, numero: idx + 1, fila_excel: 11 + idx }));
          estado.loteMasivo = {
            ...estado.loteMasivo,
            casos: estado.loteMasivo.casos.map((c) => {
              if (c.id === args.casoId) {
                const { fila_excel: _f, huella_excel: _h, ...resto } = c;
                return { ...resto, estado: "por_revisar" };
              }
              return c;
            }),
          };
          sincronizarFilasCasosEnviados(estado, target);
          const totales = calcularTotalesRegistros(
            estado.registrosPorArchivo[target] || []
          );
          return {
            lote: estado.loteMasivo,
            totales,
            capacidad: {
              registros_actuales: totales.num_registros,
              capacidad_maxima: 100,
              disponibles: Math.max(0, 100 - totales.num_registros),
            },
          };
        }
        case "cmd_limpiar_lote_masivo":
          estado.loteMasivo = null;
          return null;
        default:
          console.warn("[Lokus Demo] Comando sin simulador específico:", cmd);
          return null;
      }
    },
  };

  return {
    opts,
    async despuesDeMontar() {
      await aplicarEscenarioDemo(opts.page, opts);
      if (opts.bar) {
        instalarBarraDemo(opts);
      }
      await new Promise((resolve) =>
        requestAnimationFrame(() => requestAnimationFrame(resolve))
      );
      document.documentElement.dataset.lokusDemoReady = opts.page;
    },
  };
}
