import { test, expect } from "@playwright/test";

function mockTauriInit(opts = {}) {
  const configured = Boolean(opts?.configured);
  const sinDefensorInicial = Boolean(opts?.sinDefensor);
  const sinArchivosInicial = Boolean(opts?.sinArchivos);
  const carpetasIniciales = sinArchivosInicial
    ? []
    : [
        "2026",
        "2026/Enero",
        ...(Array.isArray(opts?.extraCarpetas) ? opts.extraCarpetas : []),
      ];
  let carpetas = [...carpetasIniciales];
  let ordenCarpetas = [...carpetasIniciales];
  const extraArchivos = Array.isArray(opts?.extraArchivos) ? opts.extraArchivos : [];
  let archivos = sinArchivosInicial
    ? []
    : ["2026/Enero/audiencias_enero.xlsx", ...extraArchivos];
  const defensoresPorArchivo = sinArchivosInicial
    ? {}
    : {
        "2026/Enero/audiencias_enero.xlsx": sinDefensorInicial ? "" : "Dra. Laura Gómez",
      };
  if (!sinArchivosInicial) {
    for (const extra of extraArchivos) {
      defensoresPorArchivo[extra] = opts?.defensoresPorArchivo?.[extra] ?? "Dra. Laura Gómez";
    }
  }
  const colores = { "2026": "azul", "2026/Enero": "verde" };
  let defensores = [
    "Dra. Laura Gómez",
    "Dr. Carlos Mendoza",
    ...(Array.isArray(opts?.extraDefensores) ? opts.extraDefensores : []),
  ];
  let providerActual = "openai";
  let openaiModelActual = "gpt-5-mini";
  let geminiModelActual = "gemini-2.5-flash";
  let temaActual = "dark";
  let consolidacionIaActiva = opts?.consolidacion_ia_activa ?? true;
  let usarResumenConsolidado = opts?.usar_resumen_consolidado ?? true;
  let juzgadosUsuario = [];
  let tiposUsuario = [];

  let aciertos = 12;
  let totalCorrecciones = 2;
  let totalReglas = 3;
  let pendientesExportar = 3;
  let pendientesIa = 1;
  let pendientesUso = 2;
  let totalAudienciasContabilizadas = 5;
  let aclaracionPendiente = null;
  let seqCorr = 0;
  let consolidacionesTotales = 0;
  let presionGlobal = 1.45;
  let ultimaConsolidacion = null;
  let perfilesSinteticos = Array.isArray(opts?.perfilesIniciales)
    ? [...opts.perfilesIniciales]
    : [];
  let playbookItems = Array.isArray(opts?.playbookInicial)
    ? [...opts.playbookInicial]
    : [
        {
          id: "pb-1",
          seccion: "siglas_y_despachos",
          ambito: "laura gomez",
          texto: "J1PM en Valledupar equivale a Juzgado 1 Penal Municipal con Función de Control de Garantías",
          util: 4,
          danino: 0,
          activo: true,
          creado: "2026-11-24T10:00:00-05:00",
          ultima_actualizacion: "2026-11-24T10:00:00-05:00",
        },
      ];
  let hechosSemanticos = Array.isArray(opts?.hechosIniciales)
    ? [...opts.hechosIniciales]
    : [
        {
          id: "hecho-1",
          ambito: "laura gomez",
          categoria: "observaciones",
          clave: "obs-no-fecha",
          contenido: "En observaciones resumir causa principal sin repetir fecha futura si ya se indicó.",
          confianza: 0.91,
          activo: true,
          origen: "aclaracion_usuario",
          ultima_actualizacion: "2026-11-24T10:00:00-05:00",
        },
      ];
  let ambitoDiagnosticoActual = "*";
  let heuristicasMock = [
    {
      id: "inyectar_reprogramacion",
      ambito: "*",
      categoria: "observaciones",
      texto: "Añadir 'Reprogramada para: ...' automáticamente en observaciones",
      activo: true,
      estado: "predeterminada",
      confianza: 0.8,
    },
    {
      id: "mantener_cto",
      ambito: "*",
      categoria: "juzgado",
      texto: "Conservar la sigla 'CTO' / 'Cto' sin expandirla automáticamente",
      activo: true,
      estado: "predeterminada",
      confianza: 0.9,
    },
  ];
  let completitudMock = [
    { campo: "radicado", tasa_presencia: 0.96, muestras: 14, modo_usuario: "auto" },
    { campo: "juzgado", tasa_presencia: 0.88, muestras: 14, modo_usuario: "auto" },
    { campo: "hora", tasa_presencia: 0.72, muestras: 14, modo_usuario: "auto" },
  ];
  let aliasValidadosMock = [
    {
      campo: "juzgado",
      entrada_norm: "j3m valledupar",
      canonico: "Juzgado 3 Penal Municipal de Valledupar",
      defensor_alcance: "laura gomez",
      aciertos: 4,
    },
  ];
  let loteMasivoMock = null;
  let registrosSheetCount = 1;
  let driveConectado = Boolean(opts?.driveConectadoInicial);
  let driveEmail = opts?.driveEmailInicial || "";
  let driveNombre = opts?.driveNombreInicial || "";
  let driveFotoUrl = opts?.driveFotoUrlInicial || "";
  let driveAutoSync = opts?.driveAutoSyncInicial ?? true;
  let driveClientIdCustom = opts?.driveClientIdInicial || "";
  let driveUltimaSync = driveConectado ? "2026-11-24T10:00:00-05:00" : "";

  function normalizarCmp(v) {
    return String(v || "")
      .normalize("NFD")
      .replace(/[\u0300-\u036f]/g, "")
      .replace(/\s+/g, " ")
      .trim()
      .toLowerCase();
  }

  function normalizarClaveDef(v) {
    return normalizarCmp(v).replace(/^(?:defensora?\s+public[ao]|doctor[a]?|dra?|abg|lic)\.?\s+/i, "");
  }

  function construirResumen(huboCorreccion = false) {
    return {
      aciertos,
      total_correcciones: totalCorrecciones,
      total_reglas: totalReglas,
      pendientes_exportar: pendientesExportar,
      pendientes_ia: pendientesIa,
      pendientes_uso: pendientesUso,
      total_audiencias_contabilizadas: totalAudienciasContabilizadas,
      puede_exportar: true,
      hubo_correccion: huboCorreccion,
      aclaracion_pendiente: aclaracionPendiente,
    };
  }

  function construirDiagnostico() {
    return {
      aciertos_totales: aciertos,
      correcciones_totales: totalCorrecciones,
      ejemplos_positivos_totales: 10,
      llamadas_induccion_llm_total: 1,
      clusters_pendientes: 1,
      clusters_listos: 0,
      perfiles_defensores: 2,
      conexiones_grafo: 14,
      drift_campos_activos: [],
      enfriamiento_aclaracion: 0,
      reglas_por_estado: { activa: 2, prueba: 1 },
      metricas_por_campo: [
        {
          campo: "realizada",
          evaluaciones: 14,
          aciertos: 13,
          correcciones: 1,
          precision_ewma: 0.93,
          confianza_q10: 0.72,
          drift_activo: false,
        },
        {
          campo: "motivo",
          evaluaciones: 14,
          aciertos: 12,
          correcciones: 2,
          precision_ewma: 0.86,
          confianza_q10: 0.61,
          drift_activo: false,
        },
        {
          campo: "hora",
          evaluaciones: 0,
          aciertos: 0,
          correcciones: 0,
          precision_ewma: 0.5,
          confianza_q10: 0.24,
          drift_activo: false,
        },
      ],
      metricas_por_modelo: [
        {
          clave: `${providerActual}:${providerActual === "gemini" ? geminiModelActual : openaiModelActual}`,
          evaluaciones: 14,
          aciertos: 12,
          correcciones: 2,
          precision_media: 0.86,
        },
      ],
      preferencias_estilo: {
        incluir_causas_secundarias_prob: 0.75,
        incluir_reprogramacion_prob: 0.8,
        se_fija_aplazamiento_prob: 0.5,
        instalada_reprogramada_si_prob: 0.4,
      },
      alias_validados: aliasValidadosMock.filter(
        (a) => ambitoDiagnosticoActual === "*" || a.defensor_alcance === ambitoDiagnosticoActual
      ),
      reglas_destacadas: [
        {
          id: "base-1",
          estado: "activa",
          campo_objetivo: "juzgado",
          origen: "base_invariante",
          defensor_alcance: "*",
          regla: "Conservar abreviaciones CTO, MPAL y PCTO tal como aparecen",
          impresiones: 6,
          aciertos_directos: 6,
          fallos_directos: 0,
          confianza_q10: 0.81,
        },
      ],
      consolidaciones_totales: consolidacionesTotales,
      presion_consolidacion_global: presionGlobal,
      presiones_por_defensor: [
        {
          clave: "*",
          nombre: "General (transversal)",
          presion: presionGlobal,
          correcciones_sin_consolidar: 2,
          notas_sin_consolidar: 0,
          extracciones_desde_ultima: 8,
          ultima_consolidacion: ultimaConsolidacion?.fecha || "",
        },
        {
          clave: "laura gomez",
          nombre: "Dra. Laura Gómez",
          presion: 2.1,
          correcciones_sin_consolidar: 2,
          notas_sin_consolidar: 1,
          extracciones_desde_ultima: 6,
          ultima_consolidacion: "",
        },
      ],
      ultima_consolidacion: ultimaConsolidacion,
      perfiles_sinteticos: perfilesSinteticos,
      playbook_items: playbookItems,
      hechos_semanticos: hechosSemanticos,
      telemetria_eficiencia: {
        extracciones_con_telemetria: 10,
        autoverificaciones_disparadas: 2,
        autoverificaciones_con_cambio: 1,
        tokens_entrada_total: 12000,
        tokens_cacheados_total: 7200,
      },
      tasa_respuesta_aclaraciones: 0.8,
      ambito_activo: ambitoDiagnosticoActual,
      criterios_dinamicos: [
        ...hechosSemanticos
          .filter((h) => h.activo !== false && (ambitoDiagnosticoActual === "*" || h.ambito === "*" || h.ambito === ambitoDiagnosticoActual))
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
        ...playbookItems
          .filter((it) => it.activo !== false && (ambitoDiagnosticoActual === "*" || it.ambito === "*" || it.ambito === ambitoDiagnosticoActual))
          .map((it) => ({
            id: it.id,
            tipo_objeto: "playbook",
            ambito: it.ambito || "*",
            categoria: it.seccion || "general",
            texto: it.texto,
            origen: "playbook",
            activo: true,
            estado: "activo",
            confianza: 0.85,
            puede_editar: true,
            puede_pausar: true,
            puede_invertir: false,
            puede_olvidar: true,
            puede_mover: true,
          })),
        ...heuristicasMock.map((h) => ({
          ...h,
          tipo_objeto: "heuristica",
          ambito: ambitoDiagnosticoActual,
          origen: "heuristica_adaptativa",
          puede_editar: false,
          puede_pausar: true,
          puede_invertir: true,
          puede_olvidar: false,
          puede_mover: false,
        })),
      ],
      completitud_campos: completitudMock,
      defensores_resumen: [
        {
          clave: "laura gomez",
          nombre: "Dra. Laura Gómez",
          aciertos: 10,
          correcciones: 2,
          tasa_acierto: 0.833,
          por_campo: [],
        },
        {
          clave: "carlos mendoza",
          nombre: "Dr. Carlos Mendoza",
          aciertos: 2,
          correcciones: 0,
          tasa_acierto: 1.0,
          por_campo: [],
        },
      ],
    };
  }

  function construirStatus() {
    return {
      configured,
      provider: providerActual,
      model: providerActual === "gemini" ? geminiModelActual : openaiModelActual,
      has_openai_key: configured,
      has_gemini_key: false,
      masked_openai_key: configured ? "sk-***1234" : "",
      masked_gemini_key: "",
    };
  }

  window.__LOKUS_TEST_CALLS__ = {
    crearArchivo: [],
    moverArchivo: [],
    renombrarArchivo: [],
    guardarOrdenCarpetas: [],
    renombrarCarpeta: [],
    autocompletarIa: [],
    registrarResultadoIa: [],
    actualizarDefensor: [],
    renombrarDefensor: [],
    eliminarDefensor: [],
    guardarConfig: [],
    responderAclaracionIa: [],
    descartarAclaracionIa: [],
    consolidarMemoriaIa: [],
    exportarPaquete: [],
    importarPaquete: [],
    agregarHechoIa: [],
    eliminarHechoIa: [],
    eliminarItemPlaybookIa: [],
    diagnosticoIa: [],
    gestionarCriterioIa: [],
    eliminarAliasIa: [],
    configurarCompletitudCampoIa: [],
    reiniciarMemoriaAmbito: [],
    masivoPreparar: [],
    masivoGuardarEdicion: [],
    masivoEnviar: [],
    masivoRechazar: [],
    masivoConfirmarDuplicado: [],
    masivoNoAudiencia: [],
    masivoEditarEnviado: [],
    masivoDeshacer: [],
    masivoReevaluar: [],
    drive: [],
    abrirTiendaLinux: 0,
    abrirUrlActualizacion: [],
    descargarApkActualizacion: [],
  };

  window.__TAURI_INTERNALS__ = {
    invoke: async (cmd, args = {}) => {
      switch (cmd) {
        case "cmd_crear_archivo": {
          window.__LOKUS_TEST_CALLS__.crearArchivo.push(args);
          const defTrim = (args.defensor || "").trim();
          if (!defTrim) {
            throw "Debes asignar un Defensor Público para crear la planilla.";
          }
          const nombreBase = (args.nombre || "").trim().replace(/\.xlsx$/i, "");
          const rel = args.carpeta ? `${args.carpeta}/${nombreBase}.xlsx` : `${nombreBase}.xlsx`;
          if (!archivos.includes(rel)) {
            archivos = [...archivos, rel];
          }
          defensoresPorArchivo[rel] = defTrim;
          return rel;
        }
        case "cmd_agregar_defensor": {
          const limpio = (args.nombre || "").trim();
          if (limpio && !defensores.some((d) => d.toLowerCase() === limpio.toLowerCase())) {
            defensores = [...defensores, limpio];
          }
          return { defensores };
        }
        case "cmd_renombrar_defensor": {
          window.__LOKUS_TEST_CALLS__.renombrarDefensor.push(args);
          const actual = (args.actual || "").trim();
          const nuevo = (args.nuevo || "").trim().replace(/\s+/g, " ");
          if (!nuevo) {
            throw "El nuevo nombre del defensor no puede estar vacío.";
          }
          const idx = defensores.findIndex((d) => d.toLowerCase() === actual.toLowerCase());
          const nuevaClave = normalizarClaveDef(nuevo);
          const colision = defensores.some(
            (d, i) => i !== idx && (d.toLowerCase() === nuevo.toLowerCase() || normalizarClaveDef(d) === nuevaClave)
          );
          if (colision) {
            throw `Ya existe otro defensor llamado '${nuevo}'.`;
          }
          if (idx >= 0) {
            defensores = defensores.map((d, i) => (i === idx ? nuevo : d));
          } else {
            defensores = [...defensores, nuevo];
          }
          return { defensores };
        }
        case "cmd_eliminar_defensor": {
          window.__LOKUS_TEST_CALLS__.eliminarDefensor.push(args);
          const targetLower = (args.nombre || "").trim().toLowerCase();
          const targetClave = normalizarClaveDef(args.nombre || "");
          defensores = defensores.filter(
            (d) => d.toLowerCase() !== targetLower && normalizarClaveDef(d) !== targetClave
          );
          return { defensores };
        }
        case "cmd_actualizar_defensor_archivo": {
          window.__LOKUS_TEST_CALLS__.actualizarDefensor.push(args);
          const limpio = (args.defensor || "").trim();
          const target = args.nombreArchivo || args.nombre;
          if (target) {
            defensoresPorArchivo[target] = limpio;
          }
          return limpio;
        }
        case "cmd_obtener_config":
          return {
            provider: providerActual,
            openai_model: openaiModelActual,
            gemini_model: geminiModelActual,
            theme: temaActual,
            defensores,
            juzgados: juzgadosUsuario,
            tipos_audiencia: tiposUsuario,
            consolidacion_ia_activa: consolidacionIaActiva,
            usar_resumen_consolidado: usarResumenConsolidado,
            status: construirStatus(),
          };
        case "cmd_guardar_config": {
          window.__LOKUS_TEST_CALLS__.guardarConfig.push(args);
          const cfg = args.config || {};
          if (cfg.provider) providerActual = cfg.provider;
          if (cfg.openai_model) openaiModelActual = cfg.openai_model;
          if (cfg.gemini_model) geminiModelActual = cfg.gemini_model;
          if (cfg.theme) temaActual = cfg.theme;
          if (typeof cfg.consolidacion_ia_activa === "boolean") {
            consolidacionIaActiva = cfg.consolidacion_ia_activa;
          }
          if (typeof cfg.usar_resumen_consolidado === "boolean") {
            usarResumenConsolidado = cfg.usar_resumen_consolidado;
          }
          return {
            provider: providerActual,
            openai_model: openaiModelActual,
            gemini_model: geminiModelActual,
            theme: temaActual,
            defensores,
            juzgados: juzgadosUsuario,
            tipos_audiencia: tiposUsuario,
            consolidacion_ia_activa: consolidacionIaActiva,
            usar_resumen_consolidado: usarResumenConsolidado,
            status: construirStatus(),
          };
        }
        case "cmd_agregar_juzgado": {
          const limpio = (args.nombre || "").trim().replace(/\s+/g, " ");
          const norm = limpio
            .normalize("NFD")
            .replace(/[\u0300-\u036f]/g, "")
            .replace(/[^\p{L}\p{N}]+/gu, " ")
            .trim()
            .toLowerCase();
          const yaEnBase = norm === "tribunal superior del distrito judicial de valledupar sala penal";
          if (norm && !yaEnBase && !juzgadosUsuario.some((j) => j.toLowerCase() === limpio.toLowerCase())) {
            juzgadosUsuario = [...juzgadosUsuario, limpio];
          }
          return { juzgados: juzgadosUsuario };
        }
        case "cmd_eliminar_juzgado": {
          const target = (args.nombre || "").trim().toLowerCase();
          juzgadosUsuario = juzgadosUsuario.filter((j) => j.toLowerCase() !== target);
          return { juzgados: juzgadosUsuario };
        }
        case "cmd_agregar_tipo_audiencia": {
          const limpio = (args.nombre || "").trim().replace(/\s+/g, " ");
          const norm = limpio
            .normalize("NFD")
            .replace(/[\u0300-\u036f]/g, "")
            .replace(/[^\p{L}\p{N}]+/gu, " ")
            .trim()
            .toLowerCase();
          if (norm && norm !== "audiencia de imputacion") {
            tiposUsuario = [...tiposUsuario, limpio];
          }
          return { tipos_audiencia: tiposUsuario };
        }
        case "cmd_eliminar_tipo_audiencia": {
          const target = (args.nombre || "").trim().toLowerCase();
          tiposUsuario = tiposUsuario.filter((t) => t.toLowerCase() !== target);
          return { tipos_audiencia: tiposUsuario };
        }
        case "cmd_guardar_tema":
          temaActual = args.tema || "dark";
          return {
            status: {
              configured,
              provider: "openai",
              model: "gpt-5-mini",
              has_openai_key: configured,
              has_gemini_key: false,
              masked_openai_key: configured ? "sk-***1234" : "",
              masked_gemini_key: "",
            },
          };
        case "cmd_mover_archivo": {
          window.__LOKUS_TEST_CALLS__.moverArchivo.push(args);
          const actual = String(args.nombre || "");
          const dest = String(args.carpetaDestino || "").trim();
          const idx = actual.lastIndexOf("/");
          const base = idx >= 0 ? actual.slice(idx + 1) : actual;
          const nuevaRuta = dest ? `${dest}/${base}` : base;
          if (nuevaRuta !== actual && archivos.includes(nuevaRuta)) {
            throw "Ya existe una planilla con ese nombre en la carpeta de destino.";
          }
          archivos = archivos.map((a) => (a === actual ? nuevaRuta : a));
          if (actual !== nuevaRuta) {
            defensoresPorArchivo[nuevaRuta] = defensoresPorArchivo[actual] ?? "";
            delete defensoresPorArchivo[actual];
          }
          return nuevaRuta;
        }
        case "cmd_renombrar_archivo": {
          window.__LOKUS_TEST_CALLS__.renombrarArchivo.push(args);
          const actual = String(args.actual || "");
          const idx = actual.lastIndexOf("/");
          const carpetaActual = idx >= 0 ? actual.slice(0, idx) : "";
          const baseLimpia = String(args.nuevoNombre || "")
            .trim()
            .replace(/\.xlsx$/i, "");
          if (!baseLimpia) {
            throw "El nombre del archivo no es válido o está vacío.";
          }
          const nombreFinal = `${baseLimpia}.xlsx`;
          const carpetaDest =
            args.carpetaDestino !== undefined && args.carpetaDestino !== null
              ? String(args.carpetaDestino).trim()
              : carpetaActual;
          const nuevaRuta = carpetaDest ? `${carpetaDest}/${nombreFinal}` : nombreFinal;
          if (nuevaRuta !== actual && archivos.includes(nuevaRuta)) {
            throw "Ya existe una planilla con ese nombre en la carpeta de destino.";
          }
          archivos = archivos.map((a) => (a === actual ? nuevaRuta : a));
          if (actual !== nuevaRuta) {
            defensoresPorArchivo[nuevaRuta] = defensoresPorArchivo[actual] ?? "";
            delete defensoresPorArchivo[actual];
          }
          return nuevaRuta;
        }
        case "cmd_renombrar_carpeta": {
          window.__LOKUS_TEST_CALLS__.renombrarCarpeta.push(args);
          const actual = String(args.actual || "");
          const nueva = String(args.nueva || "").trim();
          const prefijo = `${actual}/`;
          carpetas = carpetas.map((c) =>
            c === actual ? nueva : c.startsWith(prefijo) ? `${nueva}/${c.slice(prefijo.length)}` : c
          );
          ordenCarpetas = ordenCarpetas.map((c) =>
            c === actual ? nueva : c.startsWith(prefijo) ? `${nueva}/${c.slice(prefijo.length)}` : c
          );
          archivos = archivos.map((a) =>
            a.startsWith(prefijo) ? `${nueva}/${a.slice(prefijo.length)}` : a
          );
          return nueva;
        }
        case "cmd_listar_archivos":
          return archivos;
        case "cmd_listar_carpetas":
          return carpetas;
        case "cmd_obtener_orden_carpetas":
          return ordenCarpetas;
        case "cmd_guardar_orden_carpetas":
          window.__LOKUS_TEST_CALLS__.guardarOrdenCarpetas.push(args);
          ordenCarpetas = Array.isArray(args.orden) ? [...args.orden] : ordenCarpetas;
          return ordenCarpetas;
        case "cmd_obtener_colores_carpetas":
          return colores;
        case "cmd_resumen_aprendizaje_ia":
          return construirResumen(false);
        case "cmd_guardar_audiencia":
          return {
            num_registros: 2,
            total_si: 2,
            total_no: 0,
            totales_motivos: [0, 0, 0, 0, 0, 0, 0, 0],
          };
        case "cmd_registrar_resultado_ia": {
          window.__LOKUS_TEST_CALLS__.registrarResultadoIa.push(args);
          const pred = args.prediccion || {};
          const fin = args.finalUsuario || {};
          const camposDef = [
            "radicado",
            "tipo",
            "fecha",
            "hora",
            "juzgado",
            "realizada",
            "motivo",
            "observaciones",
          ];
          const campos = [];
          for (const campo of camposDef) {
            const vIa = String(pred[campo] || "").trim();
            const vUsr = String(fin[campo] || "").trim();
            if (normalizarCmp(vIa) !== normalizarCmp(vUsr)) {
              campos.push({ campo, valor_ia: vIa, valor_usuario: vUsr });
            }
          }
          if (campos.length > 0) {
            totalCorrecciones += 1;
            pendientesIa += 1;
            pendientesExportar += 1;
            seqCorr += 1;
            aclaracionPendiente = {
              correccion_id: `corr-${seqCorr}`,
              pregunta: `¿Por qué se marcó '${fin.realizada || campos[0].valor_usuario}' en ${campos[0].campo}?`,
              campos,
            };
            return construirResumen(true);
          }
          aciertos += 1;
          aclaracionPendiente = null;
          return construirResumen(false);
        }
        case "cmd_responder_aclaracion_ia": {
          if (window.__LOKUS_FAIL_NEXT_RESPONDER__) {
            window.__LOKUS_FAIL_NEXT_RESPONDER__ = false;
            throw "Error temporal de red";
          }
          window.__LOKUS_TEST_CALLS__.responderAclaracionIa.push(args);
          aclaracionPendiente = null;
          if (!args.esDatoExterno) {
            totalReglas += 1;
          }
          return construirResumen(false);
        }
        case "cmd_descartar_aclaracion_ia": {
          window.__LOKUS_TEST_CALLS__.descartarAclaracionIa.push(args);
          aclaracionPendiente = null;
          return construirResumen(false);
        }
        case "cmd_exportar_aprendizaje_ia":
          pendientesExportar = 0;
          pendientesIa = 0;
          pendientesUso = 0;
          return "/home/test/Descargas/lokus_uso_y_aprendizaje_ia_test.json";
        case "cmd_descargar_archivo": {
          const base = String(args.nombre || "audiencias.xlsx").split("/").pop() || "audiencias.xlsx";
          return `/data/user/0/com.josebustamante.gestoraudiencias/files/exportaciones/${base}`;
        }
        case "cmd_leer_archivo_exportado": {
          const ruta = String(args.ruta || "");
          const nombre = ruta.split("/").pop() || "audiencias.xlsx";
          const mime = nombre.endsWith(".xlsx")
            ? "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            : nombre.endsWith(".json")
              ? "application/json"
              : "application/octet-stream";
          return {
            nombre,
            mime,
            contenido_b64: "UEsDBAoAAAAAA",
          };
        }
        case "cmd_limpiar_archivo_exportado": {
          window.__LOKUS_CLEANED_EXPORTS__ = window.__LOKUS_CLEANED_EXPORTS__ || [];
          window.__LOKUS_CLEANED_EXPORTS__.push(String(args.ruta || ""));
          return null;
        }
        case "cmd_autocompletar_ia": {
          window.__LOKUS_TEST_CALLS__.autocompletarIa.push(args);
          const baseResp = {
            radicado: "200016001075202500999",
            tipo_audiencia: "Audiencia de imputacion",
            tipo_otra: "",
            fecha: "18/01/2026",
            hora: "15",
            minuto: "00",
            juzgado: "juzgado 1 promiscuo municipal de agustin codazzi",
            se_realizo: "SI",
            motivo: "",
            observaciones: "Se realizó audiencia preliminar.",
            reglas_inyectadas: [],
            ejemplos_inyectados: [],
            prediccion_local: {
              realizada: "SI",
              realizada_confianza: 0.72,
              motivo: null,
              motivo_confianza: 0.2,
              juzgado_sugerido: null,
              tipo_sugerido: null,
              radicado_sugerido: null,
              muestras_entrenamiento: 12,
              realizadas_clases_vistas: 2,
              realizada_soporte_clase: 6,
              motivos_clases_vistas: 2,
              motivo_soporte_clase: 2,
              knn_realizada_acuerdo: true,
              knn_motivo_acuerdo: false,
              drift_realizada: false,
              drift_motivo: false,
            },
          };
          return opts?.iaCustomResponse ? { ...baseResp, ...opts.iaCustomResponse } : baseResp;
        }
        case "cmd_diagnostico_aprendizaje_ia":
          window.__LOKUS_TEST_CALLS__.diagnosticoIa.push(args);
          ambitoDiagnosticoActual = String(args?.ambito || "*").trim() || "*";
          return construirDiagnostico();
        case "cmd_gestionar_criterio_ia": {
          window.__LOKUS_TEST_CALLS__.gestionarCriterioIa.push(args);
          const { accion, tipoObjeto, id, textoNuevo, ambitoNuevo } = args;
          if (tipoObjeto === "heuristica") {
            heuristicasMock = heuristicasMock.map((h) =>
              h.id === id
                ? {
                    ...h,
                    activo: accion === "reactivar" ? true : accion === "pausar" ? false : !h.activo,
                    estado: accion === "pausar" ? "pausada_usuario" : "activa_usuario",
                  }
                : h
            );
          } else if (tipoObjeto === "hecho") {
            if (accion === "olvidar" || accion === "eliminar") {
              hechosSemanticos = hechosSemanticos.filter((h) => h.id !== id);
            } else if (accion === "editar" && textoNuevo) {
              hechosSemanticos = hechosSemanticos.map((h) =>
                h.id === id ? { ...h, contenido: String(textoNuevo).trim(), origen: "usuario_directo" } : h
              );
            } else if (accion === "mover_ambito" && ambitoNuevo) {
              hechosSemanticos = hechosSemanticos.map((h) =>
                h.id === id ? { ...h, ambito: ambitoNuevo } : h
              );
            }
          } else if (tipoObjeto === "playbook") {
            if (accion === "olvidar" || accion === "eliminar") {
              playbookItems = playbookItems.filter((p) => p.id !== id);
            } else if (accion === "editar" && textoNuevo) {
              playbookItems = playbookItems.map((p) =>
                p.id === id ? { ...p, texto: String(textoNuevo).trim() } : p
              );
            }
          }
          return construirDiagnostico();
        }
        case "cmd_eliminar_alias_ia": {
          window.__LOKUS_TEST_CALLS__.eliminarAliasIa.push(args);
          aliasValidadosMock = aliasValidadosMock.filter(
            (a) => !(a.campo === args.campo && a.entrada_norm === args.entradaNorm && a.canonico === args.canonico)
          );
          return construirDiagnostico();
        }
        case "cmd_configurar_completitud_campo_ia": {
          window.__LOKUS_TEST_CALLS__.configurarCompletitudCampoIa.push(args);
          completitudMock = completitudMock.map((c) =>
            c.campo === args.campo ? { ...c, modo_usuario: args.modo } : c
          );
          return construirDiagnostico();
        }
        case "cmd_reiniciar_memoria_ambito": {
          window.__LOKUS_TEST_CALLS__.reiniciarMemoriaAmbito.push(args);
          const amb = String(args?.ambito || ambitoDiagnosticoActual || "*").trim() || "*";
          hechosSemanticos = hechosSemanticos.filter((h) => (h.ambito || "*") !== amb);
          playbookItems = playbookItems.filter((p) => (p.ambito || "*") !== amb);
          aliasValidadosMock = aliasValidadosMock.filter((a) => (a.defensor_alcance || "*") !== amb);
          return construirDiagnostico();
        }
        case "cmd_consolidar_memoria_ia": {
          window.__LOKUS_TEST_CALLS__.consolidarMemoriaIa.push(args);
          consolidacionesTotales += 1;
          const ambRaw = String(args.ambito || "").trim();
          const esGeneral = !ambRaw || ambRaw === "*";
          const ambito = esGeneral ? "*" : normalizarClaveDef(ambRaw) || "laura gomez";
          const nombreMostrar = esGeneral ? "General (transversal)" : ambRaw;
          const prev = perfilesSinteticos.find((p) => p.ambito === ambito);
          const version = (prev?.version ?? 0) + 1;
          const resumen = esGeneral
            ? "Criterio transversal consolidado: priorizar causa principal de aplazamiento y conservar siglas CTO/MPAL."
            : `Perfil de ${nombreMostrar}: consolida criterios propios en audiencias reprogramadas y siglas J01PMGC_VALLEDUPAR_2026_COMPLETO_SIN_ESPACIOS.`;
          const actualizado = {
            ambito,
            nombre_mostrar: nombreMostrar,
            resumen,
            version,
            ultima_actualizacion: "2026-11-20T16:30:00-05:00",
          };
          perfilesSinteticos = [
            ...perfilesSinteticos.filter((p) => p.ambito !== ambito),
            actualizado,
          ].sort((a, b) => (a.ambito === "*" ? -1 : b.ambito === "*" ? 1 : a.ambito.localeCompare(b.ambito)));
          if (esGeneral) {
            presionGlobal = 0.29;
          }
          ultimaConsolidacion = {
            id: `cons-${consolidacionesTotales}`,
            fecha: "2026-11-20T16:30:00-05:00",
            ambito,
            nombre_ambito: nombreMostrar,
            modelo: `${providerActual}:${openaiModelActual}`,
            acciones_reglas: [],
            resumen_actualizado: resumen,
            sugerencias_build: [],
            telemetria_disparo: {
              ambito,
              presion: presionGlobal,
              umbral_adaptativo: 4.5,
              probabilidad_disparo: 1,
              muestra_rng: 0,
              manual: true,
              razones: ["consolidacion_manual"],
            },
          };
          return construirDiagnostico();
        }
        case "cmd_obtener_estadisticas":
          return {
            total_audiencias: 1,
            total_si: 1,
            total_no: 0,
            efectividad_pct: 100,
            totales_motivos: [0, 0, 0, 0, 0, 0, 0, 0],
            total_planillas: archivos.length,
            total_planillas_con_datos: 1,
            total_archivadas: 0,
            meses_disponibles: [
              { anio: 2026, mes: 1, etiqueta: "Enero 2026", cantidad: 1 },
            ],
            planillas: archivos.map((archivo) => ({
              archivo,
              defensor: defensoresPorArchivo[archivo] || "",
              total_audiencias: 1,
              total_si: 1,
              total_no: 0,
              efectividad_pct: 100,
              archivada: false,
            })),
            defensores_disponibles: ["Dra. Laura Gómez"],
            por_defensor: [
              {
                defensor: "Dra. Laura Gómez",
                total_audiencias: 1,
                total_si: 1,
                total_no: 0,
                efectividad_pct: 100,
                motivo_frecuente: "Sin aplazamientos",
                archivos: ["2026/Enero/audiencias_enero.xlsx"],
              },
            ],
          };
        case "cmd_leer_archivo":
          return {
            registros: [
              {
                numero: 1,
                fila_excel: 11,
                radicado: "200016001075202500123",
                tipo: "Audiencia de acusación",
                fecha: "15/01/2026",
                hora: "09:00",
                juzgado: "Juzgado 1 Penal del Circuito de Valledupar",
                realizada: "SI",
                motivo: "",
                observaciones: "Instalada sin novedad.",
              },
            ],
            totales: {
              num_registros: 1,
              total_si: 1,
              total_no: 0,
              totales_motivos: [0, 0, 0, 0, 0, 0, 0, 0],
            },
            defensor: defensoresPorArchivo[args.nombre] ?? "",
          };
        case "cmd_exportar_paquete": {
          window.__LOKUS_TEST_CALLS__.exportarPaquete.push(args);
          if (args.tipoPaquete === "aprendizaje_ia") {
            return "/home/test/Descargas/lokus_ia_20261124_065000.lokus.json";
          }
          if (args.tipoPaquete === "estadisticas") {
            return "/home/test/Descargas/lokus_estadisticas_20261124_065000.lokus.json";
          }
          return "/home/test/Descargas/lokus_respaldo_20261124_065000.lokus";
        }
        case "cmd_inspeccionar_importacion": {
          let payload = null;
          try {
            const jsonText = decodeURIComponent(escape(atob(args.contenidoB64 || "")));
            payload = JSON.parse(jsonText);
          } catch {
            payload = null;
          }
          if (payload?.tipo_paquete === "aprendizaje_ia") {
            const yaSync = Boolean(opts?.iaYaSincronizada);
            return {
              tipo_paquete: "aprendizaje_ia",
              exportado: "2026-11-24T06:50:00-05:00",
              version_app: "5.3.0",
              total_carpetas: 0,
              total_planillas: 0,
              planillas_nuevas: 0,
              planillas_conflicto_id: 0,
              planillas_conflicto_ruta: 0,
              total_resumenes: 0,
              resumenes_nuevos: 0,
              resumenes_ya_en_disco: 0,
              resumenes_ya_archivados: 0,
              trae_configuracion: false,
              defensores_en_paquete: 0,
              juzgados_en_paquete: 0,
              tipos_en_paquete: 0,
              trae_aprendizaje_ia: true,
              ia_reglas_en_paquete: 5,
              ia_reglas_nuevas: yaSync ? 0 : 2,
              ia_reglas_actualizables: yaSync ? 0 : 1,
              ia_correcciones_en_paquete: 4,
              ia_correcciones_nuevas: yaSync ? 0 : 2,
              ia_alias_en_paquete: 3,
              ia_alias_nuevos: yaSync ? 0 : 1,
              ia_perfiles_en_paquete: 2,
              ia_perfiles_actualizables: yaSync ? 0 : 1,
              ia_ya_sincronizada: yaSync,
            };
          }
          return {
            tipo_paquete: "completo",
            exportado: "2026-11-24T06:50:00-05:00",
            version_app: "5.3.0",
            total_carpetas: 1,
            total_planillas: 1,
            planillas_nuevas: 1,
            planillas_conflicto_id: 0,
            planillas_conflicto_ruta: 0,
            total_resumenes: 0,
            resumenes_nuevos: 0,
            resumenes_ya_en_disco: 0,
            resumenes_ya_archivados: 0,
            trae_configuracion: true,
            defensores_en_paquete: 2,
            juzgados_en_paquete: 1,
            tipos_en_paquete: 1,
            trae_aprendizaje_ia: false,
            ia_reglas_en_paquete: 0,
            ia_reglas_nuevas: 0,
            ia_reglas_actualizables: 0,
            ia_correcciones_en_paquete: 0,
            ia_correcciones_nuevas: 0,
            ia_alias_en_paquete: 0,
            ia_alias_nuevos: 0,
            ia_perfiles_en_paquete: 0,
            ia_perfiles_actualizables: 0,
            ia_ya_sincronizada: false,
          };
        }
        case "cmd_importar_paquete": {
          window.__LOKUS_TEST_CALLS__.importarPaquete.push(args);
          const yaSync = Boolean(opts?.iaYaSincronizada);
          return {
            tipo_paquete: "aprendizaje_ia",
            carpetas_creadas: 0,
            planillas_importadas: 0,
            planillas_reemplazadas: 0,
            planillas_omitidas: 0,
            resumenes_importados: 0,
            resumenes_reemplazados: 0,
            resumenes_omitidos: 0,
            config_fusionada: false,
            ia_fusionada: !yaSync,
            ia_reglas_nuevas: yaSync ? 0 : 2,
            ia_reglas_actualizadas: yaSync ? 0 : 1,
            ia_correcciones_nuevas: yaSync ? 0 : 2,
            ia_ejemplos_nuevos: yaSync ? 0 : 1,
            ia_alias_nuevos: yaSync ? 0 : 1,
            ia_perfiles_actualizados: yaSync ? 0 : 1,
            ia_consolidaciones_nuevas: 0,
          };
        }
        case "cmd_agregar_hecho_ia": {
          window.__LOKUS_TEST_CALLS__.agregarHechoIa.push(args);
          hechosSemanticos = [
            {
              id: `hs_usr_${hechosSemanticos.length + 1}`,
              ambito: args.ambito || "*",
              categoria: args.categoria || "general",
              contenido: String(args.contenido || "").trim(),
              origen: "usuario_directo",
              confianza: 1.0,
              activo: true,
              fecha_creacion: "2026-11-30T19:30:00Z",
              ultima_vez_confirmado: "2026-11-30T19:30:00Z",
            },
            ...hechosSemanticos,
          ];
          return construirDiagnostico();
        }
        case "cmd_eliminar_hecho_ia": {
          window.__LOKUS_TEST_CALLS__.eliminarHechoIa.push(args);
          hechosSemanticos = hechosSemanticos.filter((h) => h.id !== args.hechoId);
          return construirDiagnostico();
        }
        case "cmd_eliminar_item_playbook_ia": {
          window.__LOKUS_TEST_CALLS__.eliminarItemPlaybookIa.push(args);
          playbookItems = playbookItems.filter((p) => p.id !== args.itemId);
          return construirDiagnostico();
        }
        case "cmd_obtener_estado_drive":
          return {
            conectado: driveConectado,
            email: driveEmail,
            nombre: driveNombre,
            foto_url: driveFotoUrl,
            auto_sync: driveAutoSync,
            client_id_configurado: true,
            tiene_client_id_embebido: true,
            client_id_custom: driveClientIdCustom,
            ultima_sincronizacion: driveUltimaSync,
            ultimo_error: "",
          };
        case "cmd_guardar_config_drive": {
          window.__LOKUS_TEST_CALLS__.drive.push({ cmd: "guardar", args });
          driveAutoSync = Boolean(args.autoSync);
          if (typeof args.clientIdCustom === "string") {
            driveClientIdCustom = args.clientIdCustom;
          }
          return {
            conectado: driveConectado,
            email: driveEmail,
            nombre: driveNombre,
            foto_url: driveFotoUrl,
            auto_sync: driveAutoSync,
            client_id_configurado: true,
            tiene_client_id_embebido: true,
            client_id_custom: driveClientIdCustom,
            ultima_sincronizacion: driveUltimaSync,
            ultimo_error: "",
          };
        }
        case "cmd_conectar_drive_desktop": {
          window.__LOKUS_TEST_CALLS__.drive.push({ cmd: "conectar", args });
          driveConectado = true;
          driveEmail = "defensora@gmail.com";
          driveNombre = "Laura Gómez";
          driveFotoUrl = "";
          if (!driveUltimaSync) {
            driveAutoSync = true;
          }
          if (args.clientIdOverride) {
            driveClientIdCustom = args.clientIdOverride;
          }
          return {
            conectado: true,
            email: driveEmail,
            nombre: driveNombre,
            foto_url: driveFotoUrl,
            auto_sync: driveAutoSync,
            client_id_configurado: true,
            tiene_client_id_embebido: true,
            client_id_custom: driveClientIdCustom,
            ultima_sincronizacion: driveUltimaSync,
            ultimo_error: "",
          };
        }
        case "cmd_desconectar_drive": {
          window.__LOKUS_TEST_CALLS__.drive.push({ cmd: "desconectar" });
          driveConectado = false;
          driveEmail = "";
          driveNombre = "";
          driveFotoUrl = "";
          driveUltimaSync = "";
          return {
            conectado: false,
            email: "",
            nombre: "",
            foto_url: "",
            auto_sync: driveAutoSync,
            client_id_configurado: true,
            tiene_client_id_embebido: true,
            client_id_custom: driveClientIdCustom,
            ultima_sincronizacion: "",
            ultimo_error: "",
          };
        }
        case "cmd_sincronizar_drive": {
          window.__LOKUS_TEST_CALLS__.drive.push({ cmd: "sincronizar" });
          driveUltimaSync = "2026-11-24T11:58:00-05:00";
          return {
            sincronizado_en: driveUltimaSync,
            planillas_subidas: 1,
            planillas_descargadas: 0,
            conflictos_respaldados: 0,
            carpetas_creadas: 0,
            resumenes_fusionados: 0,
            ia_subida: true,
            ia_cambios_fusionados: 2,
            uso_subido: true,
            uso_instancias_fusionadas: 1,
            config_fusionada: false,
            sin_cambios: false,
            resumen_mensaje: "Drive al día: 1 planilla subida · IA sincronizada (2 cambios)",
          };
        }
        case "cmd_sincronizar_drive_al_cerrar": {
          if (!driveConectado || !driveAutoSync) return false;
          window.__LOKUS_TEST_CALLS__.drive.push({
            cmd: "sincronizar_al_cerrar",
            forzar: Boolean(args?.forzar),
          });
          if (Number(opts?.delayCloseSyncMs) > 0) {
            await new Promise((r) => setTimeout(r, Number(opts.delayCloseSyncMs)));
          }
          driveUltimaSync = "2026-11-24T11:59:00-05:00";
          return true;
        }
        case "cmd_obtener_capacidad_planilla":
          return {
            registros_actuales: registrosSheetCount,
            capacidad_maxima: 100,
            disponibles: Math.max(0, 100 - registrosSheetCount),
          };
        case "cmd_obtener_lote_masivo_activo":
          return loteMasivoMock;
        case "cmd_preparar_lote_masivo": {
          window.__LOKUS_TEST_CALLS__.masivoPreparar.push(args);
          if (String(args.textoDirecto || "").includes("PREPARACION_LENTA")) {
            await new Promise((resolve) => {
              window.__LOKUS_RESOLVE_PREPARACION__ = resolve;
            });
          }
          loteMasivoMock = {
            id: "lote-test-1",
            creado: "2026-12-01T08:00:00-05:00",
            archivo_destino: args.archivoDestino,
            defensor: defensoresPorArchivo[args.archivoDestino] || "Dra. Laura Gómez",
            fuente_nombre: args.archivoNombre || "Texto pegado",
            incluirDupBadge: String(args.textoDirecto || "").includes("DUPLICADO_CON_BADGE"),
            incluirDupInterno: String(args.textoDirecto || "").includes("DUPLICADO_INTERNO_LOTE"),
            incluirFaltaConRadicado: String(args.textoDirecto || "").includes("FALTA_HORA_CON_RAD"),
            modoCincoBandas: String(args.textoDirecto || "").includes("CINCO_BANDAS"),
            modoSolo95Sin100: String(args.textoDirecto || "").includes("SOLO_95_SIN_100"),
            modoOrdenConsecutivo: String(args.textoDirecto || "").includes("ORDEN_CONSECUTIVO"),
            modoFaltaInfoFiltro: String(args.textoDirecto || "").includes("FALTA_INFO_COMO_FILTRO"),
            total_casos: String(args.textoDirecto || "").includes("CINCO_BANDAS")
              ? 7
              : String(args.textoDirecto || "").includes("ORDEN_CONSECUTIVO") ||
                  String(args.textoDirecto || "").includes("FALTA_INFO_COMO_FILTRO")
                ? 4
                : 3,
            procesados: 0,
            ediciones_desde_ultima_reevaluacion: 0,
            casos: [],
          };
          return loteMasivoMock;
        }
        case "cmd_procesar_lote_masivo": {
          const destino = loteMasivoMock?.archivo_destino || archivos[0];
          const conDupBadge = Boolean(loteMasivoMock?.incluirDupBadge);
          const conDupInterno = Boolean(loteMasivoMock?.incluirDupInterno);
          const conFaltaRad = Boolean(loteMasivoMock?.incluirFaltaConRadicado);
          const modoCincoBandas = Boolean(loteMasivoMock?.modoCincoBandas);
          const modoSolo95Sin100 = Boolean(loteMasivoMock?.modoSolo95Sin100);
          const modoOrdenConsecutivo = Boolean(loteMasivoMock?.modoOrdenConsecutivo);
          const modoFaltaInfoFiltro = Boolean(loteMasivoMock?.modoFaltaInfoFiltro);
          const casosGenerados = modoFaltaInfoFiltro
            ? [
                {
                  id: "c-flt-1",
                  indice: 0,
                  texto_original: "Caso 1 completo del documento original.",
                  estado: "por_revisar",
                  confianza_porcentaje: 100,
                  verificado_100: true,
                  banda_confianza: "verificado_100",
                  razones_incertidumbre: [],
                  campos_dudosos: [],
                  posible_falta_info: false,
                  pregunta_falta_info: "",
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600501 CASO UNO",
                    tipo: "Audiencia de juicio oral",
                    fecha: "19/01/2026",
                    hora: "08:00",
                    juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "Sin novedad.",
                  },
                },
                {
                  id: "c-flt-2",
                  indice: 1,
                  texto_original: "Caso 2 sin hora en el documento original.",
                  estado: "falta_info",
                  confianza_porcentaje: 100,
                  verificado_100: true,
                  banda_confianza: "verificado_100",
                  razones_incertidumbre: [],
                  campos_dudosos: ["hora"],
                  posible_falta_info: true,
                  pregunta_falta_info: "Falta hora según el perfil del defensor.",
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600502 CASO DOS FALTA",
                    tipo: "Audiencia preparatoria",
                    fecha: "19/01/2026",
                    hora: "",
                    juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "",
                  },
                },
                {
                  id: "c-flt-3",
                  indice: 2,
                  texto_original: "Caso 3 completo con revisión recomendada.",
                  estado: "por_revisar",
                  confianza_porcentaje: 82,
                  verificado_100: false,
                  banda_confianza: "poco_seguro_80",
                  razones_incertidumbre: ["Verificar juzgado."],
                  campos_dudosos: ["juzgado"],
                  posible_falta_info: false,
                  pregunta_falta_info: "",
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600503 CASO TRES",
                    tipo: "Audiencia de acusación",
                    fecha: "19/01/2026",
                    hora: "10:00",
                    juzgado: "Juzgado 2 Penal del Circuito de Valledupar",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "",
                  },
                },
                {
                  id: "c-flt-4",
                  indice: 3,
                  texto_original: "Caso 4 marcado como posible duplicado.",
                  estado: "por_revisar",
                  confianza_porcentaje: 96,
                  verificado_100: false,
                  banda_confianza: "seguro_95",
                  razones_incertidumbre: ["Posible duplicado detectado en la planilla o en el lote."],
                  campos_dudosos: [],
                  posible_falta_info: false,
                  pregunta_falta_info: "",
                  posible_duplicado: {
                    numero: 1,
                    fila_excel: 11,
                    radicado: "200016001075202600504 CASO CUATRO DUP",
                    fecha: "19/01/2026",
                    hora: "11:00",
                    tipo: "Audiencia concentrada",
                    juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                  },
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600504 CASO CUATRO DUP",
                    tipo: "Audiencia concentrada",
                    fecha: "19/01/2026",
                    hora: "11:00",
                    juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "",
                  },
                },
              ]
            : modoOrdenConsecutivo
            ? [
                {
                  id: "c-ord-4",
                  indice: 3,
                  texto_original: "Caso 4 del doc original (confianza 100%).",
                  estado: "por_revisar",
                  confianza_porcentaje: 100,
                  verificado_100: true,
                  banda_confianza: "verificado_100",
                  razones_incertidumbre: [],
                  campos_dudosos: [],
                  posible_falta_info: false,
                  pregunta_falta_info: "",
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600404 PERSONA CUATRO",
                    tipo: "Audiencia de juicio oral",
                    fecha: "18/11/2026",
                    hora: "11:00",
                    juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "",
                  },
                },
                {
                  id: "c-ord-1",
                  indice: 0,
                  texto_original: "Caso 1 del doc original (confianza 71%).",
                  estado: "por_revisar",
                  confianza_porcentaje: 71,
                  verificado_100: false,
                  banda_confianza: "baja_seguridad",
                  razones_incertidumbre: ["Confianza baja de prueba."],
                  campos_dudosos: ["hora"],
                  posible_falta_info: false,
                  pregunta_falta_info: "",
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600401 PERSONA UNO",
                    tipo: "Audiencia de acusación",
                    fecha: "10/12/2026",
                    hora: "08:00",
                    juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "",
                  },
                },
                {
                  id: "c-ord-3",
                  indice: 2,
                  texto_original: "Caso 3 del doc original (confianza 84%).",
                  estado: "por_revisar",
                  confianza_porcentaje: 84,
                  verificado_100: false,
                  banda_confianza: "poco_seguro_80",
                  razones_incertidumbre: ["Confianza media de prueba."],
                  campos_dudosos: [],
                  posible_falta_info: false,
                  pregunta_falta_info: "",
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600403 PERSONA TRES",
                    tipo: "Audiencia preparatoria",
                    fecha: "02/12/2026",
                    hora: "10:00",
                    juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "",
                  },
                },
                {
                  id: "c-ord-2",
                  indice: 1,
                  texto_original: "Caso 2 del doc original (confianza 96%).",
                  estado: "por_revisar",
                  confianza_porcentaje: 96,
                  verificado_100: false,
                  banda_confianza: "seguro_95",
                  razones_incertidumbre: ["Seguro riesgo mínimo."],
                  campos_dudosos: [],
                  posible_falta_info: false,
                  pregunta_falta_info: "",
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600402 PERSONA DOS",
                    tipo: "Audiencia de juicio oral",
                    fecha: "25/11/2026",
                    hora: "09:00",
                    juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "",
                  },
                },
              ]
            : modoCincoBandas
            ? [
                {
                  id: "c-100",
                  indice: 0,
                  texto_original: "Caso 100%: CUI 200016001075202600101 PERSONA PRUEBA UNO 19/01/2026 09:00 Juzgado 1 Penal Municipal realizada SI.",
                  estado: "por_revisar",
                  confianza_porcentaje: 100,
                  verificado_100: true,
                  banda_confianza: "verificado_100",
                  razones_incertidumbre: [],
                  campos_dudosos: [],
                  posible_falta_info: false,
                  pregunta_falta_info: "",
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600101 PERSONA PRUEBA UNO",
                    tipo: "Audiencia de juicio oral",
                    fecha: "19/01/2026",
                    hora: "09:00",
                    juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "Sin novedad.",
                  },
                },
                {
                  id: "c-96",
                  indice: 1,
                  texto_original: "Caso 96%: CUI 200016001075202600102 PERSONA PRUEBA DOS 19/01/2026 10:00 Juzgado 1 Penal Municipal realizada SI.",
                  estado: "por_revisar",
                  confianza_porcentaje: 96,
                  verificado_100: false,
                  banda_confianza: "seguro_95",
                  razones_incertidumbre: ["Requirió autoverificación por duda."],
                  campos_dudosos: [],
                  posible_falta_info: false,
                  pregunta_falta_info: "",
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600102 PERSONA PRUEBA DOS",
                    tipo: "Audiencia preparatoria",
                    fecha: "19/01/2026",
                    hora: "10:00",
                    juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "",
                  },
                },
                {
                  id: "c-dup-94",
                  indice: 2,
                  texto_original: "Caso duplicado 94%: CUI 200016001075202600103 PERSONA PRUEBA TRES 19/01/2026.",
                  estado: "por_revisar",
                  confianza_porcentaje: 94,
                  verificado_100: false,
                  banda_confianza: "revisar_90",
                  razones_incertidumbre: ["Posible duplicado detectado en la planilla o en el lote."],
                  campos_dudosos: [],
                  posible_falta_info: false,
                  pregunta_falta_info: "",
                  posible_duplicado: {
                    numero: 12,
                    fila_excel: 22,
                    radicado: "200016001075202600103 PERSONA PRUEBA TRES",
                    fecha: "19/01/2026",
                    hora: "11:00",
                    tipo: "Audiencia concentrada",
                    juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                  },
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600103 PERSONA PRUEBA TRES",
                    tipo: "Audiencia concentrada",
                    fecha: "19/01/2026",
                    hora: "11:00",
                    juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "",
                  },
                },
                {
                  id: "c-92",
                  indice: 3,
                  texto_original: "Caso 92%: CUI 200016001075202600104 PERSONA PRUEBA CUATRO 19/01/2026 a las 14:00.",
                  estado: "por_revisar",
                  confianza_porcentaje: 92,
                  verificado_100: false,
                  banda_confianza: "revisar_90",
                  razones_incertidumbre: ["El texto indica hora pero quedó vacía."],
                  campos_dudosos: [],
                  posible_falta_info: false,
                  pregunta_falta_info: "",
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600104 PERSONA PRUEBA CUATRO",
                    tipo: "Audiencia de acusación",
                    fecha: "19/01/2026",
                    hora: "",
                    juzgado: "Juzgado 2 Penal del Circuito de Valledupar",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "",
                  },
                },
                {
                  id: "c-84",
                  indice: 4,
                  texto_original: "Caso 84%: PERSONA PRUEBA CINCO 19/01/2026.",
                  estado: "por_revisar",
                  confianza_porcentaje: 84,
                  verificado_100: false,
                  banda_confianza: "poco_seguro_80",
                  razones_incertidumbre: ["Radicado con dígitos no verificados en el texto."],
                  campos_dudosos: ["radicado"],
                  posible_falta_info: false,
                  pregunta_falta_info: "",
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600105 PERSONA PRUEBA CINCO",
                    tipo: "Audiencia preparatoria",
                    fecha: "19/01/2026",
                    hora: "15:00",
                    juzgado: "Juzgado 2 Penal del Circuito de Valledupar",
                    realizada: "NO",
                    motivo: "Fiscalía",
                    observaciones: "",
                  },
                },
                {
                  id: "c-71",
                  indice: 5,
                  texto_original: "Caso 71%: borrador por confirmar PERSONA PRUEBA SEIS.",
                  estado: "por_revisar",
                  confianza_porcentaje: 71,
                  verificado_100: false,
                  banda_confianza: "baja_seguridad",
                  razones_incertidumbre: ["Texto contiene marcadores de borrador."],
                  campos_dudosos: ["juzgado"],
                  posible_falta_info: false,
                  pregunta_falta_info: "",
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "PERSONA PRUEBA SEIS",
                    tipo: "Otra",
                    fecha: "19/01/2026",
                    hora: "16:00",
                    juzgado: "",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "",
                  },
                },
                {
                  id: "c-falta-100",
                  indice: 6,
                  texto_original: "Caso falta info 100%: CUI 200016001075202600107 PERSONA PRUEBA SIETE sin juzgado.",
                  estado: "falta_info",
                  confianza_porcentaje: 100,
                  verificado_100: true,
                  banda_confianza: "verificado_100",
                  razones_incertidumbre: [],
                  campos_dudosos: [],
                  posible_falta_info: true,
                  pregunta_falta_info: "Falta juzgado según perfil del defensor.",
                  archivo_destino: destino,
                  prediccion: {
                    radicado: "200016001075202600107 PERSONA PRUEBA SIETE",
                    tipo: "Audiencia de imputación",
                    fecha: "19/01/2026",
                    hora: "",
                    juzgado: "",
                    realizada: "SI",
                    motivo: "",
                    observaciones: "",
                  },
                },
              ]
            : modoSolo95Sin100
              ? [
                  {
                    id: "c-97",
                    indice: 0,
                    texto_original: "Caso 97%: CUI 200016001075202600201 PERSONA PRUEBA OCHO.",
                    estado: "por_revisar",
                    confianza_porcentaje: 97,
                    verificado_100: false,
                    banda_confianza: "seguro_95",
                    razones_incertidumbre: ["Tipo de audiencia fuera de catálogo."],
                    campos_dudosos: [],
                    posible_falta_info: false,
                    pregunta_falta_info: "",
                    archivo_destino: destino,
                    prediccion: {
                      radicado: "200016001075202600201 PERSONA PRUEBA OCHO",
                      tipo: "Audiencia especial",
                      fecha: "20/01/2026",
                      hora: "09:30",
                      juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                      realizada: "SI",
                      motivo: "",
                      observaciones: "",
                    },
                  },
                  {
                    id: "c-95",
                    indice: 1,
                    texto_original: "Caso 95%: CUI 200016001075202600202 PERSONA PRUEBA NUEVE.",
                    estado: "por_revisar",
                    confianza_porcentaje: 95,
                    verificado_100: false,
                    banda_confianza: "seguro_95",
                    razones_incertidumbre: ["Juzgado fuera de catálogo o alias."],
                    campos_dudosos: [],
                    posible_falta_info: false,
                    pregunta_falta_info: "",
                    archivo_destino: destino,
                    prediccion: {
                      radicado: "200016001075202600202 PERSONA PRUEBA NUEVE",
                      tipo: "Audiencia de juicio oral",
                      fecha: "20/01/2026",
                      hora: "10:30",
                      juzgado: "Juzgado Promiscuo Prueba",
                      realizada: "SI",
                      motivo: "",
                      observaciones: "",
                    },
                  },
                  {
                    id: "c-dup-excluido",
                    indice: 2,
                    texto_original: "Caso duplicado 96%: CUI 200016001075202600203 PERSONA PRUEBA DIEZ.",
                    estado: "por_revisar",
                    confianza_porcentaje: 96,
                    verificado_100: false,
                    banda_confianza: "seguro_95",
                    razones_incertidumbre: ["Posible duplicado detectado en la planilla o en el lote."],
                    campos_dudosos: [],
                    posible_falta_info: false,
                    pregunta_falta_info: "",
                    posible_duplicado: {
                      numero: 3,
                      fila_excel: 13,
                      radicado: "200016001075202600203 PERSONA PRUEBA DIEZ",
                      fecha: "20/01/2026",
                      hora: "11:30",
                      tipo: "Audiencia preparatoria",
                      juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                    },
                    archivo_destino: destino,
                    prediccion: {
                      radicado: "200016001075202600203 PERSONA PRUEBA DIEZ",
                      tipo: "Audiencia preparatoria",
                      fecha: "20/01/2026",
                      hora: "11:30",
                      juzgado: "Juzgado 1 Penal Municipal de Valledupar",
                      realizada: "SI",
                      motivo: "",
                      observaciones: "",
                    },
                  },
                ]
              : [
                  {
                    id: "c-alta",
                    indice: 0,
                    texto_original: "Caso 1 completo: Juicio oral radicado 200016001075202600111 CARLOS RUIZ en Juzgado 1 Penal del Circuito, realizada SI.",
                    estado: "por_revisar",
                    confianza_porcentaje: 94,
                    verificado_100: false,
                    banda_confianza: "revisar_90",
                    razones_incertidumbre: ["El texto indica hora pero quedó vacía."],
                    campos_dudosos: [],
                    posible_falta_info: false,
                    pregunta_falta_info: "",
                    archivo_destino: destino,
                    prediccion: {
                      radicado: "200016001075202600111 CARLOS RUIZ",
                      tipo: "Audiencia de juicio oral",
                      fecha: "19/01/2026",
                      hora: "09:00",
                      juzgado: "Juzgado 1 Penal del Circuito de Valledupar",
                      realizada: "SI",
                      motivo: "",
                      observaciones: "Práctica testimonial.",
                    },
                  },
                  {
                    id: "c-media",
                    indice: 1,
                    texto_original: "Caso 2 dudoso: Preparatoria radicado 200016001075202600222 MARIA PAZ sin juez.",
                    estado: "por_revisar",
                    confianza_porcentaje: 71,
                    verificado_100: false,
                    banda_confianza: "baja_seguridad",
                    razones_incertidumbre: ["Juzgado fuera de catálogo o alias."],
                    campos_dudosos: ["juzgado"],
                    posible_falta_info: false,
                    pregunta_falta_info: "",
                    posible_duplicado: conDupInterno
                      ? {
                          numero: 1,
                          fila_excel: 0,
                          radicado: "200016001075202600001 JUAN PEREZ",
                          fecha: "19/01/2026",
                          hora: "09:00",
                          tipo: "Audiencia de juicio oral",
                          juzgado: "Juzgado 1 Penal del Circuito de Valledupar",
                        }
                      : conDupBadge
                        ? {
                            numero: 18,
                            fila_excel: 24,
                            radicado: "200016001075202600222 MARIA PAZ",
                            fecha: "19/01/2026",
                            hora: "14:00",
                            tipo: "Audiencia preparatoria",
                            juzgado: "Juzgado 2 Penal del Circuito de Valledupar",
                          }
                        : null,
                    archivo_destino: destino,
                    prediccion: {
                      radicado: "200016001075202600222 MARIA PAZ",
                      tipo: "Audiencia preparatoria",
                      fecha: "19/01/2026",
                      hora: "14:00",
                      juzgado: "Juzgado 2 Penal del Circuito de Valledupar",
                      realizada: "NO",
                      motivo: "Juez",
                      observaciones: "Sin disponibilidad.",
                    },
                  },
                  {
                    id: "c-falta",
                    indice: 2,
                    texto_original: "Caso 3 incompleto: Nota breve de seguimiento.",
                    estado: "falta_info",
                    confianza_porcentaje: 32,
                    verificado_100: false,
                    banda_confianza: "baja_seguridad",
                    razones_incertidumbre: ["Falta radicado."],
                    campos_dudosos: conFaltaRad ? ["hora"] : ["radicado", "juzgado"],
                    posible_falta_info: true,
                    pregunta_falta_info: conFaltaRad
                      ? "Falta hora en la nota."
                      : "Falta radicado y despacho para poder subir este caso.",
                    archivo_destino: destino,
                    prediccion: {
                      radicado: conFaltaRad ? "200016001075202600333 PEDRO DIAZ" : "",
                      tipo: "Otra",
                      fecha: "19/01/2026",
                      hora: "",
                      juzgado: conFaltaRad ? "Juzgado 1 Penal" : "",
                      realizada: "SI",
                      motivo: "",
                      observaciones: "",
                    },
                  },
                ];
          loteMasivoMock = {
            id: "lote-test-1",
            creado: "2026-12-01T08:00:00-05:00",
            archivo_destino: destino,
            defensor: defensoresPorArchivo[destino] || "Dra. Laura Gómez",
            fuente_nombre: loteMasivoMock?.fuente_nombre || "Texto pegado",
            total_casos: casosGenerados.length,
            procesados: casosGenerados.length,
            ediciones_desde_ultima_reevaluacion: 0,
            casos: casosGenerados,
          };
          return loteMasivoMock;
        }
        case "cmd_guardar_edicion_caso_masivo": {
          window.__LOKUS_TEST_CALLS__.masivoGuardarEdicion.push(args);
          const datos = args.datosFinales || {};
          const radOk = Boolean(String(datos.radicado || "").trim());
          const realVal = String(datos.realizada || "SI").trim().toUpperCase();
          const motOk = realVal !== "NO" || Boolean(String(datos.motivo || "").trim());
          const listo = radOk && (realVal === "SI" || realVal === "NO") && motOk;
          loteMasivoMock = {
            ...loteMasivoMock,
            casos: loteMasivoMock.casos.map((c) =>
              c.id === args.casoId
                ? {
                    ...c,
                    prediccion_original: c.prediccion_original || c.prediccion || null,
                    prediccion: { ...datos },
                    comentario_usuario: String(args.comentarioUsuario || "").trim(),
                    estado: listo ? "por_revisar" : "falta_info",
                    posible_falta_info: !listo,
                    pregunta_falta_info: listo ? "" : c.pregunta_falta_info || "",
                    campos_dudosos: listo ? [] : c.campos_dudosos || [],
                  }
                : c
            ),
          };
          return loteMasivoMock;
        }
        case "cmd_enviar_caso_masivo": {
          window.__LOKUS_TEST_CALLS__.masivoEnviar.push(args);
          if (args.casoId === "c-media" && !args.permitirDuplicado) {
            throw (
              "POSIBLE_DUPLICADO:" +
              JSON.stringify({
                numero: 1,
                radicado: "200016001075202600001 JUAN PEREZ",
                fecha: "10/10/2026",
                hora: "14:30",
                tipo: "Audiencia de juicio oral",
                juzgado: "Juzgado 1 Penal",
              })
            );
          }
          registrosSheetCount += 1;
          const com = String(args.comentarioUsuario || "").trim();
          loteMasivoMock = {
            ...loteMasivoMock,
            ediciones_desde_ultima_reevaluacion: loteMasivoMock.ediciones_desde_ultima_reevaluacion + (com ? 1 : 0),
            casos: loteMasivoMock.casos.map((c) =>
              c.id === args.casoId
                ? {
                    ...c,
                    estado: "enviado",
                    prediccion: args.datosFinales,
                    comentario_usuario: com || c.comentario_usuario || "",
                    huella_excel: `h-${c.id}`,
                  }
                : c
            ),
          };
          return {
            lote: loteMasivoMock,
            totales: {
              num_registros: registrosSheetCount,
              total_si: registrosSheetCount,
              total_no: 0,
              totales_motivos: [0, 0, 0, 0, 0, 0, 0, 0],
            },
            capacidad: {
              registros_actuales: registrosSheetCount,
              capacidad_maxima: 100,
              disponibles: 100 - registrosSheetCount,
            },
          };
        }
        case "cmd_rechazar_caso_masivo": {
          window.__LOKUS_TEST_CALLS__.masivoRechazar.push(args);
          const rechazado = loteMasivoMock.casos.find((c) => c.id === args.casoId);
          const numRechazado = rechazado ? Number(rechazado.indice) + 1 : -1;
          loteMasivoMock = {
            ...loteMasivoMock,
            ediciones_desde_ultima_reevaluacion: loteMasivoMock.ediciones_desde_ultima_reevaluacion + 1,
            casos: loteMasivoMock.casos.map((c) => {
              if (c.id === args.casoId) return { ...c, estado: "descartado" };
              if (
                c.posible_duplicado &&
                Number(c.posible_duplicado.fila_excel || 0) === 0 &&
                Number(c.posible_duplicado.numero || 0) === numRechazado
              ) {
                return {
                  ...c,
                  posible_duplicado: null,
                  razones_incertidumbre: (c.razones_incertidumbre || []).filter(
                    (r) => r !== "Posible duplicado detectado en la planilla o en el lote."
                  ),
                };
              }
              return c;
            }),
          };
          return loteMasivoMock;
        }
        case "cmd_confirmar_duplicado_masivo": {
          window.__LOKUS_TEST_CALLS__.masivoConfirmarDuplicado.push(args);
          const com = String(args.comentarioUsuario || "").trim();
          const confirmado = loteMasivoMock.casos.find((c) => c.id === args.casoId);
          const numConfirmado = confirmado ? Number(confirmado.indice) + 1 : -1;
          loteMasivoMock = {
            ...loteMasivoMock,
            ediciones_desde_ultima_reevaluacion:
              loteMasivoMock.ediciones_desde_ultima_reevaluacion + (com ? 1 : 0),
            casos: loteMasivoMock.casos.map((c) => {
              if (c.id === args.casoId) {
                return {
                  ...c,
                  estado: "descartado_duplicado",
                  comentario_usuario: com || c.comentario_usuario || "",
                };
              }
              if (
                c.posible_duplicado &&
                Number(c.posible_duplicado.fila_excel || 0) === 0 &&
                Number(c.posible_duplicado.numero || 0) === numConfirmado
              ) {
                return {
                  ...c,
                  posible_duplicado: null,
                  razones_incertidumbre: (c.razones_incertidumbre || []).filter(
                    (r) => r !== "Posible duplicado detectado en la planilla o en el lote."
                  ),
                };
              }
              return c;
            }),
          };
          return loteMasivoMock;
        }
        case "cmd_descartar_no_audiencia_masivo": {
          window.__LOKUS_TEST_CALLS__.masivoNoAudiencia.push(args);
          const com = String(args.comentarioUsuario || "").trim();
          const descartado = loteMasivoMock.casos.find((c) => c.id === args.casoId);
          const numDesc = descartado ? Number(descartado.indice) + 1 : -1;
          loteMasivoMock = {
            ...loteMasivoMock,
            ediciones_desde_ultima_reevaluacion:
              loteMasivoMock.ediciones_desde_ultima_reevaluacion + (com ? 1 : 0),
            casos: loteMasivoMock.casos.map((c) => {
              if (c.id === args.casoId) {
                return {
                  ...c,
                  estado: "descartado_no_audiencia",
                  comentario_usuario: com || c.comentario_usuario || "",
                };
              }
              if (
                c.posible_duplicado &&
                Number(c.posible_duplicado.fila_excel || 0) === 0 &&
                Number(c.posible_duplicado.numero || 0) === numDesc
              ) {
                return {
                  ...c,
                  posible_duplicado: null,
                  razones_incertidumbre: (c.razones_incertidumbre || []).filter(
                    (r) => r !== "Posible duplicado detectado en la planilla o en el lote."
                  ),
                };
              }
              return c;
            }),
          };
          return loteMasivoMock;
        }
        case "cmd_editar_recien_enviado_masivo": {
          window.__LOKUS_TEST_CALLS__.masivoEditarEnviado.push(args);
          loteMasivoMock = {
            ...loteMasivoMock,
            casos: loteMasivoMock.casos.map((c) =>
              c.id === args.casoId
                ? {
                    ...c,
                    prediccion: args.datosFinales,
                    comentario_usuario: args.comentarioUsuario || c.comentario_usuario || "",
                  }
                : c
            ),
          };
          return {
            lote: loteMasivoMock,
            totales: {
              num_registros: registrosSheetCount,
              total_si: registrosSheetCount,
              total_no: 0,
              totales_motivos: [0, 0, 0, 0, 0, 0, 0, 0],
            },
            capacidad: {
              registros_actuales: registrosSheetCount,
              capacidad_maxima: 100,
              disponibles: 100 - registrosSheetCount,
            },
          };
        }
        case "cmd_deshacer_envio_masivo": {
          window.__LOKUS_TEST_CALLS__.masivoDeshacer.push(args);
          registrosSheetCount = Math.max(0, registrosSheetCount - 1);
          loteMasivoMock = {
            ...loteMasivoMock,
            casos: loteMasivoMock.casos.map((c) =>
              c.id === args.casoId ? { ...c, estado: "por_revisar", huella_excel: null } : c
            ),
          };
          return {
            lote: loteMasivoMock,
            totales: {
              num_registros: registrosSheetCount,
              total_si: registrosSheetCount,
              total_no: 0,
              totales_motivos: [0, 0, 0, 0, 0, 0, 0, 0],
            },
            capacidad: {
              registros_actuales: registrosSheetCount,
              capacidad_maxima: 100,
              disponibles: 100 - registrosSheetCount,
            },
          };
        }
        case "cmd_reevaluar_pendientes_masivo":
          window.__LOKUS_TEST_CALLS__.masivoReevaluar.push(args);
          loteMasivoMock = {
            ...loteMasivoMock,
            ediciones_desde_ultima_reevaluacion: 0,
          };
          return loteMasivoMock;
        case "cmd_limpiar_lote_masivo":
          loteMasivoMock = null;
          return null;
        case "cmd_verificar_actualizacion":
          return (
            opts?.actualizacionDisponible ?? {
              version_actual: "6.1.0",
              version_disponible: "6.1.0",
              hay_actualizacion: false,
              notas: "",
              url_release: "https://github.com/Trsitamskull/Lokus/releases/latest",
              apk_url: null,
              apk_nombre: null,
              apk_sha256: null,
              plataforma: "linux",
              repo_fedora_configurado: true,
              tiene_tienda_linux: true,
              comando_actualizacion_linux: "sudo dnf upgrade --refresh",
            }
          );
        case "cmd_abrir_tienda_actualizaciones_linux":
          window.__LOKUS_TEST_CALLS__.abrirTiendaLinux += 1;
          return "Abriendo GNOME Software en la sección de actualizaciones...";
        case "cmd_abrir_url_actualizacion":
          window.__LOKUS_TEST_CALLS__.abrirUrlActualizacion.push(args.url);
          return null;
        case "cmd_descargar_apk_actualizacion":
          window.__LOKUS_TEST_CALLS__.descargarApkActualizacion.push(args);
          return args.nombreArchivo;
        default:
          return null;
      }
    },
    transformCallback: () => 0,
  };
}

test.describe("Lokus UI smoke checks", () => {
  test("menú contextual en carpetas, plegado activo, selector de defensores y temas", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit);
    await page.goto("/");

    const carpeta2026Row = page.locator('[data-context-folder="2026"]');
    await expect(carpeta2026Row).toBeVisible();

    // Sin barra flotante de botones en filas de carpeta
    await expect(carpeta2026Row.locator(".file-row-actions")).toHaveCount(0);

    // Desactiva el menú contextual nativo dentro de .sidebar-files
    const defaultPrevented = await page.evaluate(() => {
      const target = document.querySelector(".sidebar-files");
      const ev = new MouseEvent("contextmenu", {
        bubbles: true,
        cancelable: true,
        clientX: 40,
        clientY: 200,
      });
      target.dispatchEvent(ev);
      return ev.defaultPrevented;
    });
    expect(defaultPrevented).toBe(true);

    // Clic derecho estilo Linux/WebKitGTK (pointerdown -> contextmenu -> pointerup)
    // no debe cerrarse al soltar el botón derecho
    const box = await carpeta2026Row.boundingBox();
    await page.mouse.move(box.x + 24, box.y + box.height / 2);
    await page.mouse.down({ button: "right" });
    await page.evaluate(
      ({ x, y }) => {
        const btn = document.querySelector('[data-context-folder="2026"] .sidebar-folder-btn');
        btn.dispatchEvent(
          new MouseEvent("contextmenu", {
            bubbles: true,
            cancelable: true,
            button: 2,
            clientX: x,
            clientY: y,
          })
        );
      },
      { x: box.x + 24, y: box.y + box.height / 2 }
    );
    await page.mouse.up({ button: "right" });

    const ctxMenu = page.locator(".folder-context-menu");
    await expect(ctxMenu).toBeVisible();
    await expect(ctxMenu.getByRole("button", { name: "Nueva planilla aquí" })).toBeVisible();
    await expect(ctxMenu.getByRole("button", { name: "Nueva subcarpeta" })).toBeVisible();
    await expect(ctxMenu.getByRole("button", { name: "Cambiar color" })).toBeVisible();
    await expect(ctxMenu.getByRole("button", { name: "Renombrar o mover" })).toBeVisible();
    await expect(ctxMenu.getByRole("button", { name: "Eliminar carpeta" })).toBeVisible();

    // Escape cierra el menú contextual
    await page.keyboard.press("Escape");
    await expect(ctxMenu).toBeHidden();

    // Abrir "Nueva planilla aquí" desde el menú contextual y validar lista de defensores
    await carpeta2026Row.click({ button: "right" });
    await ctxMenu.getByRole("button", { name: "Nueva planilla aquí" }).click();
    await expect(page.getByRole("heading", { name: "Nuevo archivo de audiencias" })).toBeVisible();
    await page.getByRole("button", { name: "Mostrar opciones guardadas" }).click();
    await expect(page.getByRole("option", { name: "Dra. Laura Gómez" })).toBeVisible();
    await page.keyboard.press("Escape");
    await page.getByRole("button", { name: "Cancelar" }).click();

    // Archivo Excel tampoco muestra barra flotante; abre menú contextual con clic derecho
    const archivoRow = page.locator('[data-context-file="2026/Enero/audiencias_enero.xlsx"]');
    await expect(archivoRow).toBeVisible();
    await expect(archivoRow.locator(".file-row-actions")).toHaveCount(0);
    await archivoRow.click({ button: "right" });
    await expect(ctxMenu).toBeVisible();
    await expect(ctxMenu.getByRole("button", { name: "Editar o renombrar planilla" })).toBeVisible();
    await expect(ctxMenu.getByRole("button", { name: "Mover a otra carpeta" })).toBeVisible();
    await expect(ctxMenu.getByRole("button", { name: "Asignar o editar defensor" })).toBeVisible();
    await expect(ctxMenu.getByRole("button", { name: "Historial de respaldos" })).toBeVisible();
    await expect(ctxMenu.getByRole("button", { name: "Exportar copia a Descargas" })).toBeVisible();
    await expect(ctxMenu.getByRole("button", { name: "Eliminar planilla" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(ctxMenu).toBeHidden();

    // Plegar una carpeta aunque contenga la planilla activa
    const carpetaBtn = carpeta2026Row.locator(".sidebar-folder-btn");
    await expect(carpetaBtn).toHaveAttribute("aria-expanded", "true");
    await carpetaBtn.click();
    await expect(carpetaBtn).toHaveAttribute("aria-expanded", "false");
    await expect(carpeta2026Row.locator(".folder-active-dot")).toBeVisible();

    // Colapsar y expandir barra lateral en escritorio con botón visible y Ctrl+B
    const medirTopbar = async () =>
      page.evaluate(() => {
        const nav = document.querySelector(".topbar-nav")?.getBoundingClientRect();
        const sb = document.querySelector(".sidebar-toggle-btn")?.getBoundingClientRect();
        const right = document.querySelector(".header-right")?.getBoundingClientRect();
        const widths = Array.from(document.querySelectorAll(".topbar-tab")).map(
          (el) => el.getBoundingClientRect().width
        );
        return {
          navWidth: nav?.width ?? 0,
          gapLeft: (nav?.left ?? 0) - (sb?.right ?? 0),
          gapRight: (right?.left ?? 0) - (nav?.right ?? 0),
          widthSpread: Math.max(...widths) - Math.min(...widths),
        };
      });

    const topbarAbierto = await medirTopbar();
    expect(topbarAbierto.widthSpread).toBeLessThanOrEqual(1.5);
    expect(topbarAbierto.gapLeft).toBeGreaterThanOrEqual(0);
    expect(topbarAbierto.gapLeft).toBeLessThanOrEqual(16);
    expect(topbarAbierto.gapRight).toBeGreaterThanOrEqual(0);
    expect(topbarAbierto.gapRight).toBeLessThanOrEqual(16);

    const toggleSidebarBtn = page.locator(".sidebar-toggle-btn");
    await expect(toggleSidebarBtn).toHaveAttribute("aria-expanded", "true");
    await toggleSidebarBtn.click();
    await expect(page.locator(".desktop-frame")).toHaveClass(/sidebar-collapsed/);
    await expect(toggleSidebarBtn).toHaveAttribute("aria-expanded", "false");

    await expect
      .poll(async () => (await medirTopbar()).navWidth - topbarAbierto.navWidth)
      .toBeGreaterThan(150);
    const topbarCerrado = await medirTopbar();
    expect(topbarCerrado.widthSpread).toBeLessThanOrEqual(1.5);
    expect(topbarCerrado.gapLeft).toBeGreaterThanOrEqual(0);
    expect(topbarCerrado.gapLeft).toBeLessThanOrEqual(16);
    expect(topbarCerrado.gapRight).toBeGreaterThanOrEqual(0);
    expect(topbarCerrado.gapRight).toBeLessThanOrEqual(16);

    await page.keyboard.press("Control+b");
    await expect(page.locator(".desktop-frame")).not.toHaveClass(/sidebar-collapsed/);
    await expect
      .poll(async () => Math.abs((await medirTopbar()).navWidth - topbarAbierto.navWidth))
      .toBeLessThan(2);

    // Acceso directo al defensor desde .active-doc-bar y botón Configuración de IA en .header-right
    await expect(page.getByRole("button", { name: "Configurar modelo de IA" })).toHaveCount(0);
    const configIaTopBtn = page.locator(".header-right").getByRole("button", { name: "Configuración de IA" });
    await expect(configIaTopBtn).toBeVisible();
    await configIaTopBtn.click();
    await expect(
      page.getByRole("heading", { level: 2, name: "Inteligencia Artificial y Aprendizaje" })
    ).toBeVisible();
    await page.keyboard.press("Escape");

    await page.locator(".active-doc-defensor-btn").click();
    await expect(page.getByRole("heading", { name: "Defensor Público de la planilla" })).toBeVisible();
    await page.keyboard.press("Escape");

    // Validación 12h (límites 01..12 y 00..59), AM/PM, flechas ↑/↓/←/→ y presets en Hora
    const horaInput = page.locator("#hora");
    const minutoInput = page.locator("#minuto");
    await horaInput.fill("15");
    await expect(horaInput).toHaveValue("12");
    await horaInput.fill("00");
    await expect(horaInput).toHaveValue("01");
    await minutoInput.fill("75");
    await expect(minutoInput).toHaveValue("59");
    await minutoInput.fill("00");
    await expect(minutoInput).toHaveValue("00");

    // Flechas ↑/↓ envuelven 01↔12 en hora y 00↔59 en minutos
    await horaInput.focus();
    await page.keyboard.press("ArrowDown");
    await expect(horaInput).toHaveValue("12");
    await page.keyboard.press("ArrowUp");
    await expect(horaInput).toHaveValue("01");
    await minutoInput.focus();
    await page.keyboard.press("ArrowDown");
    await expect(minutoInput).toHaveValue("59");
    await page.keyboard.press("ArrowUp");
    await expect(minutoInput).toHaveValue("00");

    // Minutos sin hora muestra error al perder foco de la caja
    await horaInput.fill("");
    await minutoInput.fill("30");
    await page.locator("#radicado").focus();
    await expect(page.locator("#hora-error-msg")).toContainText(
      "Indica la hora (01 a 12) junto con los minutos."
    );
    await horaInput.fill("02");
    await minutoInput.fill("30");
    await expect(page.locator("#hora-error-msg")).toHaveCount(0);

    // Navegación con flechas ←/→ entre HH, MM y AM/PM
    await horaInput.focus();
    await page.evaluate(() => {
      const h = document.getElementById("hora");
      h.setSelectionRange(h.value.length, h.value.length);
    });
    await page.keyboard.press("ArrowRight");
    await expect(minutoInput).toBeFocused();
    await page.keyboard.press("ArrowLeft");
    await expect(horaInput).toBeFocused();
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("ArrowRight");
    const amBtn = page.locator(".time-meridiem-btn", { hasText: "AM" });
    const pmBtn = page.locator(".time-meridiem-btn", { hasText: "PM" });
    await expect(amBtn).toBeFocused();
    await page.keyboard.press("ArrowRight");
    await expect(pmBtn).toBeFocused();
    await pmBtn.click();
    await expect(pmBtn).toHaveAttribute("aria-pressed", "true");
    // 6 accesos rápidos de hora en fila única debajo de HH:MM AM/PM
    const presetBtns = page.locator(".time-presets .preset-btn");
    await expect(presetBtns).toHaveCount(6);
    await expect(presetBtns).toHaveText([
      "7:30 AM",
      "8:00 AM",
      "9:00 AM",
      "10:00 AM",
      "2:00 PM",
      "3:00 PM",
    ]);
    const presetLayout = await page.evaluate(() => {
      const container = document.querySelector(".time-presets");
      const btns = Array.from(document.querySelectorAll(".time-presets .preset-btn"));
      const tops = btns.map((b) => Math.round(b.getBoundingClientRect().top));
      const anyClipped = btns.some((b) => b.scrollWidth > b.clientWidth + 1);
      const minEl = document.getElementById("minuto");
      const merEl = document.querySelector(".time-meridiem-group");
      const meridiemGap =
        merEl.getBoundingClientRect().left - minEl.getBoundingClientRect().right;
      return {
        rowSpread: Math.max(...tops) - Math.min(...tops),
        containerOverflow: container.scrollWidth > container.clientWidth + 1,
        anyClipped,
        meridiemGap,
      };
    });
    expect(presetLayout.rowSpread).toBeLessThan(2);
    expect(presetLayout.containerOverflow).toBe(false);
    expect(presetLayout.anyClipped).toBe(false);
    expect(presetLayout.meridiemGap).toBeGreaterThanOrEqual(0);
    expect(presetLayout.meridiemGap).toBeLessThanOrEqual(16);

    await page.locator(".time-presets .preset-btn", { hasText: "9:00 AM" }).click();
    await expect(horaInput).toHaveValue("09");
    await expect(minutoInput).toHaveValue("00");
    await expect(amBtn).toHaveAttribute("aria-pressed", "true");

    await page.locator(".time-presets .preset-btn", { hasText: "3:00 PM" }).click();
    await expect(horaInput).toHaveValue("03");
    await expect(minutoInput).toHaveValue("00");
    await expect(pmBtn).toHaveAttribute("aria-pressed", "true");

    await page.locator(".time-presets .preset-btn", { hasText: "8:00 AM" }).click();
    await expect(horaInput).toHaveValue("08");
    await expect(minutoInput).toHaveValue("00");
    await expect(amBtn).toHaveAttribute("aria-pressed", "true");

    // Botón compartir unificado (badge de novedades y limpieza tras exportar)
    const shareBtn = page.getByRole("button", {
      name: "Compartir uso de catálogos y aprendizaje IA",
    });
    await expect(shareBtn).toHaveAttribute("title", /5 audiencias/);
    await expect(shareBtn.locator(".share-badge")).toHaveText("3");
    await shareBtn.click();
    await expect(shareBtn.locator(".share-badge")).toHaveCount(0);
    await expect(page.locator(".toast")).toContainText("Uso de catálogos y aprendizaje exportados");

    // Navegación por rueda del ratón y rejillas 4x3 de mes y año en DatePickerInput
    const fechaInput = page.locator("#fecha");
    await fechaInput.fill("18/01/2026");
    const calPopover = page.locator(".calendar-popover");
    await expect(calPopover).toBeVisible();
    const mesBtn = calPopover.locator(".calendar-select-trigger").first();
    const anioBtn = calPopover.locator(".calendar-select-trigger.is-year");
    await expect(mesBtn).toContainText("Enero");
    await expect(anioBtn).toContainText("2026");
    await mesBtn.hover();
    await page.mouse.wheel(0, 100);
    await expect(mesBtn).toContainText("Febrero");
    await mesBtn.hover();
    await page.mouse.wheel(0, -100);
    await expect(mesBtn).toContainText("Enero");
    await anioBtn.hover();
    await page.mouse.wheel(0, 100);
    await expect(anioBtn).toContainText("2027");

    // Rejilla 4x3 de meses
    await mesBtn.click();
    const monthsMatrix = calPopover.locator(".calendar-months-matrix");
    await expect(monthsMatrix).toBeVisible();
    await expect(monthsMatrix.locator(".calendar-cell-btn")).toHaveCount(12);
    await monthsMatrix.getByRole("button", { name: "Marzo" }).click();
    await expect(mesBtn).toContainText("Marzo");
    await expect(calPopover.locator(".calendar-grid")).toBeVisible();

    // Rejilla 4x3 paginada de años (2018-2050)
    await anioBtn.click();
    const yearsMatrix = calPopover.locator(".calendar-years-matrix");
    await expect(yearsMatrix).toBeVisible();
    await expect(calPopover.locator(".calendar-subview-label")).toContainText("2018 – 2029");
    await calPopover.getByRole("button", { name: "Años siguientes" }).click();
    await expect(calPopover.locator(".calendar-subview-label")).toContainText("2030 – 2041");
    await yearsMatrix.getByRole("button", { name: "2030" }).click();
    await expect(anioBtn).toContainText("2030");
    await expect(calPopover.locator(".calendar-grid")).toBeVisible();

    await fechaInput.focus();
    await page.keyboard.press("Escape");
    await expect(calPopover).toBeHidden();

    // Verificar encabezado <h1> en vista Registros
    await page.getByRole("tab", { name: /Registros/ }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Registros de la Planilla" })).toBeVisible();

    // Verificar modal IA y pestaña Aprendizaje y memoria
    await page.locator(".ai-config-trigger").click();
    await expect(
      page.getByRole("heading", { level: 2, name: "Inteligencia Artificial y Aprendizaje" })
    ).toBeVisible();
    await expect(page.locator(".ia-status-banner")).toContainText("Sin clave API");
    await page.getByRole("tab", { name: /Aprendizaje y memoria/i }).click();
    await expect(page.getByRole("heading", { level: 3, name: "Enséñale una instrucción a la IA" })).toBeVisible();
    await expect(page.getByRole("heading", { level: 3, name: /Reglas y ajustes activos/i })).toBeVisible();
    await expect(page.locator(".ia-kpi-strip")).toContainText("86%");
    await expect(page.locator(".ia-kpi-strip")).toContainText("Perfiles de defensores");
    await expect(page.locator(".ia-kpi-strip")).toContainText("14 conexiones de juzgados");

    await page.locator("summary.ia-perf-summary").click();
    await expect(page.getByRole("heading", { level: 3, name: "Precisión por campo" })).toBeVisible();
    await expect(page.getByRole("heading", { level: 3, name: "Modelos evaluados" })).toBeVisible();
    const tablaCampos = page.locator(".ia-diag-table");
    await expect(tablaCampos).toContainText("Realizada (SI/NO)");
    await expect(tablaCampos.locator(".ia-diag-pill.is-ok")).toContainText("Confiable");
    await expect(tablaCampos.locator(".ia-diag-pill.is-warn")).toContainText("Mejorable");
    await expect(tablaCampos).toContainText("Hora");
    await expect(tablaCampos.locator(".ia-diag-pill.is-neutral")).toContainText("Sin datos");
    await expect(tablaCampos).toContainText("—");

    await page.locator("summary.ia-tech-summary").click();
    await expect(
      page.getByRole("heading", { level: 3, name: "Anulación manual de campos en Masivos (opcional)" })
    ).toBeVisible();
    await expect(page.locator(".ia-completeness-list")).toContainText("Presente en el 96% de tus casos");
    await expect(
      page
        .locator(".ia-advanced-details .ia-diag-section")
        .filter({ hasText: "Reglas internas en memoria" })
        .locator(".ia-diag-rules-list")
    ).toContainText("CTO");
    await expect(page.getByRole("button", { name: "Consolidar perfil del defensor" })).toBeDisabled();
    await expect(page.getByRole("button", { name: "Consolidar reglas generales" })).toBeDisabled();
    await expect(page.getByRole("button", { name: /^Recargar/i })).toBeEnabled();
    await page.getByRole("button", { name: "Cancelar" }).click();

    // Cambio de tema y verificación de no desbordamiento horizontal en tema claro
    await toggleSidebarBtn.click();
    await page.keyboard.press("Control+b");
    await page.getByRole("button", { name: "Cambiar tema" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
    await page.getByRole("tab", { name: /Nueva Audiencia/ }).click();
    const lightCheck = await page.evaluate(() => {
      const docOverflow =
        document.documentElement.scrollWidth > document.documentElement.clientWidth;
      const btns = Array.from(document.querySelectorAll(".time-presets .preset-btn"));
      const tops = btns.map((b) => Math.round(b.getBoundingClientRect().top));
      return {
        docOverflow,
        rowSpread: Math.max(...tops) - Math.min(...tops),
      };
    });
    expect(lightCheck.docOverflow).toBe(false);
    expect(lightCheck.rowSpread).toBeLessThan(2);
    expect(errors).toEqual([]);
  });

  test("autocompletado IA empata sin tildes ni mayúsculas con el catálogo y resalta 3:00 PM", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    const iaTextarea = page.locator("#ia-inline-textarea");
    await expect(iaTextarea).toBeVisible();
    await iaTextarea.fill(
      "Audiencia de imputacion ante juzgado 1 promiscuo municipal de agustin codazzi a las 3 pm"
    );
    await page.getByRole("button", { name: /Autocompletar con IA/i }).click();

    // Verifica que el autocompletado con IA recibe el defensor activo de la planilla
    const iaCalls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.autocompletarIa);
    expect(iaCalls.length).toBe(1);
    expect(iaCalls[0].defensor).toBe("Dra. Laura Gómez");

    await expect(page.locator("#tipo-audiencia")).toContainText("Audiencia de imputación");
    await expect(page.locator("#tipo-otra")).toHaveCount(0);
    await expect(page.locator("#juzgado")).toContainText(
      "Juzgado 1 Promiscuo Municipal de Agustín Codazzi"
    );
    await expect(page.locator("#juzgado-otra")).toHaveCount(0);
    await expect(
      page.locator(".time-presets .preset-btn", { hasText: "3:00 PM" })
    ).toHaveAttribute("aria-pressed", "true");

    // Verificar diseño en ventana estrecha (3x2 en accesos rápidos sin desbordamiento ni recortes en todos los anchos)
    for (const width of [1280, 1024, 980, 960, 720, 670, 580, 480]) {
      await page.setViewportSize({ width, height: 820 });
      const layout = await page.evaluate(() => {
        const docOverflow =
          document.documentElement.scrollWidth > document.documentElement.clientWidth;
        const container = document.querySelector(".time-presets");
        const btns = Array.from(document.querySelectorAll(".time-presets .preset-btn"));
        const anyClipped = btns.some((b) => b.scrollWidth > b.clientWidth + 1);
        const containerOverflow = container.scrollWidth > container.clientWidth + 1;
        return { docOverflow, anyClipped, containerOverflow };
      });
      expect(layout.docOverflow, `docOverflow at ${width}px`).toBe(false);
      expect(layout.anyClipped, `anyClipped at ${width}px`).toBe(false);
      expect(layout.containerOverflow, `containerOverflow at ${width}px`).toBe(false);
    }

    // Probar alta unificada desde "Otra" + botón + (sin pie "Agregar nuevo") y variante sin tilde
    await page.setViewportSize({ width: 1280, height: 820 });
    await page.locator("#tipo-audiencia").click();
    await expect(page.locator(".custom-select-add-trigger")).toHaveCount(0);
    await page.getByRole("option", { name: /Otra/i }).click();
    await page.locator("#tipo-otra").fill("Audiencia de imputacion");
    await page.getByRole("button", { name: "Guardar tipo de audiencia en la lista" }).click();
    await expect(page.locator("#tipo-audiencia")).toContainText("Audiencia de imputación");
    await expect(page.locator(".toast")).toContainText("ya existe en los tipos de audiencia");

    await page.locator("#juzgado").click();
    await expect(page.locator(".custom-select-add-trigger")).toHaveCount(0);
    await page.getByRole("option", { name: /Otra/i }).click();
    await page
      .locator("#juzgado-otra")
      .fill("Tribunal Superior del Distrito Judicial de Valledupar Sala Penal");
    await page.getByRole("button", { name: "Guardar juzgado en la lista" }).click();
    await expect(page.locator("#juzgado")).toContainText(
      "Tribunal Superior del Distrito Judicial de Valledupar - Sala Penal"
    );
    await expect(page.locator(".toast")).toContainText("ya existe en la lista de juzgados");

    // Agregar juzgado nuevo real desde "Otra" y luego eliminarlo de la lista
    await page.locator("#juzgado").click();
    await page.getByRole("option", { name: /Otra/i }).click();
    await page.locator("#juzgado-otra").fill("Juzgado 2 Penal");
    await page.getByRole("button", { name: "Guardar juzgado en la lista" }).click();
    await expect(page.locator("#juzgado")).toContainText("Juzgado 2 Penal");
    await expect(page.locator(".toast")).toContainText("agregado a la lista de juzgados");

    await page.locator("#juzgado").click();
    await page.getByRole("button", { name: "Eliminar Juzgado 2 Penal" }).click();
    await expect(page.locator("#juzgado")).toContainText("Sin especificar");

    // El desplegable de juzgados sigue abierto tras eliminar: seleccionar un juzgado y guardar para
    // verificar que cmd_registrar_resultado_ia recibe el defensor activo de la planilla
    await page
      .getByRole("option", { name: "Juzgado 1 Promiscuo Municipal de Agustín Codazzi" })
      .click();
    await page.getByRole("button", { name: "Registrar audiencia" }).click();
    await expect
      .poll(async () =>
        page.evaluate(() => window.__LOKUS_TEST_CALLS__.registrarResultadoIa.length)
      )
      .toBe(1);
    const regCalls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.registrarResultadoIa);
    expect(regCalls[0].defensor).toBe("Dra. Laura Gómez");

    expect(errors).toEqual([]);
  });

  test("defensor obligatorio al crear planilla y aviso discreto en planilla antigua sin defensor", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, { sinDefensor: true, configured: true });
    await page.goto("/");

    // 1) Planilla antigua sin defensor muestra aviso discreto en .active-doc-bar en ambos temas sin desbordar
    const emptyDefBtn = page.locator(".active-doc-defensor-btn.is-empty");
    await expect(emptyDefBtn).toBeVisible();
    await expect(emptyDefBtn).toContainText("Sin defensor (perfil general)");

    // Autocompletar con IA en planilla antigua sin defensor envía defensor: null (usa Cuaderno General)
    await page.locator("#ia-inline-textarea").fill("Audiencia preliminar en J04");
    await page.getByRole("button", { name: /Autocompletar con IA/i }).click();
    const iaLegacy = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.autocompletarIa);
    expect(iaLegacy.length).toBe(1);
    expect(iaLegacy[0].defensor).toBeNull();

    for (const theme of ["dark", "light"]) {
      if (theme === "light") {
        await page.getByRole("button", { name: "Cambiar tema" }).click();
        await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
      }
      const overflow = await page.evaluate(
        () => document.documentElement.scrollWidth > document.documentElement.clientWidth
      );
      expect(overflow, `overflow en tema ${theme}`).toBe(false);
    }

    // 2) Clic en el aviso abre el modal y permite asignar un defensor en 1 clic, retirando el aviso
    await emptyDefBtn.click();
    await expect(page.getByRole("heading", { name: "Defensor Público de la planilla" })).toBeVisible();
    await page
      .locator(".defensor-row", { hasText: "Dr. Carlos Mendoza" })
      .getByRole("button", { name: "Usar en planilla" })
      .click();
    await page.keyboard.press("Escape");
    await expect(page.locator(".active-doc-defensor-btn")).toContainText("Dr. Carlos Mendoza");
    await expect(page.locator(".active-doc-defensor-btn.is-empty")).toHaveCount(0);

    // 3) Modal "Nuevo archivo de audiencias" exige defensor obligatorio y no ofrece opción vacía
    const carpeta2026Row = page.locator('[data-context-folder="2026"]');
    await carpeta2026Row.click({ button: "right" });
    await page.locator(".folder-context-menu").getByRole("button", { name: "Nueva planilla aquí" }).click();
    await expect(page.getByRole("heading", { name: "Nuevo archivo de audiencias" })).toBeVisible();

    await page.getByRole("button", { name: "Mostrar opciones guardadas" }).click();
    await expect(page.getByRole("option", { name: "Dra. Laura Gómez" })).toBeVisible();
    await expect(page.getByRole("option", { name: /Dejar sin defensor/i })).toHaveCount(0);
    await page.keyboard.press("Escape");

    // Intentar crear solo con nombre y sin defensor -> bloquea y muestra alerta
    await page.locator("#nuevo-archivo-input").fill("audiencias_febrero");
    await page.getByRole("button", { name: "Crear archivo" }).click();
    await expect(page.locator("#nuevo-archivo-defensor-error")).toContainText(
      "Debes asignar un Defensor Público"
    );
    const llamadasAntes = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.crearArchivo.length);
    expect(llamadasAntes).toBe(0);

    // Completar el defensor y crear -> invoca cmd_crear_archivo y muestra el defensor en la barra activa
    await page.locator("#nuevo-archivo-defensor").fill("Dra. Laura Gómez");
    await page.getByRole("button", { name: "Crear archivo" }).click();
    await expect(page.getByRole("heading", { name: "Nuevo archivo de audiencias" })).toBeHidden();
    const llamadasDespues = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.crearArchivo);
    expect(llamadasDespues.length).toBe(1);
    expect(llamadasDespues[0].nombre).toBe("audiencias_febrero");
    expect(llamadasDespues[0].defensor).toBe("Dra. Laura Gómez");
    await expect(page.locator(".active-doc-defensor-btn")).toContainText("Dra. Laura Gómez");
    await expect(page.locator(".active-doc-defensor-btn.is-empty")).toHaveCount(0);

    expect(errors).toEqual([]);
  });

  test("cuadro adaptativo de aclaración, recomendación de defensores y consolidación en config_ia", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, {
      configured: true,
      extraArchivos: ["2026/Enero/audiencias_febrero.xlsx"],
      extraDefensores: ["Dr. Mario Núñez"],
    });
    await page.goto("/");

    // 1) Recomendación sin títulos (Dr./Dra.) y edición/borrado inline en desplegable de defensores
    await page.locator('[data-context-folder="2026"]').click({ button: "right" });
    await page.locator(".folder-context-menu").getByRole("button", { name: "Nueva planilla aquí" }).click();
    await expect(page.getByRole("heading", { name: "Nuevo archivo de audiencias" })).toBeVisible();
    await expect(
      page.getByText(/Recomendación: escribe el nombre completo sin títulos \(Dr\.\/Dra\.\)/i)
    ).toBeVisible();

    // Desplegable de #nuevo-archivo-defensor: editar inline y eliminar defensor guardado sin cerrar el modal
    await page.getByRole("button", { name: "Mostrar opciones guardadas" }).click();
    await page.getByRole("button", { name: "Editar Dr. Mario Núñez" }).click();
    const inlineDefInput = page.getByLabel("Nuevo nombre para Dr. Mario Núñez");
    await expect(inlineDefInput).toBeVisible();
    await inlineDefInput.fill("Mario Núñez Díaz");
    await page.locator(".autocomplete-edit-row").getByRole("button", { name: "Guardar" }).click();
    await expect(page.getByRole("option", { name: "Mario Núñez Díaz" })).toBeVisible();
    await expect(page.locator(".toast")).toContainText("Defensor renombrado a 'Mario Núñez Díaz'");
    const renCalls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.renombrarDefensor);
    expect(renCalls.length).toBe(1);
    expect(renCalls[0].actual).toBe("Dr. Mario Núñez");
    expect(renCalls[0].nuevo).toBe("Mario Núñez Díaz");

    // Verificar Escape en edición inline no cierra el modal y eliminar defensor lo retira de la lista
    await page.getByRole("button", { name: "Editar Mario Núñez Díaz" }).click();
    await expect(page.getByLabel("Nuevo nombre para Mario Núñez Díaz")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("heading", { name: "Nuevo archivo de audiencias" })).toBeVisible();
    await page.getByRole("button", { name: "Eliminar Mario Núñez Díaz" }).click();
    await expect(page.getByRole("option", { name: "Mario Núñez Díaz" })).toHaveCount(0);
    await expect(page.getByRole("heading", { name: "Nuevo archivo de audiencias" })).toBeVisible();
    await expect(page.locator(".toast")).toContainText("eliminado de los defensores guardados");
    const delCalls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.eliminarDefensor);
    expect(delCalls.length).toBe(1);
    expect(delCalls[0].nombre).toBe("Mario Núñez Díaz");

    await page.getByRole("button", { name: "Cancelar" }).click();

    await page.locator(".active-doc-defensor-btn").click();
    await expect(page.getByRole("heading", { name: "Defensor Público de la planilla" })).toBeVisible();
    await expect(
      page.getByText(/Recomendación: escribe el nombre completo sin títulos \(Dr\.\/Dra\.\)/i)
    ).toBeVisible();
    await page.keyboard.press("Escape");

    // 2) Autocompletar con IA -> corregir campo -> aparece .ia-clarify-panel con pills IA -> Usuario
    await page.locator("#ia-inline-textarea").fill(
      "Audiencia de imputacion ante juzgado 1 promiscuo municipal de agustin codazzi a las 3 pm"
    );
    await page.getByRole("button", { name: /Autocompletar con IA/i }).click();
    await page.getByRole("radio", { name: /No realizada \/ Aplazada \(NO\)/i }).click();
    await page.getByRole("radio", { name: /Fiscalía/i }).click();
    await page.getByRole("button", { name: "Registrar audiencia" }).click();

    const clarifyPanel = page.locator(".ia-clarify-panel");
    await expect(clarifyPanel).toBeVisible();
    await expect(clarifyPanel.locator("svg.ia-clarify-icon")).toBeVisible();
    await expect(clarifyPanel.locator(".ia-clarify-diff-strip")).toContainText("Realizada:");
    await expect(clarifyPanel.locator(".ia-clarify-diff-strip")).toContainText("SI → NO");
    await expect(clarifyPanel.locator(".ia-clarify-diff-strip")).toContainText("Motivo:");
    await expect(clarifyPanel.locator(".ia-clarify-diff-strip")).toContainText("vacío → Fiscalía");

    // Verificar cascada CSS: pills y chips deben aplicar estilos cálidos/elevados y no quedar sobrescritos por .ia-diag-pill / .preset-btn
    const clarifyStyles = await page.evaluate(() => {
      const root = getComputedStyle(document.documentElement);
      const pill = document.querySelector(".ia-clarify-diff-pill");
      const chip = document.querySelector(".ia-clarify-chip");
      const bgProbe = document.createElement("div");
      bgProbe.style.backgroundColor = root.getPropertyValue("--bg-elevated").trim();
      document.body.appendChild(bgProbe);
      const expectedElevated = getComputedStyle(bgProbe).backgroundColor;
      bgProbe.remove();
      return {
        pillBg: getComputedStyle(pill).backgroundColor,
        chipBg: getComputedStyle(chip).backgroundColor,
        chipFontSize: getComputedStyle(chip).fontSize,
        expectedElevated,
      };
    });
    expect(clarifyStyles.pillBg).toBe(clarifyStyles.expectedElevated);
    expect(clarifyStyles.chipBg).toBe(clarifyStyles.expectedElevated);
    expect(clarifyStyles.chipFontSize).toBe("11.5px");

    // Verificar forwarding de prediccionLocal
    const regCalls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.registrarResultadoIa);
    expect(regCalls.length).toBe(1);
    expect(regCalls[0].prediccionLocal?.realizada).toBe("SI");

    // Verificar tema oscuro y claro sin desbordamiento horizontal con .ia-clarify-panel visible
    for (const theme of ["dark", "light"]) {
      if (theme === "light") {
        await page.getByRole("button", { name: "Cambiar tema" }).click();
        await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
      }
      const overflow = await page.evaluate(
        () => document.documentElement.scrollWidth > document.documentElement.clientWidth
      );
      expect(overflow, `overflow con clarify panel en tema ${theme}`).toBe(false);
    }
    await page.getByRole("button", { name: "Cambiar tema" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");

    // Chips rápidos prellenan y "Dato externo" descarta con esDatoExterno: true
    await clarifyPanel.getByRole("button", { name: "Criterio de este defensor" }).click();
    const clarifyInput = clarifyPanel.locator("input[type='text']");
    await expect(clarifyInput).toHaveValue("Criterio habitual de este defensor: ");
    await expect(clarifyInput).toBeFocused();

    await clarifyPanel.getByRole("button", { name: "Sigla / abreviación habitual" }).click();
    await expect(clarifyInput).toHaveValue("Abreviación habitual: ");
    await expect(clarifyInput).toBeFocused();

    await clarifyPanel.getByRole("button", { name: "Dato externo (no estaba en el texto)" }).click();
    await expect(clarifyPanel).toBeHidden();
    await expect(page.locator(".toast")).toContainText("Marcado como dato externo — no se creará regla");
    const respCalls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.responderAclaracionIa);
    expect(respCalls.length).toBe(1);
    expect(respCalls[0].esDatoExterno).toBe(true);

    // 3) Reaparece con nuevo correccion_id, resetea input, se oculta al cambiar de planilla y no resucita al refrescar resumen
    await page.locator("#ia-inline-textarea").fill("Audiencia de imputacion J1 Valledupar 3 pm");
    await page.getByRole("button", { name: /Autocompletar con IA/i }).click();
    await page.getByRole("radio", { name: /No realizada \/ Aplazada \(NO\)/i }).click();
    await page.getByRole("radio", { name: /Juez/i }).click();
    await page.getByRole("button", { name: "Registrar audiencia" }).click();

    await expect(clarifyPanel).toBeVisible();
    await expect(clarifyInput).toHaveValue("");
    await page.locator('[data-context-file="2026/Enero/audiencias_febrero.xlsx"]').click();
    await expect(clarifyPanel).toBeHidden();

    // Agregar juzgado dispara cargarResumenAprendizaje(): el panel oculto no debe reaparecer
    await page.locator("#juzgado").click();
    await page.getByRole("option", { name: /Otra/i }).click();
    await page.locator("#juzgado-otra").fill("Juzgado Prueba Zombie");
    await page.getByRole("button", { name: "Guardar juzgado en la lista" }).click();
    await expect(clarifyPanel).toBeHidden();

    // 4) También se oculta si cambia el defensor de la planilla activa
    await page.locator("#ia-inline-textarea").fill("Audiencia de imputacion J2 Valledupar 3 pm");
    await page.getByRole("button", { name: /Autocompletar con IA/i }).click();
    await page.getByRole("radio", { name: /No realizada \/ Aplazada \(NO\)/i }).click();
    await page.getByRole("radio", { name: /Usuario/i }).click();
    await page.getByRole("button", { name: "Registrar audiencia" }).click();
    await expect(clarifyPanel).toBeVisible();

    await page.locator(".active-doc-defensor-btn").click();
    await page
      .locator(".defensor-row", { hasText: "Dr. Carlos Mendoza" })
      .getByRole("button", { name: "Usar en planilla" })
      .click();
    await page.keyboard.press("Escape");
    await expect(clarifyPanel).toBeHidden();

    // 4b) Si falla cmd_responder_aclaracion_ia conserva el texto; luego "Guardar regla" envía esDatoExterno: false
    await page.locator("#ia-inline-textarea").fill("Audiencia de imputacion J3 Valledupar 3 pm");
    await page.getByRole("button", { name: /Autocompletar con IA/i }).click();
    await page.getByRole("radio", { name: /No realizada \/ Aplazada \(NO\)/i }).click();
    await page.getByRole("radio", { name: /INPEC/i }).click();
    await page.getByRole("button", { name: "Registrar audiencia" }).click();
    await expect(clarifyPanel).toBeVisible();
    await clarifyPanel.getByRole("button", { name: "Criterio de este defensor" }).click();
    await clarifyInput.fill("Criterio habitual de este defensor: INPEC no trasladó");
    await page.evaluate(() => {
      window.__LOKUS_FAIL_NEXT_RESPONDER__ = true;
    });
    await clarifyPanel.getByRole("button", { name: "Guardar regla" }).click();
    await expect(clarifyPanel).toBeVisible();
    await expect(clarifyInput).toHaveValue("Criterio habitual de este defensor: INPEC no trasladó");
    await expect(page.locator(".toast")).toContainText("No se pudo guardar la aclaración");

    await clarifyPanel.getByRole("button", { name: "Guardar regla" }).click();
    await expect(clarifyPanel).toBeHidden();
    await expect(page.locator(".toast")).toContainText("Aclaración guardada en el aprendizaje de la IA");
    const respCallsManual = await page.evaluate(
      () => window.__LOKUS_TEST_CALLS__.responderAclaracionIa
    );
    expect(respCallsManual.length).toBe(2);
    expect(respCallsManual[1].esDatoExterno).toBe(false);

    // 4c) Enter en campo vacío no descarta; clic en "Omitir" invoca cmd_descartar_aclaracion_ia
    await page.locator("#ia-inline-textarea").fill("Audiencia de imputacion J4 Valledupar 3 pm");
    await page.getByRole("button", { name: /Autocompletar con IA/i }).click();
    await page.getByRole("radio", { name: /No realizada \/ Aplazada \(NO\)/i }).click();
    await page.getByRole("radio", { name: /ICBF/i }).click();
    await page.getByRole("button", { name: "Registrar audiencia" }).click();
    await expect(clarifyPanel).toBeVisible();
    await clarifyInput.focus();
    await page.keyboard.press("Enter");
    await expect(clarifyPanel).toBeVisible();
    await clarifyPanel.getByRole("button", { name: "Omitir" }).click();
    await expect(clarifyPanel).toBeHidden();
    const discardCalls = await page.evaluate(
      () => window.__LOKUS_TEST_CALLS__.descartarAclaracionIa
    );
    expect(discardCalls.length).toBe(1);

    // 5) En config_ia: 2 interruptores claros (con rollback al cancelar), toast en top-layer, KPIs, consolidación y perfiles resumidos
    await page.locator(".ai-config-trigger").click();
    await expect(page.locator(".ia-status-banner")).toContainText("Conectado");
    const chkConsolidacion = page.getByRole("checkbox", {
      name: /Organizar lo aprendido automáticamente/i,
    });
    const chkResumen = page.getByRole("checkbox", {
      name: /Recordar tu estilo al llenar audiencias/i,
    });
    await expect(chkConsolidacion).toBeVisible();
    await expect(chkConsolidacion).toBeChecked();
    await expect(chkResumen).toBeVisible();
    await expect(chkResumen).toBeChecked();

    // Cancelar sin guardar no debe conservar cambios en el estado del formulario
    await chkConsolidacion.uncheck();
    await page.getByRole("button", { name: "Cancelar" }).click();
    await page.locator(".ai-config-trigger").click();
    await expect(chkConsolidacion).toBeChecked();

    await chkResumen.uncheck();
    await page.getByRole("button", { name: "Guardar cambios" }).click();
    const savedCfg = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.guardarConfig);
    expect(savedCfg.length).toBe(1);
    expect(savedCfg[0].config.consolidacion_ia_activa).toBe(true);
    expect(savedCfg[0].config.usar_resumen_consolidado).toBe(false);

    await page.locator(".ai-config-trigger").click();
    await expect(chkResumen).not.toBeChecked();

    await page.getByRole("tab", { name: /Aprendizaje y memoria/i }).click();
    const kpiStrip = page.locator(".ia-kpi-strip");
    await expect(kpiStrip).toContainText("Resúmenes creados");
    await expect(kpiStrip).toContainText("Listo para resumir");

    await page.locator("summary.ia-tech-summary").click();
    const metricsRow = page.locator(".ia-advanced-details .ia-diag-metrics-row").last();
    await expect(metricsRow).toContainText("Presión global");
    await expect(metricsRow).toContainText("1.45");
    await expect(metricsRow).toContainText("Resp. a preguntas");

    const btnConsDef = page.getByRole("button", { name: "Consolidar perfil del defensor" });
    const btnConsGen = page.getByRole("button", { name: "Consolidar reglas generales" });
    await expect(btnConsDef).toBeEnabled();
    await expect(btnConsGen).toBeEnabled();

    await btnConsGen.click();
    const panelAprendizaje = page.locator("#ia-panel-aprendizaje");
    await expect(
      page.getByRole("heading", { level: 4, name: "Perfiles resumidos" })
    ).toBeVisible();
    await expect(panelAprendizaje).toContainText("General (todos los defensores)");
    await expect(panelAprendizaje).toContainText("Criterio transversal consolidado");
    await expect(metricsRow).toContainText("0.29");
    await expect(kpiStrip).toContainText("Memoria al día");

    // El toast debe renderizarse por encima de <dialog> abierto (Top Layer)
    const toastLocator = page.locator(".toast");
    await expect(toastLocator).toBeVisible();
    await expect(toastLocator).toContainText("Memoria general de IA consolidada");
    const toastOnTop = await page.evaluate(() => {
      const el = document.querySelector(".toast");
      if (!el) return false;
      const r = el.getBoundingClientRect();
      const topEl = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
      return Boolean(topEl && el.contains(topEl));
    });
    expect(toastOnTop).toBe(true);

    await btnConsDef.click();
    await expect(panelAprendizaje).toContainText("Dr. Carlos Mendoza");

    const consCalls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.consolidarMemoriaIa);
    expect(consCalls.length).toBe(2);
    expect(consCalls[0].ambito).toBe("*");
    expect(consCalls[1].ambito).toBe("Dr. Carlos Mendoza");

    // Verificar cero desbordamiento en diálogo config_ia en tema oscuro y claro (incluyendo token largo sin espacios)
    for (const theme of ["dark", "light"]) {
      if (theme === "light") {
        await page.getByRole("button", { name: "Cancelar" }).click();
        await page.getByRole("button", { name: "Cambiar tema" }).click();
        await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
        await page.locator(".ai-config-trigger").click();
        await page.getByRole("tab", { name: /Aprendizaje y memoria/i }).click();
        await page.locator("summary.ia-tech-summary").click();
      }
      const dlgOverflow = await page.evaluate(() => {
        const docOver = document.documentElement.scrollWidth > document.documentElement.clientWidth;
        const dlgBody = document.querySelector("dialog[open] .modal-body");
        const bodyOver = dlgBody ? dlgBody.scrollWidth > dlgBody.clientWidth + 1 : false;
        return { docOver, bodyOver };
      });
      expect(dlgOverflow.docOver, `docOverflow en config_ia (${theme})`).toBe(false);
      expect(dlgOverflow.bodyOver, `modal body overflow en config_ia (${theme})`).toBe(false);
    }

    expect(errors).toEqual([]);
  });

  test("drag & drop en árbol de planillas (carpeta expandida, raíz y reordenamiento)", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, {
      configured: true,
      extraCarpetas: ["2026/Febrero"],
      extraArchivos: ["suelta.xlsx"],
    });
    await page.goto("/");

    const sueltaBtn = page.locator('[data-context-file="suelta.xlsx"] .sidebar-file-btn');
    const eneroHijoArchivo = page.locator(
      '[data-context-file="2026/Enero/audiencias_enero.xlsx"]'
    );
    await expect(sueltaBtn).toBeVisible();
    await expect(eneroHijoArchivo).toBeVisible();

    // Salvaguardas WebView2: draggable="false", touch-action: none, user-select: none y dragstart prevenido
    const dndGuard = await page.evaluate(() => {
      const fileBtn = document.querySelector('[data-context-file="suelta.xlsx"] .sidebar-file-btn');
      const style = getComputedStyle(fileBtn);
      const ev = new Event("dragstart", { bubbles: true, cancelable: true });
      fileBtn.dispatchEvent(ev);
      return {
        draggableAttr: fileBtn.getAttribute("draggable"),
        touchAction: style.touchAction,
        userSelect: style.userSelect || style.webkitUserSelect,
        dragStartPrevented: ev.defaultPrevented,
      };
    });
    expect(dndGuard.draggableAttr).toBe("false");
    expect(dndGuard.touchAction).toBe("none");
    expect(dndGuard.userSelect).toBe("none");
    expect(dndGuard.dragStartPrevented).toBe(true);

    // 1) Arrastrar archivo raíz directamente sobre un archivo hijo dentro de carpeta expandida "2026/Enero"
    const origBox = await sueltaBtn.boundingBox();
    const hijoBox = await eneroHijoArchivo.boundingBox();
    await page.mouse.move(origBox.x + origBox.width / 2, origBox.y + origBox.height / 2);
    await page.mouse.down();
    await page.mouse.move(
      origBox.x + origBox.width / 2 + 12,
      origBox.y + origBox.height / 2,
      { steps: 4 }
    );
    await expect(page.locator(".tree-drag-ghost")).toBeVisible();
    await page.mouse.move(hijoBox.x + hijoBox.width / 2, hijoBox.y + hijoBox.height / 2, {
      steps: 8,
    });
    await expect(page.locator('[data-drop-folder="2026/Enero"].is-drop-target')).toBeVisible();
    await page.mouse.up();

    await expect
      .poll(async () => page.evaluate(() => window.__LOKUS_TEST_CALLS__.moverArchivo.length))
      .toBe(1);
    const mov1 = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.moverArchivo[0]);
    expect(mov1.nombre).toBe("suelta.xlsx");
    expect(mov1.carpetaDestino).toBe("2026/Enero");
    await expect(page.locator('[data-context-file="2026/Enero/suelta.xlsx"]')).toBeVisible();

    // 2) Arrastrar desde carpeta hacia la zona superior ".sidebar-root-dropzone" (raíz "")
    const movidaBtn = page.locator(
      '[data-context-file="2026/Enero/suelta.xlsx"] .sidebar-file-btn'
    );
    const movidaBox = await movidaBtn.boundingBox();
    await page.mouse.move(movidaBox.x + movidaBox.width / 2, movidaBox.y + movidaBox.height / 2);
    await page.mouse.down();
    await page.mouse.move(
      movidaBox.x + movidaBox.width / 2 + 12,
      movidaBox.y + movidaBox.height / 2,
      { steps: 4 }
    );
    const rootZone = page.locator(".sidebar-root-dropzone");
    await expect(rootZone).toBeVisible();
    const rootBox = await rootZone.boundingBox();
    await page.mouse.move(rootBox.x + rootBox.width / 2, rootBox.y + rootBox.height / 2, {
      steps: 6,
    });
    await page.mouse.up();

    await expect
      .poll(async () => page.evaluate(() => window.__LOKUS_TEST_CALLS__.moverArchivo.length))
      .toBe(2);
    const mov2 = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.moverArchivo[1]);
    expect(mov2.nombre).toBe("2026/Enero/suelta.xlsx");
    expect(mov2.carpetaDestino).toBe("");
    await expect(page.locator('[data-context-file="suelta.xlsx"]')).toBeVisible();

    // 3) Reordenar subcarpeta "2026/Febrero" antes de "2026/Enero"
    const eneroRow = page.locator('[data-context-folder="2026/Enero"]');
    const febreroRow = page.locator('[data-context-folder="2026/Febrero"]');
    const febBox = await febreroRow.boundingBox();
    const eneBox = await eneroRow.boundingBox();
    await page.mouse.move(febBox.x + 24, febBox.y + febBox.height / 2);
    await page.mouse.down();
    await page.mouse.move(eneBox.x + 24, eneBox.y + Math.max(2, eneBox.height * 0.14), {
      steps: 10,
    });
    await page.mouse.up();

    await expect
      .poll(async () => page.evaluate(() => window.__LOKUS_TEST_CALLS__.guardarOrdenCarpetas.length))
      .toBe(1);
    const nuevoOrden = await page.evaluate(
      () => window.__LOKUS_TEST_CALLS__.guardarOrdenCarpetas[0].orden
    );
    expect(nuevoOrden.indexOf("2026/Febrero")).toBeLessThan(nuevoOrden.indexOf("2026/Enero"));
    expect(errors).toEqual([]);
  });

  test("editar y renombrar planilla Excel y autocompletado [DEFENSOR]_[MES]_[AÑO]", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    // 1) Editar y renombrar planilla desde menú contextual del sidebar
    await page.locator('[data-context-file="2026/Enero/audiencias_enero.xlsx"]').click({
      button: "right",
    });
    await page
      .locator(".folder-context-menu")
      .getByRole("button", { name: "Editar o renombrar planilla" })
      .click();
    await expect(page.getByRole("heading", { name: "Editar planilla Excel" })).toBeVisible();

    await page.locator("#editar-archivo-nombre").fill("Laura_Renombrada");
    await page.locator("#editar-archivo-defensor").fill("Dr. Carlos Mendoza");
    await page.getByRole("button", { name: "Guardar cambios" }).click();

    await expect(page.getByRole("heading", { name: "Editar planilla Excel" })).toBeHidden();
    await expect(page.locator(".active-doc-name")).toHaveText("Laura_Renombrada.xlsx");
    await expect(page.locator(".active-doc-defensor-btn")).toContainText("Dr. Carlos Mendoza");
    await expect(
      page.locator('[data-context-file="2026/Enero/Laura_Renombrada.xlsx"]')
    ).toBeVisible();

    const renArchivoCalls = await page.evaluate(
      () => window.__LOKUS_TEST_CALLS__.renombrarArchivo
    );
    expect(renArchivoCalls.length).toBe(1);
    expect(renArchivoCalls[0]).toEqual({
      actual: "2026/Enero/audiencias_enero.xlsx",
      nuevoNombre: "Laura_Renombrada",
      carpetaDestino: "2026/Enero",
    });

    // 2) También puede editarse con el botón rápido en .active-doc-bar y reubicar a la raíz
    await page.locator(".active-doc-edit-btn").click();
    await expect(page.getByRole("heading", { name: "Editar planilla Excel" })).toBeVisible();
    await page.locator("#editar-archivo-carpeta").click();
    await page.getByRole("option", { name: "Carpeta principal (raíz)" }).click();
    await page.getByRole("button", { name: "Guardar cambios" }).click();
    await expect(page.locator('[data-context-file="Laura_Renombrada.xlsx"]')).toBeVisible();

    // 3) Autocompletado [NOMBRE_DEFENSOR]_[MES_ACTUAL]_[AÑO_ACTUAL] al crear planilla nueva
    const meses = [
      "Enero",
      "Febrero",
      "Marzo",
      "Abril",
      "Mayo",
      "Junio",
      "Julio",
      "Agosto",
      "Septiembre",
      "Octubre",
      "Noviembre",
      "Diciembre",
    ];
    const ahora = new Date();
    const mesEsperado = meses[ahora.getMonth()];
    const anioEsperado = ahora.getFullYear();

    await page.locator('[data-context-folder="2026"]').click({ button: "right" });
    await page
      .locator(".folder-context-menu")
      .getByRole("button", { name: "Nueva planilla aquí" })
      .click();
    await expect(page.getByRole("heading", { name: "Nuevo archivo de audiencias" })).toBeVisible();

    // Elegir defensor guardado rellena automáticamente [DEFENSOR]_[MES]_[AÑO]
    await page.getByRole("button", { name: "Mostrar opciones guardadas" }).click();
    await page.getByRole("option", { name: "Dra. Laura Gómez" }).click();
    const nombreInput = page.locator("#nuevo-archivo-input");
    await expect(nombreInput).toHaveValue(`Dra_Laura_Gómez_${mesEsperado}_${anioEsperado}`);

    // Si el usuario escribe manualmente un nombre propio, cambiar de defensor NO lo sobrescribe
    await nombreInput.fill("Planilla_Manual_Especial");
    await page.locator("#nuevo-archivo-defensor").fill("Dr. Carlos Mendoza");
    await expect(nombreInput).toHaveValue("Planilla_Manual_Especial");

    // Botón "Usar formato automático" vuelve a aplicar [DEFENSOR]_[MES]_[AÑO]
    await page.getByRole("button", { name: "Usar formato automático" }).click();
    const esperadoCarlos = `Dr_Carlos_Mendoza_${mesEsperado}_${anioEsperado}`;
    await expect(nombreInput).toHaveValue(esperadoCarlos);

    await page.getByRole("button", { name: "Crear archivo" }).click();
    await expect(page.getByRole("heading", { name: "Nuevo archivo de audiencias" })).toBeHidden();
    const crearCalls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.crearArchivo);
    expect(crearCalls.length).toBe(1);
    expect(crearCalls[0].nombre).toBe(esperadoCarlos);
    expect(crearCalls[0].defensor).toBe("Dr. Carlos Mendoza");
    expect(errors).toEqual([]);
  });

  test("IA en 'Otra', plantilla rápida desde catálogo base/usuario y alta unificada con +", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, {
      configured: true,
      iaCustomResponse: {
        juzgado: "Juzgado Promiscuo Municipal de La Paz",
        tipo_audiencia: "Otra",
        tipo_otra: "Audiencia de revocatoria de medida",
      },
    });
    await page.goto("/");

    await page
      .locator("#ia-inline-textarea")
      .fill("Audiencia de revocatoria de medida ante Juzgado Promiscuo de La Paz");
    await page.getByRole("button", { name: /Autocompletar con IA/i }).click();

    await expect(page.locator("#juzgado")).toContainText("Otra");
    await expect(page.locator("#juzgado-otra")).toHaveValue(
      "Juzgado Promiscuo Municipal de La Paz"
    );
    await expect(page.locator("#tipo-audiencia")).toContainText("Otra");
    await expect(page.locator("#tipo-otra")).toHaveValue("Audiencia de revocatoria de medida");
    await expect(page.locator(".otra-inline-block").first()).toContainText(
      "Solo para esta audiencia, o pulsa + para guardarlo en tu lista."
    );

    // Ya no existe pie duplicado "Agregar nuevo..." dentro del selector
    await page.locator("#juzgado").click();
    await expect(page.locator(".custom-select-add-trigger")).toHaveCount(0);
    await expect(page.locator(".custom-select-template-hint")).toBeVisible();
    await page.locator("#juzgado").click();

    // Cero desbordamiento horizontal en tema oscuro y claro con .otra-inline-block visible
    for (const theme of ["dark", "light"]) {
      if (theme === "light") {
        await page.getByRole("button", { name: "Cambiar tema" }).click();
        await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
      }
      const overflow = await page.evaluate(
        () => document.documentElement.scrollWidth > document.documentElement.clientWidth
      );
      expect(overflow, `overflow con .otra-inline-block en tema ${theme}`).toBe(false);
    }

    // Botón + junto a #juzgado-otra agrega a la lista y lo selecciona inmediatamente
    await page.getByRole("button", { name: "Guardar juzgado en la lista" }).click();
    await expect(page.locator("#juzgado")).toContainText(
      "Juzgado Promiscuo Municipal de La Paz"
    );
    await expect(page.locator("#juzgado-otra")).toHaveCount(0);
    await expect(page.locator(".toast")).toContainText("agregado a la lista de juzgados");

    // Botón + junto a #tipo-otra agrega el nuevo tipo y lo selecciona inmediatamente
    await page.getByRole("button", { name: "Guardar tipo de audiencia en la lista" }).click();
    await expect(page.locator("#tipo-audiencia")).toContainText(
      "Audiencia de revocatoria de medida"
    );
    await expect(page.locator("#tipo-otra")).toHaveCount(0);
    await expect(page.locator(".toast")).toContainText("agregado a los tipos de audiencia");

    // Usar un juzgado base como plantilla copia su texto en "Otra" y preselecciona el número
    await page.locator("#juzgado").click();
    await page
      .getByRole("button", {
        name: "Usar Juzgado 1 Promiscuo Municipal de Agustín Codazzi como plantilla",
      })
      .click();
    const juzgadoOtraInput = page.locator("#juzgado-otra");
    await expect(juzgadoOtraInput).toHaveValue("Juzgado 1 Promiscuo Municipal de Agustín Codazzi");
    await expect(juzgadoOtraInput).toBeFocused();
    await page.keyboard.type("10");
    await expect(juzgadoOtraInput).toHaveValue(
      "Juzgado 10 Promiscuo Municipal de Agustín Codazzi"
    );
    await page.getByRole("button", { name: "Guardar juzgado en la lista" }).click();
    await expect(page.locator("#juzgado")).toContainText(
      "Juzgado 10 Promiscuo Municipal de Agustín Codazzi"
    );

    // También funciona usando un juzgado guardado por el usuario como plantilla
    await page.locator("#juzgado").click();
    await page
      .getByRole("button", {
        name: "Usar Juzgado 10 Promiscuo Municipal de Agustín Codazzi como plantilla",
      })
      .click();
    await expect(juzgadoOtraInput).toHaveValue(
      "Juzgado 10 Promiscuo Municipal de Agustín Codazzi"
    );
    await expect(juzgadoOtraInput).toBeFocused();
    await page.keyboard.type("11");
    await expect(juzgadoOtraInput).toHaveValue(
      "Juzgado 11 Promiscuo Municipal de Agustín Codazzi"
    );

    // Usar un tipo de audiencia base como plantilla copia en #tipo-otra
    await page.locator("#tipo-audiencia").click();
    await page
      .getByRole("button", { name: "Usar Audiencia de imputación como plantilla" })
      .click();
    await expect(page.locator("#tipo-audiencia")).toContainText("Otra");
    await expect(page.locator("#tipo-otra")).toHaveValue("Audiencia de imputación");

    // Buscar un juzgado inexistente permite pasarlo directo a "Otra"
    await page.locator("#juzgado").click();
    await page.locator(".custom-select-search-input").fill("Juzgado Especializado de Prueba");
    await page
      .getByRole("button", { name: 'Usar "Juzgado Especializado de Prueba" en Otra' })
      .click();
    await expect(juzgadoOtraInput).toHaveValue("Juzgado Especializado de Prueba");

    expect(errors).toEqual([]);
  });

  test("Android móvil: menú de opciones táctil, puente nativo de exportación/tema y botón Atrás", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.setViewportSize({ width: 390, height: 844 });
    await page.addInitScript(() => {
      window.__ANDROID_BRIDGE_CALLS__ = { themes: [], exports: [] };
      window.LokusAndroid = {
        isAvailable: () => true,
        setTheme: (isLight) => {
          window.__ANDROID_BRIDGE_CALLS__.themes.push(Boolean(isLight));
        },
        shareFile: (b64, fileName, mime) => {
          window.__ANDROID_BRIDGE_CALLS__.exports.push({ b64, fileName, mime, mode: "share" });
          return JSON.stringify({
            ok: true,
            shared: true,
          });
        },
        saveToDownloadsAndShare: (b64, fileName, mime, openShare) => {
          window.__ANDROID_BRIDGE_CALLS__.exports.push({ b64, fileName, mime, openShare });
          return JSON.stringify({
            ok: true,
            savedLocation: openShare ? undefined : `Descargas/Lokus/${fileName}`,
            shared: Boolean(openShare),
          });
        },
      };
    });
    await page.addInitScript(mockTauriInit, { configured: true });

    await page.goto("/");
    await expect(page.locator(".active-doc-name")).toHaveText("audiencias_enero.xlsx");

    // 1. Cero desbordamiento horizontal y cabecera móvil en 2 bandas limpias (sin botón huérfano)
    const headerLayout = await page.evaluate(() => {
      const sb = document.querySelector(".sidebar-toggle-btn")?.getBoundingClientRect();
      const brand = document.querySelector(".mobile-brand-title")?.getBoundingClientRect();
      const right = document.querySelector(".header-right")?.getBoundingClientRect();
      const nav = document.querySelector(".topbar-nav")?.getBoundingClientRect();
      const verTodos = document.querySelector(".dossier-recent-card .inline-action-link")?.getBoundingClientRect();
      return {
        overflow: document.documentElement.scrollWidth > document.documentElement.clientWidth,
        sbTop: sb?.top ?? 0,
        brandTop: brand?.top ?? 0,
        brandWidth: brand?.width ?? 0,
        rightTop: right?.top ?? 0,
        navTop: nav?.top ?? 0,
        navWidth: nav?.width ?? 0,
        verTodosHeight: verTodos?.height ?? 0,
      };
    });
    expect(headerLayout.overflow).toBe(false);
    expect(headerLayout.brandWidth).toBeGreaterThan(20);
    expect(Math.abs(headerLayout.sbTop - headerLayout.rightTop)).toBeLessThan(12);
    expect(headerLayout.navTop).toBeGreaterThan(headerLayout.sbTop + 25);
    expect(headerLayout.navWidth).toBeGreaterThan(340);
    expect(headerLayout.verTodosHeight).toBeLessThanOrEqual(36);

    // 2. Abrir cajón lateral móvil y usar botón de opciones (⋮) sin clic derecho
    await page.locator(".active-doc-switch").click();
    await expect(page.locator(".sidebar.mobile-open")).toBeVisible();

    const btnOpciones = page.getByRole("button", { name: "Opciones de audiencias_enero" });
    await expect(btnOpciones).toBeVisible();
    await btnOpciones.click();

    // Exportar planilla Excel debe invocar el puente Android directo (Share Sheet sin duplicado en Descargas)
    await page.getByRole("button", { name: "Exportar copia a Descargas" }).click();
    await expect(page.locator(".toast")).toContainText(
      "Listo para compartir o guardar: audiencias_enero.xlsx"
    );

    const bridgeCalls = await page.evaluate(() => window.__ANDROID_BRIDGE_CALLS__);
    expect(bridgeCalls.exports.length).toBe(1);
    expect(bridgeCalls.exports[0].fileName).toBe("audiencias_enero.xlsx");
    expect(bridgeCalls.exports[0].mime).toBe(
      "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    expect(bridgeCalls.exports[0].mode).toBe("share");
    const cleanedExports = await page.evaluate(() => window.__LOKUS_CLEANED_EXPORTS__ || []);
    expect(cleanedExports).toContain(
      "/data/user/0/com.josebustamante.gestoraudiencias/files/exportaciones/audiencias_enero.xlsx"
    );

    // 3. Cambiar tema sincroniza con la barra de estado de Android
    await page.locator(".active-doc-switch").click();
    await page.getByRole("button", { name: "Cambiar tema" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
    const themeCalls = await page.evaluate(() => window.__ANDROID_BRIDGE_CALLS__.themes);
    expect(themeCalls[themeCalls.length - 1]).toBe(true);

    // 4. Botón Atrás con menú contextual (⋮) abierto cierra primero el popover sin dejarlo huérfano
    await page.getByRole("button", { name: "Opciones de audiencias_enero" }).click();
    await expect(page.getByRole("button", { name: "Exportar copia a Descargas" })).toBeVisible();
    const backPopover = await page.evaluate(() => window.__lokusHandleAndroidBack());
    expect(backPopover).toBe("handled");
    await expect(page.getByRole("button", { name: "Exportar copia a Descargas" })).toHaveCount(0);
    await expect(page.locator(".sidebar.mobile-open")).toBeVisible();

    // 5. Botón '+' del sidebar cierra el cajón móvil al abrir modal y AutocompleteInput no secuestra pointerdown
    await page.getByRole("button", { name: "Crear nuevo archivo Excel" }).click();
    await expect(page.locator("dialog[open]")).toBeVisible();
    await expect(page.locator(".sidebar.mobile-open")).toHaveCount(0);
    const toggleDef = page.locator("dialog[open]").getByRole("button", { name: "Mostrar opciones guardadas" });
    await toggleDef.click();
    const primeraOpc = page.locator("dialog[open] .custom-select-option").first();
    await expect(primeraOpc).toBeVisible();
    // pointerdown táctil (inicio de scroll) NO debe seleccionar ni cerrar el desplegable
    await primeraOpc.dispatchEvent("pointerdown", { pointerType: "touch", bubbles: true });
    await expect(page.locator("dialog[open] .autocomplete-popover")).toBeVisible();
    // click normal SÍ selecciona y cierra
    await primeraOpc.click();
    await expect(page.locator("dialog[open] .autocomplete-popover")).toHaveCount(0);
    const backCrearModal = await page.evaluate(() => window.__lokusHandleAndroidBack());
    expect(backCrearModal).toBe("handled");
    await expect(page.locator("dialog[open]")).toHaveCount(0);

    // 6. Botón Atrás de Android: cierra sidebar -> vuelve de Registros -> import accept="*/*" -> retorna 'exit' en raíz
    await page.locator(".active-doc-switch").click();
    await expect(page.locator(".sidebar.mobile-open")).toBeVisible();
    const backSidebar = await page.evaluate(() => window.__lokusHandleAndroidBack());
    expect(backSidebar).toBe("handled");
    await expect(page.locator(".sidebar.mobile-open")).toHaveCount(0);

    await page.getByRole("tab", { name: /Registros/i }).click();
    await page.locator(".search-input").fill("zzznomatch");
    const emptyStateCheck = await page.evaluate(() => {
      const cell = document.querySelector(".records-empty-cell");
      const row = document.querySelector(".records-empty-row");
      return {
        overflow: document.documentElement.scrollWidth > document.documentElement.clientWidth,
        textAlign: cell ? getComputedStyle(cell).textAlign : "",
        rowBorder: row ? getComputedStyle(row).borderTopStyle : "",
      };
    });
    expect(emptyStateCheck.overflow).toBe(false);
    expect(emptyStateCheck.textAlign).toBe("center");
    expect(emptyStateCheck.rowBorder).toBe("none");
    await page.locator(".search-input").fill("");

    await page.getByRole("tab", { name: /Estadísticas/i }).click();
    const statsOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth > document.documentElement.clientWidth
    );
    expect(statsOverflow).toBe(false);

    const backTab = await page.evaluate(() => window.__lokusHandleAndroidBack());
    expect(backTab).toBe("handled");
    await expect(page.locator("#radicado")).toBeVisible();

    await page.getByRole("button", { name: "Exportar o importar datos" }).click();
    await expect(page.locator("dialog[open]")).toBeVisible();
    await page.locator("dialog[open]").getByRole("tab", { name: /Importar/i }).click();
    await expect(page.locator('dialog[open] input[type="file"]')).toHaveAttribute("accept", "*/*");
    const backModal = await page.evaluate(() => window.__lokusHandleAndroidBack());
    expect(backModal).toBe("handled");
    await expect(page.locator("dialog[open]")).toHaveCount(0);

    const backRoot = await page.evaluate(() => window.__lokusHandleAndroidBack());
    expect(backRoot).toBe("exit");

    expect(errors).toEqual([]);
  });

  test("portabilidad permite exportar e importar solo aprendizaje de IA entre equipos sin duplicados", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await page.getByRole("button", { name: "Exportar o importar datos" }).click();
    const dialog = page.locator("dialog[open]");
    await expect(dialog).toBeVisible();

    await expect(dialog.getByText("Copia completa de Lokus (.lokus)")).toBeVisible();
    await expect(dialog.getByText("Solo aprendizaje de IA (.lokus.json)")).toBeVisible();
    await expect(dialog.getByText("Solo estadísticas (.lokus.json)")).toBeVisible();

    await dialog.getByText("Solo aprendizaje de IA (.lokus.json)").click();
    await dialog.getByRole("button", { name: "Exportar a Descargas" }).click();
    await expect(dialog).toBeHidden();
    await expect(page.getByText(/Aprendizaje de IA exportado en:.*lokus_ia_/)).toBeVisible();

    const exportCalls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.exportarPaquete);
    expect(exportCalls).toHaveLength(1);
    expect(exportCalls[0].tipoPaquete).toBe("aprendizaje_ia");

    await page.getByRole("button", { name: "Exportar o importar datos" }).click();
    await expect(dialog).toBeVisible();
    await dialog.getByRole("tab", { name: /Importar/i }).click();

    await dialog.locator('input[type="file"]').setInputFiles({
      name: "lokus_ia_celular.lokus.json",
      mimeType: "application/json",
      buffer: Buffer.from(JSON.stringify({ app: "Lokus", tipo_paquete: "aprendizaje_ia" })),
    });

    await expect(dialog.getByText("Paquete detectado: Aprendizaje de IA")).toBeVisible();
    await expect(dialog.getByText(/Aprendizaje IA:/)).toBeVisible();
    await expect(dialog.getByText(/2\s*regla\(s\) nueva\(s\)/)).toBeVisible();

    await dialog.getByRole("button", { name: "Confirmar importación" }).click();
    await expect(dialog).toBeHidden();
    await expect(page.getByText(/IA sincronizada \(7 novedad\(es\)\)/)).toBeVisible();

    const importCalls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.importarPaquete);
    expect(importCalls).toHaveLength(1);

    expect(errors).toEqual([]);
  });

  test("config_ia muestra preset gpt-6-luna, Playbook estructurado, hechos semánticos y eficiencia", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await page.locator(".ai-config-trigger").click();
    const dialog = page.locator("dialog[open]");
    await expect(dialog).toBeVisible();
    await expect(dialog.getByRole("button", { name: "gpt-6-luna", exact: true })).toBeVisible();

    await dialog.getByRole("tab", { name: /Aprendizaje y memoria/i }).click();
    await expect(dialog.getByText("Reglas y ajustes activos (4)")).toBeVisible();
    await expect(dialog.getByText("Anulación manual de campos en Masivos (opcional)")).toBeHidden();
    await expect(dialog.getByText("Mencionar reprogramación en observaciones")).toHaveCount(0);

    // Pausar/invertir una heurística dinámica
    await dialog.getByRole("button", { name: "Pausar o invertir heurística" }).first().click();

    // Agregar criterio en categoría completitud, editarlo y olvidarlo por ámbito
    await dialog.getByLabel("Campo del criterio").selectOption("completitud");
    await dialog
      .getByLabel("Nuevo criterio permanente para la IA")
      .fill("No incluir fechas de aplazamiento en observaciones");
    await dialog.getByRole("button", { name: "Guardar criterio" }).click();
    await expect(dialog.getByText("No incluir fechas de aplazamiento en observaciones").first()).toBeVisible();
    await expect(dialog.getByText("Fijado por ti").first()).toBeVisible();

    await dialog.getByRole("button", { name: "Editar criterio" }).first().click();
    await dialog.getByLabel("Editar texto del criterio").fill("Regla editada sin fecha futura en observaciones");
    await dialog.getByRole("button", { name: "Guardar edición de criterio" }).click();
    await expect(dialog.getByText("Regla editada sin fecha futura en observaciones").first()).toBeVisible();

    // Abrir detalles técnicos avanzados y verificar Playbook, hechos, eficiencia y anulación manual
    await dialog.locator("summary.ia-tech-summary").click();
    await expect(dialog.getByText("Anulación manual de campos en Masivos (opcional)")).toBeVisible();
    const grupoHora = dialog.getByRole("group", { name: "Modo de completitud para Hora" });
    await grupoHora.getByRole("button", { name: "Exigir" }).click();
    await expect(dialog.getByText("Eficiencia de caché y verificación")).toBeVisible();
    await expect(dialog.getByText("60%")).toBeVisible();
    await expect(dialog.getByText(/J1PM en Valledupar equivale/).first()).toBeVisible();
    await expect(dialog.getByText(/En observaciones resumir causa principal/).first()).toBeVisible();

    await dialog.getByRole("button", { name: "Retirar ítem del Playbook" }).click();
    await expect(dialog.getByText(/J1PM en Valledupar equivale/)).toHaveCount(0);

    await dialog
      .locator(".ia-advanced-details .ia-facts-section .ia-diag-rule-item", {
        hasText: "En observaciones resumir causa principal",
      })
      .getByRole("button", { name: "Olvidar hecho aprendido" })
      .click();
    await expect(dialog.getByText(/En observaciones resumir causa principal/)).toHaveCount(0);

    // Olvidar alias y cambiar ámbito a Dra. Laura Gómez + reiniciar ámbito
    await dialog.getByRole("button", { name: "Olvidar abreviación j3m valledupar" }).click();
    await expect(dialog.getByText(/j3m valledupar/)).toHaveCount(0);

    await dialog.getByLabel("Ámbito de memoria de la IA").selectOption("laura gomez");
    await dialog.getByRole("button", { name: "Reiniciar ámbito" }).click();
    await dialog.getByRole("button", { name: "Confirmar reinicio" }).click();

    const calls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__);
    expect(calls.eliminarItemPlaybookIa).toHaveLength(1);
    expect(calls.eliminarHechoIa).toHaveLength(1);
    expect(calls.gestionarCriterioIa.length).toBeGreaterThanOrEqual(2);
    expect(calls.configurarCompletitudCampoIa).toEqual([
      { ambito: null, campo: "hora", modo: "exigir" },
    ]);
    expect(calls.eliminarAliasIa).toHaveLength(1);
    expect(calls.reiniciarMemoriaAmbito).toEqual([{ ambito: "laura gomez" }]);

    expect(errors).toEqual([]);
  });

  test("portabilidad pestaña Nube (Drive) conecta, sincroniza y desconecta cuenta", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await page.getByRole("button", { name: "Exportar o importar datos" }).click();
    const dialog = page.locator("dialog[open]");
    await expect(dialog).toBeVisible();

    await dialog.getByRole("tab", { name: /Nube \(Drive\)/i }).click();
    await expect(dialog.getByRole("button", { name: "Conectar cuenta de Google" })).toBeVisible();

    await dialog.getByRole("button", { name: "Conectar cuenta de Google" }).click();
    await expect(dialog.getByText("defensora@gmail.com")).toBeVisible();

    await dialog.getByRole("button", { name: "Sincronizar ahora" }).click();
    await expect(dialog.getByRole("button", { name: "Desconectar cuenta" })).toBeVisible();

    // Al cerrar / pasar a segundo plano con auto_sync activo debe disparar sincronización al cerrar
    await page.evaluate(() => window.__lokusOnAppBackground?.(true));
    await expect
      .poll(async () => {
        const list = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.drive);
        return list.map((c) => c.cmd);
      })
      .toContain("sincronizar_al_cerrar");

    await dialog.getByRole("button", { name: "Desconectar cuenta" }).click();
    await expect(dialog.getByRole("button", { name: "Conectar cuenta de Google" })).toBeVisible();

    const driveCalls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.drive);
    expect(driveCalls.map((c) => c.cmd)).toEqual([
      "conectar",
      "sincronizar",
      "sincronizar",
      "sincronizar_al_cerrar",
      "desconectar",
    ]);

    expect(errors).toEqual([]);
  });

  test("botón de cuenta en barra superior permite entrar con Google, muestra nombre e iniciales y cierra sesión", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    const btnCuenta = page.locator(".account-trigger-btn");
    await expect(btnCuenta).toBeVisible();
    await expect(btnCuenta).toContainText("Entrar");
    await btnCuenta.click();

    const dialog = page.locator("dialog[open]");
    await expect(dialog).toBeVisible();
    await expect(
      dialog.getByRole("heading", { level: 2, name: "Cuenta y sincronización" })
    ).toBeVisible();
    await expect(dialog.getByText("Configuración avanzada (Client ID de Google)")).toHaveCount(0);

    await dialog.getByRole("button", { name: "Continuar con Google" }).click();
    await expect(dialog.getByText("Laura Gómez")).toBeVisible();
    await expect(dialog.getByText("defensora@gmail.com")).toBeVisible();
    await expect(btnCuenta).toContainText("Laura");
    await expect(btnCuenta.locator(".account-avatar-initials")).toContainText("LG");

    await dialog.getByRole("button", { name: "Cerrar sesión" }).click();
    await expect(dialog.getByRole("button", { name: "Continuar con Google" })).toBeVisible();
    await expect(btnCuenta).toContainText("Entrar");

    await dialog.locator(".modal-footer").getByRole("button", { name: "Cerrar" }).click();
    await expect(dialog).toBeHidden();

    expect(errors).toEqual([]);
  });

  test("Procesos Masivos segmenta, ordena de mayor a menor seguridad, permite comentar, enviar, editar y deshacer", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await page.getByRole("tab", { name: /Procesos Masivos/i }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Procesos Masivos" })).toBeVisible();
    await expect(page.locator(".masivo-cap-pill")).toContainText("1/100");
    await expect(page.locator(".masivo-cap-pill")).toContainText("99 libres");

    await page
      .getByLabel("Texto con múltiples audiencias")
      .fill("Caso 1 completo...\n\nCaso 2 dudoso...\n\nCaso 3 incompleto...");
    await page.getByRole("button", { name: "Analizar lote" }).click();

    const tarjetasRevisar = page.locator(".masivo-case-card");
    await expect(tarjetasRevisar).toHaveCount(3);
    await expect(tarjetasRevisar.nth(0)).toContainText("94% · Seguro (revisar)");
    await expect(tarjetasRevisar.nth(1)).toContainText("71% · Baja seguridad");
    await expect(tarjetasRevisar.nth(2)).toContainText("Información incompleta");

    // Comentar opcional y enviar el caso #1 individualmente (pasa a Recién enviados)
    await tarjetasRevisar.nth(0).getByRole("button", { name: "Comentar" }).click();
    await tarjetasRevisar
      .nth(0)
      .getByLabel(/Comentario opcional para la IA caso #1/i)
      .fill("Excelente extracción");
    await tarjetasRevisar.nth(0).getByRole("button", { name: "Enviar" }).click();

    await expect(page.locator(".masivo-case-card")).toHaveCount(2);
    await expect(page.locator(".masivo-cap-pill")).toContainText("2/100");

    // Revisar pestaña Falta información y descartar caso incompleto (sin radicado NO muestra Enviar así)
    await page.getByRole("tab", { name: /Falta información/i }).click();
    await expect(page.getByText(/Falta radicado y despacho/i)).toBeVisible();
    await expect(page.getByRole("button", { name: "Enviar así" })).toHaveCount(0);
    await page.getByRole("button", { name: "Confirmar falta de info" }).click();
    await expect(page.getByText("No hay casos retenidos por falta de información.")).toBeVisible();

    // Ir a Recién enviados, editar registro en planilla y luego deshacer el envío
    await page.getByRole("tab", { name: /Recién enviados/i }).click();
    await expect(page.getByText('Nota enviada a IA: "Excelente extracción"')).toBeVisible();
    await page.getByRole("button", { name: "Editar en planilla" }).click();
    const editDialog = page.locator("dialog[open]");
    await expect(editDialog).toBeVisible();

    const masivoFechaInput = editDialog.locator("#masivo-fecha");
    await expect(masivoFechaInput).toHaveAttribute("placeholder", "DD/MM/AAAA (opcional)");
    await masivoFechaInput.click();
    await expect(editDialog.locator("#masivo-fecha-calendar-popover")).toBeVisible();
    await editDialog.getByRole("button", { name: "Hoy", exact: true }).click();
    const fechaHoyVal = await masivoFechaInput.inputValue();
    expect(fechaHoyVal).toMatch(/^\d{2}\/\d{2}\/\d{4}$/);

    await masivoFechaInput.fill("99992026");
    await editDialog.getByRole("button", { name: "Guardar cambios" }).click();
    await expect(editDialog.locator("#masivo-fecha-error-msg")).toContainText(
      "Ingresa una fecha válida en formato DD/MM/AAAA (2018–2050)."
    );
    await expect(editDialog).toBeVisible();

    await masivoFechaInput.fill(fechaHoyVal.replace(/\//g, ""));
    await expect(editDialog.locator("#masivo-fecha-error-msg")).toHaveCount(0);
    await editDialog.locator("#masivo-hora").click();
    await expect(editDialog.locator("#masivo-fecha-calendar-popover")).toHaveCount(0);

    // Paridad de Hora 12h + AM/PM + validación inline sin comodines largos en MasivoEditModal
    await expect(editDialog.locator(".time-presets")).toHaveCount(0);
    await expect(editDialog.locator("#masivo-hora")).toHaveValue("09");
    await expect(editDialog.locator("#masivo-minuto")).toHaveValue("00");
    await expect(editDialog.getByRole("button", { name: "AM", exact: true })).toHaveAttribute(
      "aria-pressed",
      "true"
    );

    await editDialog.locator("#masivo-hora").fill("99");
    await expect(editDialog.locator("#masivo-hora")).toHaveValue("12");
    await editDialog.locator("#masivo-hora").fill("00");
    await expect(editDialog.locator("#masivo-hora")).toHaveValue("01");
    await editDialog.locator("#masivo-minuto").fill("80");
    await expect(editDialog.locator("#masivo-minuto")).toHaveValue("59");

    await editDialog.locator("#masivo-hora").fill("");
    await editDialog.getByRole("button", { name: "Guardar cambios" }).click();
    await expect(editDialog.locator("#masivo-hora-error-msg")).toContainText(
      "Indica la hora (01 a 12) junto con los minutos."
    );
    await expect(editDialog).toBeVisible();

    await editDialog.locator("#masivo-hora").fill("03");
    await editDialog.locator("#masivo-minuto").fill("00");
    await editDialog.getByRole("button", { name: "PM", exact: true }).click();
    await expect(editDialog.getByRole("button", { name: "PM", exact: true })).toHaveAttribute(
      "aria-pressed",
      "true"
    );
    await expect(editDialog.locator("#masivo-hora-error-msg")).toHaveCount(0);

    // Verificar SI / NO + Motivo al lado en escritorio y desplegable compacto
    await editDialog.getByRole("radio", { name: "NO", exact: true }).click();
    const radioBox = await editDialog.getByRole("radiogroup", { name: "¿Se realizó la audiencia?" }).boundingBox();
    const motivoBox = await editDialog.locator("#masivo-motivo").boundingBox();
    expect(radioBox && motivoBox).toBeTruthy();
    expect(motivoBox.x).toBeGreaterThan(radioBox.x);
    await editDialog.locator("#masivo-motivo").click();
    await expect(editDialog.getByRole("option", { name: "Fiscalía", exact: true })).toBeVisible();
    await editDialog.getByRole("option", { name: "Fiscalía", exact: true }).click();
    await editDialog.getByRole("radio", { name: "SI", exact: true }).click();
    await expect(editDialog.locator("#masivo-motivo")).toHaveCount(0);

    // Verificar que los desplegables dentro de MasivoEditModal son compactos (3-4 opciones visibles)
    await editDialog.locator("#masivo-tipo").click();
    const masivoTipoList = editDialog.locator(".custom-select-list");
    await expect(masivoTipoList).toBeVisible();
    const dimsLista = await masivoTipoList.evaluate((el) => {
      const style = window.getComputedStyle(el);
      return {
        maxHeight: style.maxHeight,
        clientHeight: el.clientHeight,
      };
    });
    expect(dimsLista.maxHeight).toBe("132px");
    expect(dimsLista.clientHeight).toBeLessThanOrEqual(136);
    await editDialog.locator("#masivo-tipo").click();

    await editDialog.getByLabel("Observaciones").fill("Editado desde Recién enviados.");
    await editDialog.getByRole("button", { name: "Guardar cambios" }).click();
    await expect(editDialog).toBeHidden();

    await page.getByRole("button", { name: "Deshacer envío" }).click();
    await expect(page.locator(".masivo-cap-pill")).toContainText("1/100");

    const calls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__);
    expect(calls.masivoPreparar).toHaveLength(1);
    expect(calls.masivoEnviar).toHaveLength(1);
    expect(calls.masivoEnviar[0].comentarioUsuario).toBe("Excelente extracción");
    expect(calls.masivoRechazar).toHaveLength(1);
    expect(calls.masivoEditarEnviado).toHaveLength(1);
    expect(calls.masivoEditarEnviado[0].datosFinales.hora).toBe("15:00");
    expect(calls.masivoEditarEnviado[0].datosFinales.realizada).toBe("SI");
    expect(calls.masivoEditarEnviado[0].datosFinales.motivo).toBe("");
    expect(calls.masivoDeshacer).toHaveLength(1);

    expect(errors).toEqual([]);
  });

  test("Procesos Masivos detecta duplicados al guardar/enviar y permite añadir juzgados y tipos nuevos", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await page.getByRole("tab", { name: /Procesos Masivos/i }).click();
    await page.locator('.masivo-upload-bar input[type="file"]').setInputFiles([
      { name: "acta1.pdf", mimeType: "application/pdf", buffer: Buffer.from("%PDF-1.4\n1\n") },
      { name: "acta2.pdf", mimeType: "application/pdf", buffer: Buffer.from("%PDF-1.4\n2\n") },
    ]);
    await expect(page.locator(".masivo-file-chip")).toHaveCount(2);
    await expect(page.locator(".masivo-file-chip").nth(0)).toContainText("acta1.pdf");
    await expect(page.locator(".masivo-file-chip").nth(1)).toContainText("acta2.pdf");
    await page.getByRole("button", { name: "Analizar lote" }).click();

    const tarjetasRevisar = page.locator(".masivo-case-card");
    await expect(tarjetasRevisar).toHaveCount(3);

    // Verificar que en tarjetas sin posible_duplicado NO aparece el botón "Sí, duplicado"
    await expect(tarjetasRevisar.nth(0).getByRole("button", { name: "Sí, duplicado" })).toHaveCount(0);
    await expect(tarjetasRevisar.nth(1).getByRole("button", { name: "Sí, duplicado" })).toHaveCount(0);

    // Intentar enviar caso-2 directo dispara POSIBLE_DUPLICADO y abre modal con advertencia
    await tarjetasRevisar.nth(1).getByRole("button", { name: "Enviar" }).click();

    const editDialog = page.locator("dialog[open]");
    await expect(editDialog).toBeVisible();
    await expect(editDialog.getByText(/Posible audiencia duplicada/i)).toBeVisible();
    await expect(editDialog.getByRole("button", { name: "Sí, duplicado" })).toBeVisible();
    await expect(editDialog.getByRole("button", { name: "Guardar cambios", exact: true })).toBeVisible();
    await expect(editDialog.getByRole("button", { name: "Enviar", exact: true })).toBeVisible();
    await expect(editDialog.getByRole("button", { name: "Enviar de todas formas" })).toBeVisible();

    // Verificar que los nuevos catálogos base incorporados aparecen disponibles en el modal
    await editDialog.locator("#masivo-tipo").click();
    await expect(editDialog.getByRole("option", { name: "Audiencia de conexidad" })).toBeVisible();
    await editDialog.getByRole("option", { name: /Otra \(escribir nuevo o usar solo aquí\)/i }).click();
    await editDialog
      .getByLabel("Especificar nuevo tipo de audiencia")
      .fill("Audiencia de control masivo");
    await editDialog.getByRole("button", { name: "Guardar nuevo tipo en mi lista" }).click();
    await expect(editDialog.locator("#masivo-tipo")).toContainText("Audiencia de control masivo");
    await expect(editDialog.getByText(/Posible audiencia duplicada/i)).toBeVisible();

    // Añadir nuevo Juzgado desde "Otra" usando + (y verificar juzgado base 801)
    await editDialog.locator("#masivo-juzgado").click();
    await expect(
      editDialog.getByRole("option", {
        name: "Juzgado 801 Penal Municipal con Función de Conocimiento Transitorio de Valledupar",
      })
    ).toBeVisible();
    await editDialog.getByRole("option", { name: /Otra \(escribir nuevo o usar solo aquí\)/i }).click();
    await editDialog
      .getByLabel("Escribir nombre completo del juzgado")
      .fill("Juzgado 99 Penal Masivo");
    await editDialog.getByRole("button", { name: "Guardar nuevo juzgado en mi lista" }).click();
    await expect(editDialog.locator("#masivo-juzgado")).toContainText("Juzgado 99 Penal Masivo");

    // Confirmar envío como duplicado
    await editDialog.getByRole("button", { name: "Enviar de todas formas" }).click();
    await expect(editDialog).toBeHidden();
    await expect(page.locator(".masivo-cap-pill")).toContainText("2/100");

    const calls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__);
    expect(calls.masivoPreparar[0].archivos?.map((a) => a.nombre)).toEqual(["acta1.pdf", "acta2.pdf"]);
    const enviosCaso2 = calls.masivoEnviar.filter((c) => c.casoId === "c-media");
    expect(enviosCaso2).toHaveLength(2);
    expect(enviosCaso2[0].permitirDuplicado).toBe(false);
    expect(enviosCaso2[1].permitirDuplicado).toBe(true);
    expect(enviosCaso2[1].datosFinales.tipo).toBe("Audiencia de control masivo");
    expect(enviosCaso2[1].datosFinales.juzgado).toBe("Juzgado 99 Penal Masivo");

    expect(errors).toEqual([]);
  });

  test("Procesos Masivos separa Guardar cambios y Enviar dentro de MasivoEditModal", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await page.getByRole("tab", { name: /Procesos Masivos/i }).click();
    await page
      .getByLabel("Texto con múltiples audiencias")
      .fill("Caso 1...\n\nCaso 2...\n\nCaso 3...");
    await page.getByRole("button", { name: "Analizar lote" }).click();

    const tarjetas = page.locator(".masivo-case-card");
    await expect(tarjetas).toHaveCount(3);
    await expect(page.locator(".masivo-cap-pill")).toContainText("1/100");

    // 1. Editar caso #1 y pulsar "Guardar cambios" (NO envía a Excel todavía)
    await tarjetas.nth(0).getByRole("button", { name: "Editar" }).click();
    const editDialog = page.locator("dialog[open]");
    await expect(editDialog.getByRole("button", { name: "Guardar cambios", exact: true })).toBeVisible();
    await expect(editDialog.getByRole("button", { name: "Enviar", exact: true })).toBeVisible();
    await editDialog.getByLabel("Observaciones").fill("Observación guardada sin enviar");
    await editDialog.getByLabel(/Comentario para la IA/i).fill("Nota guardada");
    await editDialog.getByRole("button", { name: "Guardar cambios", exact: true }).click();
    await expect(editDialog).toBeHidden();

    // Sigue en Por revisar y la capacidad de Excel NO cambió
    await expect(tarjetas).toHaveCount(3);
    await expect(page.locator(".masivo-cap-pill")).toContainText("1/100");
    await expect(tarjetas.nth(0)).toContainText("Observación guardada sin enviar");

    // Al pulsar Enviar en la tarjeta se envía con lo previamente guardado
    await tarjetas.nth(0).getByRole("button", { name: "Enviar" }).click();
    await expect(tarjetas).toHaveCount(2);
    await expect(page.locator(".masivo-cap-pill")).toContainText("2/100");

    // 2. Editar caso #3 desde modal y pulsar "Enviar" directamente con los cambios hechos allí
    await tarjetas.nth(1).getByRole("button", { name: "Editar y enviar" }).click();
    await editDialog.locator("#masivo-radicado").fill("CARLOS EDITADO - 200016001075202600999");
    await editDialog.getByLabel("Observaciones").fill("Enviado con cambios desde modal");
    await editDialog.getByRole("button", { name: "Enviar", exact: true }).click();
    await expect(editDialog).toBeHidden();
    await expect(page.locator(".masivo-cap-pill")).toContainText("3/100");

    const calls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__);
    expect(calls.masivoGuardarEdicion).toHaveLength(1);
    expect(calls.masivoGuardarEdicion[0].datosFinales.observaciones).toBe(
      "Observación guardada sin enviar"
    );
    expect(calls.masivoEnviar).toHaveLength(2);
    expect(calls.masivoEnviar[0].datosFinales.observaciones).toBe(
      "Observación guardada sin enviar"
    );
    expect(calls.masivoEnviar[0].comentarioUsuario).toBe("Nota guardada");
    expect(calls.masivoEnviar[1].datosFinales.radicado).toBe(
      "CARLOS EDITADO - 200016001075202600999"
    );
    expect(calls.masivoEnviar[1].datosFinales.observaciones).toBe(
      "Enviado con cambios desde modal"
    );

    expect(errors).toEqual([]);
  });

  test("Android móvil (390x844 y 360x780): Procesos Masivos, modal, botón Atrás nativo y Aprendizaje IA sin desbordamiento", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.setViewportSize({ width: 390, height: 844 });
    await page.addInitScript(() => {
      window.LokusAndroid = {
        isAvailable: () => true,
        setTheme: () => {},
      };
    });
    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    // 1. Verificar que las 4 pestañas principales caben y son simétricas sin desbordamiento en 390px
    const navCheck = await page.evaluate(() => {
      const tabs = Array.from(document.querySelectorAll(".topbar-tab")).map((el) => {
        const r = el.getBoundingClientRect();
        return {
          text: el.textContent?.trim(),
          left: r.left,
          right: r.right,
          width: r.width,
          height: r.height,
        };
      });
      const widths = tabs.map((t) => t.width);
      const heights = tabs.map((t) => t.height);
      return {
        overflow: document.documentElement.scrollWidth > document.documentElement.clientWidth,
        widthSpread: Math.max(...widths) - Math.min(...widths),
        heightSpread: Math.max(...heights) - Math.min(...heights),
        tabs,
      };
    });
    expect(navCheck.overflow).toBe(false);
    expect(navCheck.tabs).toHaveLength(4);
    expect(navCheck.widthSpread).toBeLessThanOrEqual(1.5);
    expect(navCheck.heightSpread).toBeLessThanOrEqual(1.5);
    for (const t of navCheck.tabs) {
      expect(t.left).toBeGreaterThanOrEqual(0);
      expect(t.right).toBeLessThanOrEqual(391);
      expect(t.height).toBeGreaterThanOrEqual(40);
    }

    // 2. Ir a Procesos Masivos, adjuntar PDF con nombre largo y analizar lote
    await page.getByRole("tab", { name: /Procesos Masivos/i }).click();
    await page.locator('.masivo-upload-bar input[type="file"]').setInputFiles([
      {
        name: "INFORME_DEL_20_DE_OCTUBRE_AL_20_DE_NOVIEMBRE_2026_DEFENSORIA_PUBLICA.pdf",
        mimeType: "application/pdf",
        buffer: Buffer.from("%PDF-1.4\n1\n"),
      },
    ]);
    const chipBox = await page.locator(".masivo-file-chip").boundingBox();
    expect(chipBox).not.toBeNull();
    expect(chipBox.x + chipBox.width).toBeLessThanOrEqual(390);

    await page.getByRole("button", { name: "Analizar lote" }).click();
    await expect(page.locator(".masivo-case-card")).toHaveCount(3);

    const masivoMetrics = await page.evaluate(() => {
      const btns = Array.from(
        document.querySelectorAll(".masivo-case-card:first-of-type .masivo-case-actions .btn")
      ).map((b) => b.getBoundingClientRect().height);
      return {
        overflow: document.documentElement.scrollWidth > document.documentElement.clientWidth,
        minBtnHeight: Math.min(...btns),
      };
    });
    expect(masivoMetrics.overflow).toBe(false);
    expect(masivoMetrics.minBtnHeight).toBeGreaterThanOrEqual(38);

    // 3. Abrir MasivoEditModal en móvil, validar ancho y cerrar con Botón Atrás nativo
    await page.locator(".masivo-case-card").nth(0).getByRole("button", { name: "Editar" }).click();
    const editDialog = page.locator("dialog[open]");
    await expect(editDialog).toBeVisible();
    const modalMetrics = await editDialog.evaluate((el) => ({
      right: el.getBoundingClientRect().right,
      overflow: el.scrollWidth > el.clientWidth + 2,
    }));
    expect(modalMetrics.right).toBeLessThanOrEqual(391);
    expect(modalMetrics.overflow).toBe(false);

    expect(await page.evaluate(() => window.__lokusHandleAndroidBack())).toBe("handled");
    await expect(editDialog).toBeHidden();
    await expect(page.getByRole("heading", { level: 1, name: "Procesos Masivos" })).toBeVisible();

    // Segundo Atrás vuelve a Nueva Audiencia
    expect(await page.evaluate(() => window.__lokusHandleAndroidBack())).toBe("handled");
    await expect(page.getByRole("tab", { name: /Nueva Audiencia/i })).toHaveAttribute(
      "aria-selected",
      "true"
    );

    // 4. Probar pantalla aún más estrecha (360x780) con Aprendizaje y memoria
    await page.setViewportSize({ width: 360, height: 780 });
    await page.locator(".sidebar-toggle-btn").click();
    await expect(page.locator(".sidebar.mobile-open")).toBeVisible();
    await page.locator(".ai-config-trigger").click();
    const iaDialog = page.locator("dialog[open]");
    await expect(iaDialog).toBeVisible();
    await iaDialog.getByRole("tab", { name: /Aprendizaje y memoria/i }).click();
    await iaDialog.locator("summary.ia-tech-summary").click();
    await expect(
      iaDialog.getByRole("heading", { level: 3, name: "Anulación manual de campos en Masivos (opcional)" })
    ).toBeVisible();

    const iaMobileMetrics = await iaDialog.evaluate((el) => {
      const firstRow = el.querySelector(".ia-completeness-row")?.getBoundingClientRect();
      const firstLegend = el.querySelector(".ia-mode-legend-item")?.getBoundingClientRect();
      return {
        pageOverflow: document.documentElement.scrollWidth > document.documentElement.clientWidth,
        dialogOverflow: el.scrollWidth > el.clientWidth + 2,
        rowRight: firstRow?.right ?? 0,
        legendRight: firstLegend?.right ?? 0,
      };
    });
    expect(iaMobileMetrics.pageOverflow).toBe(false);
    expect(iaMobileMetrics.dialogOverflow).toBe(false);
    expect(iaMobileMetrics.rowRight).toBeLessThanOrEqual(360);
    expect(iaMobileMetrics.legendRight).toBeLessThanOrEqual(360);

    expect(errors).toEqual([]);
  });

  test("Android móvil: botón Atrás al salir sincroniza en la nube antes de enviar la app al fondo", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.setViewportSize({ width: 390, height: 844 });
    await page.addInitScript(() => {
      window.__ANDROID_BG_COUNT__ = 0;
      window.LokusAndroid = {
        isAvailable: () => true,
        setTheme: () => {},
        moveToBackground: () => {
          window.__ANDROID_BG_COUNT__ += 1;
        },
      };
    });
    await page.addInitScript(mockTauriInit, {
      configured: true,
      driveConectadoInicial: true,
      driveAutoSyncInicial: true,
      driveEmailInicial: "defensora@gmail.com",
      delayCloseSyncMs: 120,
    });
    await page.goto("/");

    // Esperar a que termine la sincronización inicial al abrir
    await expect
      .poll(async () => {
        const calls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.drive);
        return calls.filter((c) => c.cmd === "sincronizar").length;
      })
      .toBe(1);

    // 1er toque de Atrás en pantalla raíz: retiene para sincronizar, luego llama a moveToBackground()
    const primerAtras = await page.evaluate(() => window.__lokusHandleAndroidBack());
    expect(primerAtras).toBe("handled");
    await expect(page.locator(".toast")).toContainText("Sincronizando en la nube antes de salir...");

    // 2do toque inmediato mientras sincroniza permite salir de inmediato sin atrapar al usuario
    const segundoAtras = await page.evaluate(() => window.__lokusHandleAndroidBack());
    expect(segundoAtras).toBe("exit");

    // Verificar que al finalizar la sincronización forzada se envía la app al fondo automáticamente
    await expect.poll(() => page.evaluate(() => window.__ANDROID_BG_COUNT__)).toBe(1);
    const closeCalls = await page.evaluate(() =>
      window.__LOKUS_TEST_CALLS__.drive.filter((c) => c.cmd === "sincronizar_al_cerrar")
    );
    expect(closeCalls).toEqual([{ cmd: "sincronizar_al_cerrar", forzar: true }]);

    expect(errors).toEqual([]);
  });

  test("Procesos Masivos muestra botón 'Sí, duplicado' solo cuando hay posible duplicado y aprende sin escribir en Excel", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await page.getByRole("tab", { name: /Procesos Masivos/i }).click();
    await expect(page.locator(".masivo-cap-pill")).toContainText("1/100");

    await page
      .getByLabel("Texto con múltiples audiencias")
      .fill("Caso normal...\n\nDUPLICADO_CON_BADGE caso repetido...\n\nFALTA_HORA_CON_RAD");
    await page.getByRole("button", { name: "Analizar lote" }).click();

    const tarjetas = page.locator(".masivo-case-card");
    await expect(tarjetas).toHaveCount(3);

    // Caso #1 (sin posible_duplicado) NO debe mostrar el botón "Sí, duplicado"
    await expect(tarjetas.nth(0).getByRole("button", { name: "Sí, duplicado" })).toHaveCount(0);

    // Caso #2 (con posible_duplicado #18) SÍ debe mostrar la insignia, comparación lado a lado y botón "Sí, duplicado"
    const tabDuplicados = page.getByRole("tab", { name: /Duplicados/i });
    await expect(tabDuplicados).toBeVisible();
    await expect(tabDuplicados).toContainText("1");

    const tarjetaDup = tarjetas.nth(1);
    await expect(tarjetaDup).toContainText("Posible duplicado (#18)");
    await expect(tarjetaDup.locator(".masivo-dup-compare")).toBeVisible();
    await expect(tarjetaDup.locator(".masivo-dup-pane")).toHaveCount(2);
    const paneBoxes = await tarjetaDup.locator(".masivo-dup-pane").evaluateAll((els) =>
      els.map((el) => {
        const r = el.getBoundingClientRect();
        return { x: r.x, y: r.y, width: r.width };
      })
    );
    expect(paneBoxes[1].x).toBeGreaterThan(paneBoxes[0].x);
    await expect(tarjetaDup.getByRole("button", { name: "Sí, duplicado" })).toBeVisible();

    // Desde la pestaña Duplicados solo se muestran duplicados pendientes y se pueden confirmar directo
    await tabDuplicados.click();
    await expect(page.locator(".masivo-case-card")).toHaveCount(1);
    const dupCardEnTab = page.locator(".masivo-case-card").first();
    await expect(dupCardEnTab.locator(".masivo-dup-compare")).toContainText("Registro #18 (planilla · fila 24)");

    await dupCardEnTab.getByRole("button", { name: "Comentar" }).click();
    await dupCardEnTab
      .getByLabel(/Comentario opcional para la IA caso #2/i)
      .fill("Ya estaba anotada en el bloque anterior");
    await dupCardEnTab.getByRole("button", { name: "Sí, duplicado" }).click();

    await expect(page.getByText("No hay posibles duplicados pendientes en este lote.")).toBeVisible();
    await expect(tabDuplicados).toContainText("0");
    await page.getByRole("tab", { name: /Por revisar/i }).click();
    await expect(page.locator(".masivo-case-card")).toHaveCount(2);
    await expect(page.locator(".masivo-cap-pill")).toContainText("1/100");
    await expect(page.locator(".toast")).toContainText("descartado como duplicado");

    // En Falta información, si el caso sí tiene radicado (solo falta hora), permite "Enviar así"
    await page.getByRole("tab", { name: /Falta información/i }).click();
    await expect(page.locator(".masivo-case-card")).toContainText("200016001075202600333 PEDRO DIAZ");
    await page.getByRole("button", { name: "Enviar así" }).click();
    await expect(page.locator(".masivo-cap-pill")).toContainText("2/100");

    const calls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__);
    expect(calls.masivoConfirmarDuplicado).toEqual([
      {
        casoId: "c-media",
        comentarioUsuario: "Ya estaba anotada en el bloque anterior",
      },
    ]);
    expect(calls.masivoRechazar).toHaveLength(0);
    expect(calls.masivoEnviar).toHaveLength(1);
    expect(calls.masivoEnviar[0].casoId).toBe("c-falta");

    expect(errors).toEqual([]);
  });

  test("M5: onboarding de primer uso cuando no existen planillas (archivosDisponibles = [])", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.addInitScript(mockTauriInit, { configured: false, sinArchivos: true });
    await page.goto("/");

    const banner = page.locator(".onboarding-banner");
    await expect(banner).toBeVisible();
    await expect(banner).toContainText("Comienza creando tu primera planilla");

    const btnCrear = banner.getByRole("button", { name: "Crear primera planilla" });
    const btnImportar = banner.getByRole("button", { name: "Importar respaldo (.lokus) / Drive" });
    await expect(btnCrear).toBeVisible();
    await expect(btnImportar).toBeVisible();

    await btnCrear.click();
    const dialog = page.locator("dialog[open]");
    await expect(dialog).toBeVisible();
    await expect(
      dialog.getByRole("heading", { level: 2, name: /Nuevo archivo de audiencias/i })
    ).toBeVisible();
    await dialog.getByRole("button", { name: "Cancelar" }).click();
    await expect(dialog).toBeHidden();

    await btnImportar.click();
    await expect(dialog).toBeVisible();
    await expect(dialog.getByRole("tab", { name: /Importar/i })).toHaveAttribute("aria-selected", "true");
    await expect(dialog.getByRole("tab", { name: /Nube \(Drive\)/i })).toBeVisible();
    await dialog.locator(".modal-footer").getByRole("button", { name: "Cerrar" }).click();
    await expect(dialog).toBeHidden();

    expect(errors).toEqual([]);
  });

  test("M5: accesibilidad con <h1> único por vista en las 4 pestañas y restauración de foco al cerrar modal", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    const vistas = [
      { tab: /Nueva Audiencia/i, esperado: /Nueva Audiencia Judicial/i },
      { tab: /Registros/i, esperado: /Registros de la Planilla/i },
      { tab: /Procesos Masivos/i, esperado: /Procesos Masivos/i },
      { tab: /Estadísticas/i, esperado: /Estadísticas Mensuales/i },
    ];

    for (const v of vistas) {
      await page.getByRole("tab", { name: v.tab }).click();
      const h1 = page.locator("h1");
      await expect(h1).toHaveCount(1);
      await expect(h1).toBeVisible();
      await expect(h1).toHaveText(v.esperado);
    }

    // Restauración de foco al cerrar un modal abierto desde su botón disparador
    const triggerIa = page.locator(".ai-config-trigger");
    await triggerIa.focus();
    await triggerIa.click();
    const dialog = page.locator("dialog[open]");
    await expect(dialog).toBeVisible();
    await dialog.getByRole("button", { name: "Cerrar", exact: true }).click();
    await expect(dialog).toBeHidden();
    await expect(triggerIa).toBeFocused();

    expect(errors).toEqual([]);
  });

  test("M5: Ctrl+K cambia a Registros y enfoca #registros-busqueda-input desde cualquier vista", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await expect(page.getByRole("tab", { name: /Nueva Audiencia/i })).toHaveAttribute(
      "aria-selected",
      "true"
    );
    await page.keyboard.press("Control+k");

    await expect(page.getByRole("tab", { name: /Registros/i })).toHaveAttribute(
      "aria-selected",
      "true"
    );
    const searchInput = page.locator("#registros-busqueda-input");
    await expect(searchInput).toBeVisible();
    await expect(searchInput).toBeFocused();

    // Repetir desde Estadísticas
    await page.getByRole("tab", { name: /Estadísticas/i }).click();
    await expect(page.getByRole("heading", { level: 1, name: /Estadísticas Mensuales/i })).toBeVisible();
    await page.keyboard.press("Control+k");
    await expect(searchInput).toBeVisible();
    await expect(searchInput).toBeFocused();

    expect(errors).toEqual([]);
  });

  test("M5: edición con cambios sin guardar pide confirmación al cancelar o cambiar de planilla y preserva cambios si se cancela", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.addInitScript(mockTauriInit, {
      configured: true,
      extraArchivos: ["2026/Enero/audiencias_febrero.xlsx"],
    });
    await page.goto("/");

    // Entrar en modo edición sobre el registro #1
    await page.getByRole("tab", { name: /Registros/i }).click();
    await page.getByRole("button", { name: "Editar este registro" }).first().click();
    await expect(page.locator(".dossier-banner-edit")).toContainText("Editando registro #1");

    const obsInput = page.locator("#observaciones");
    await obsInput.fill("Modificación temporal sin guardar");

    // 1. Intentar cancelar edición -> debe abrir diálogo de confirmación y preservar edición si se pulsa Cancelar
    await page.getByRole("button", { name: "Cancelar edición" }).click();
    const confirmDialog = page.locator("dialog[open]");
    await expect(confirmDialog).toBeVisible();
    await expect(confirmDialog.getByRole("heading", { level: 2, name: "Descartar cambios sin guardar" })).toBeVisible();
    await confirmDialog.getByRole("button", { name: "Cancelar" }).click();
    await expect(confirmDialog).toBeHidden();
    await expect(page.locator(".dossier-banner-edit")).toBeVisible();
    await expect(obsInput).toHaveValue("Modificación temporal sin guardar");

    // 2. Intentar cambiar a otra planilla en el panel lateral -> debe pedir confirmación y preservar si se cancela
    await page.getByRole("button", { name: "audiencias_febrero", exact: true }).click();
    await expect(confirmDialog).toBeVisible();
    await expect(
      confirmDialog.getByRole("heading", { level: 2, name: "Cambiar de planilla con cambios sin guardar" })
    ).toBeVisible();
    await confirmDialog.getByRole("button", { name: "Cancelar" }).click();
    await expect(confirmDialog).toBeHidden();
    await expect(page.locator(".dossier-banner-edit")).toBeVisible();
    await expect(obsInput).toHaveValue("Modificación temporal sin guardar");

    // 3. Confirmar cambio de planilla -> descarta modoEdicion y carga la nueva planilla
    await page.getByRole("button", { name: "audiencias_febrero", exact: true }).click();
    await expect(confirmDialog).toBeVisible();
    await confirmDialog.getByRole("button", { name: "Descartar y cambiar" }).click();
    await expect(confirmDialog).toBeHidden();
    await expect(page.locator(".dossier-banner-edit")).toHaveCount(0);
    await expect(page.locator(".active-doc-name")).toContainText("audiencias_febrero");
    await expect(obsInput).toHaveValue("");

    expect(errors).toEqual([]);
  });

  test("M5: móvil 360x780 mantiene cero desbordamiento horizontal y maneja visualViewport (--ime-inset) y focusin scroll", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.setViewportSize({ width: 360, height: 780 });
    await page.addInitScript(() => {
      const listeners = { resize: [], scroll: [] };
      const vvMock = {
        height: 780,
        width: 360,
        offsetTop: 0,
        offsetLeft: 0,
        scale: 1,
        addEventListener(type, fn) {
          if (listeners[type]) listeners[type].push(fn);
        },
        removeEventListener(type, fn) {
          if (listeners[type]) {
            listeners[type] = listeners[type].filter((f) => f !== fn);
          }
        },
        __emit(type) {
          for (const fn of listeners[type] || []) fn();
        },
      };
      Object.defineProperty(window, "visualViewport", {
        configurable: true,
        value: vvMock,
      });
      window.__LOKUS_VV_MOCK__ = vvMock;
      window.__LOKUS_SCROLL_INTO_VIEW_CALLS__ = [];
      const origScrollIntoView = Element.prototype.scrollIntoView;
      Element.prototype.scrollIntoView = function (arg) {
        window.__LOKUS_SCROLL_INTO_VIEW_CALLS__.push({
          id: this.id || "",
          tag: this.tagName,
          block: arg && typeof arg === "object" ? arg.block : "",
        });
        return origScrollIntoView.apply(this, arguments);
      };
    });
    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    // Verificar 0 desbordamiento horizontal en las 4 vistas a 360x780
    for (const tabName of [/Nueva Audiencia/i, /Registros/i, /Procesos Masivos/i, /Estadísticas/i]) {
      await page.getByRole("tab", { name: tabName }).click();
      const overflow = await page.evaluate(
        () => document.documentElement.scrollWidth > window.innerWidth
      );
      expect(overflow).toBe(false);
    }

    await page.getByRole("tab", { name: /Nueva Audiencia/i }).click();

    // Simular apertura de teclado virtual IME vía visualViewport resize -> --ime-inset = 280px
    const insetOpen = await page.evaluate(() => {
      window.__LOKUS_VV_MOCK__.height = window.innerHeight - 280;
      window.__LOKUS_VV_MOCK__.__emit("resize");
      return document.documentElement.style.getPropertyValue("--ime-inset");
    });
    expect(insetOpen).toBe("280px");

    // Verificar que focusin en input/textarea programa scrollIntoView({ block: "center" })
    await page.locator("#observaciones").focus();
    await expect
      .poll(async () => {
        const calls = await page.evaluate(() => window.__LOKUS_SCROLL_INTO_VIEW_CALLS__);
        return calls.some((c) => c.id === "observaciones" && c.block === "center");
      })
      .toBe(true);

    // Simular cierre de teclado virtual -> --ime-inset vuelve a 0px y sin overflow
    const insetClosed = await page.evaluate(() => {
      window.__LOKUS_VV_MOCK__.height = window.innerHeight;
      window.__LOKUS_VV_MOCK__.__emit("resize");
      return {
        inset: document.documentElement.style.getPropertyValue("--ime-inset"),
        overflow: document.documentElement.scrollWidth > window.innerWidth,
      };
    });
    expect(insetClosed.inset).toBe("0px");
    expect(insetClosed.overflow).toBe(false);

    expect(errors).toEqual([]);
  });

  test("Procesos Masivos renderiza los 5 niveles de confianza, notas de incertidumbre y menú Enviar (Solo 100% vs 100% y ≥ 95%)", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await page.getByRole("tab", { name: /Procesos Masivos/i }).click();
    await page.getByLabel("Texto con múltiples audiencias").fill("CINCO_BANDAS");
    await page.getByRole("button", { name: "Analizar lote" }).click();

    // En Por revisar se muestran los 7 pendientes en orden consecutivo (incluyendo c-falta-100)
    const tarjetas = page.locator(".masivo-case-card");
    await expect(tarjetas).toHaveCount(7);

    // 1. Validar etiquetas exactas de los 5 niveles y .masivo-uncertainty-note solo cuando < 100%
    const card100 = page.locator('[data-caso-id="c-100"]');
    const card96 = page.locator('[data-caso-id="c-96"]');
    const cardDup94 = page.locator('[data-caso-id="c-dup-94"]');
    const card92 = page.locator('[data-caso-id="c-92"]');
    const card84 = page.locator('[data-caso-id="c-84"]');
    const card71 = page.locator('[data-caso-id="c-71"]');
    const cardFalta100 = page.locator('[data-caso-id="c-falta-100"]');

    await expect(cardFalta100).toBeVisible();
    await expect(cardFalta100.locator(".masivo-conf-pill")).toHaveText(
      "100% · Todo verificado · Información incompleta"
    );

    await expect(card100.locator(".masivo-conf-pill")).toHaveText("100% · Todo verificado");
    await expect(card100.locator(".masivo-uncertainty-note")).toHaveCount(0);

    await expect(card96.locator(".masivo-conf-pill")).toHaveText("96% · Seguro (riesgo mínimo)");
    await expect(card96.locator(".masivo-uncertainty-note")).toContainText("Requirió autoverificación por duda.");

    await expect(cardDup94.locator(".masivo-conf-pill")).toHaveText("94% · Seguro (revisar)");
    await expect(cardDup94.locator(".masivo-uncertainty-note")).toContainText("Posible duplicado");

    await expect(card92.locator(".masivo-conf-pill")).toHaveText("92% · Seguro (revisar)");
    await expect(card92.locator(".masivo-uncertainty-note")).toContainText("El texto indica hora pero quedó vacía.");

    await expect(card84.locator(".masivo-conf-pill")).toHaveText("84% · Poco seguro (revisar)");
    await expect(card84.locator(".masivo-uncertainty-note")).toContainText("Radicado con dígitos no verificados");

    await expect(card71.locator(".masivo-conf-pill")).toHaveText("71% · Baja seguridad");
    await expect(card71.locator(".masivo-uncertainty-note")).toContainText("marcadores de borrador");

    // 2. El disparador muestra solo los elegibles >= 95% en por_revisar (c-100 + c-96 = 2)
    const trigger = page.locator(".masivo-batch-send-trigger");
    await expect(trigger).toBeVisible();
    await expect(trigger.locator(".masivo-batch-count")).toHaveText("2");
    await expect(trigger).toHaveAttribute("aria-expanded", "false");

    // Abrir menú y verificar conteos de ambas opciones
    await trigger.click();
    await expect(trigger).toHaveAttribute("aria-expanded", "true");
    const menu = page.locator(".masivo-batch-send-menu");
    await expect(menu).toBeVisible();

    const item100 = menu.getByRole("menuitem", { name: /Solo 100% seguros/i });
    const item95 = menu.getByRole("menuitem", { name: /100% y ≥ 95% seguros/i });
    await expect(item100).toBeEnabled();
    await expect(item100).toContainText("(1)");
    await expect(item95).toBeEnabled();
    await expect(item95).toContainText("(2)");

    // Cerrar con Escape
    await page.keyboard.press("Escape");
    await expect(menu).toBeHidden();
    await expect(trigger).toHaveAttribute("aria-expanded", "false");

    // Reabrir y cerrar haciendo clic fuera
    await trigger.click();
    await expect(menu).toBeVisible();
    await page.locator(".masivo-title").click();
    await expect(menu).toBeHidden();

    // 3. Ejecutar "Solo 100% seguros": envía únicamente c-100 y deja c-96 en Por revisar
    await trigger.click();
    await item100.click();
    await expect(menu).toBeHidden();
    await expect(card100).toHaveCount(0);
    await expect(card96).toBeVisible();
    await expect(trigger.locator(".masivo-batch-count")).toHaveText("1");
    await expect(page.locator(".masivo-cap-pill")).toContainText("2/100");

    // 4. Al quedar solo c-96 (sin casos 100%), "Solo 100% seguros (0)" queda deshabilitada
    await trigger.click();
    await expect(item100).toBeDisabled();
    await expect(item100).toContainText("(0)");
    await expect(item95).toBeEnabled();
    await expect(item95).toContainText("(1)");

    // Ejecutar "100% y ≥ 95% seguros": envía c-96, oculta el disparador batch y conserva c-falta-100 sin enviar
    await item95.click();
    await expect(card96).toHaveCount(0);
    await expect(cardFalta100).toBeVisible();
    await expect(trigger).toHaveCount(0);
    await expect(page.locator(".masivo-cap-pill")).toContainText("3/100");

    const calls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__);
    expect(calls.masivoEnviar.map((c) => c.casoId)).toEqual(["c-100", "c-96"]);

    expect(errors).toEqual([]);
  });

  test("Procesos Masivos en móvil 360x780: menú Enviar sin desbordamiento, excluye duplicados y deshabilita Solo 100% cuando no hay casos 100%", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.setViewportSize({ width: 360, height: 780 });
    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await page.getByRole("tab", { name: /Procesos Masivos/i }).click();
    await page.getByLabel("Texto con múltiples audiencias").fill("SOLO_95_SIN_100");
    await page.getByRole("button", { name: "Analizar lote" }).click();

    // Aunque c-dup-excluido tenga 96%, está marcado con posible_duplicado y debe excluirse del lote (97% + 95% = 2)
    const trigger = page.locator(".masivo-batch-send-trigger");
    await expect(trigger).toBeVisible();
    await expect(trigger.locator(".masivo-batch-count")).toHaveText("2");

    await trigger.click();
    const menu = page.locator(".masivo-batch-send-menu");
    await expect(menu).toBeVisible();

    const item100 = menu.getByRole("menuitem", { name: /Solo 100% seguros/i });
    const item95 = menu.getByRole("menuitem", { name: /100% y ≥ 95% seguros/i });
    await expect(item100).toBeDisabled();
    await expect(item100).toContainText("(0)");
    await expect(item95).toBeEnabled();
    await expect(item95).toContainText("(2)");

    // Verificar cero desbordamiento horizontal en 360x780 con el menú desplegado
    const layoutMetrics = await page.evaluate(() => {
      const menuRect = document.querySelector(".masivo-batch-send-menu")?.getBoundingClientRect();
      return {
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
        menuRight: menuRect?.right ?? 0,
        menuLeft: menuRect?.left ?? -1,
      };
    });
    expect(layoutMetrics.scrollWidth).toBeLessThanOrEqual(layoutMetrics.innerWidth);
    expect(layoutMetrics.menuLeft).toBeGreaterThanOrEqual(0);
    expect(layoutMetrics.menuRight).toBeLessThanOrEqual(360);

    // Enviar 100% y >= 95%: envía c-97 y c-95 pero conserva c-dup-excluido en Por revisar
    await item95.click();
    await expect(page.locator('[data-caso-id="c-dup-excluido"]')).toBeVisible();
    await expect(trigger).toHaveCount(0);
    await expect(page.locator(".masivo-cap-pill")).toContainText("3/100");

    const calls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__);
    expect(calls.masivoEnviar.map((c) => c.casoId)).toEqual(["c-97", "c-95"]);

    expect(errors).toEqual([]);
  });

  test("Procesos Masivos compara duplicados internos lado a lado, salta al caso origen y responde en móvil sin desbordar", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await page.getByRole("tab", { name: /Procesos Masivos/i }).click();
    await page.getByLabel("Texto con múltiples audiencias").fill("DUPLICADO_INTERNO_LOTE");
    await page.getByRole("button", { name: "Analizar lote" }).click();

    const tabDuplicados = page.getByRole("tab", { name: /Duplicados/i });
    await expect(tabDuplicados).toContainText("1");
    await tabDuplicados.click();

    const cardDup = page.locator('[data-caso-id="c-media"]');
    await expect(cardDup).toBeVisible();
    await expect(cardDup.locator(".masivo-dup-pane")).toHaveCount(2);
    await expect(cardDup.locator(".masivo-dup-compare")).toContainText("Caso #1 (mismo lote)");
    await expect(cardDup.locator(".masivo-dup-compare")).toContainText("Caso 1 completo: Juicio oral");
    await expect(cardDup.locator(".masivo-dup-field.is-diff").first()).toBeVisible();

    // Ir al Caso #1 desde Duplicados cambia a Por revisar y resalta la tarjeta origen
    await cardDup.getByRole("button", { name: /Ir al Caso #1/i }).click();
    await expect(page.getByRole("tab", { name: /Por revisar/i })).toHaveAttribute("aria-selected", "true");
    await expect(page.locator('[data-caso-id="c-alta"]')).toHaveClass(/is-highlighted/);

    // Verificar en móvil 360x780 que las 4 pestañas y la comparación apilada no desbordan horizontalmente
    await page.setViewportSize({ width: 360, height: 780 });
    await tabDuplicados.click();
    await expect(cardDup.locator(".masivo-dup-compare")).toBeVisible();

    const mobileMetrics = await page.evaluate(() => {
      const panes = Array.from(document.querySelectorAll(".masivo-dup-pane")).map((el) =>
        el.getBoundingClientRect()
      );
      return {
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
        panesStacked: panes.length === 2 && panes[1].y > panes[0].y,
      };
    });
    expect(mobileMetrics.scrollWidth).toBeLessThanOrEqual(mobileMetrics.innerWidth);
    expect(mobileMetrics.panesStacked).toBe(true);

    // Descartar Caso #1 (contraparte) conserva el Caso #2 limpio y listo para editar, enviar o rechazar
    await cardDup.getByRole("button", { name: /Descartar #1 \(conservar este\)/i }).click();
    await expect(page.locator(".toast")).toContainText(
      "Caso #1 descartado como duplicado. Caso #2 queda disponible"
    );
    await expect(page.getByText("No hay posibles duplicados pendientes en este lote.")).toBeVisible();
    await expect(tabDuplicados).toContainText("0");

    await page.getByRole("tab", { name: /Por revisar/i }).click();
    const caso2Conservado = page.locator('[data-caso-id="c-media"]');
    await expect(caso2Conservado).toBeVisible();
    await expect(caso2Conservado.locator(".masivo-dup-compare")).toHaveCount(0);
    await expect(caso2Conservado).not.toContainText("Posible duplicado");
    await expect(caso2Conservado.getByRole("button", { name: "Editar" })).toBeVisible();
    await expect(caso2Conservado.getByRole("button", { name: "Falta info" })).toBeVisible();
    await expect(caso2Conservado.getByRole("button", { name: "Enviar" })).toBeVisible();

    const callsDup = await page.evaluate(() => window.__LOKUS_TEST_CALLS__);
    expect(callsDup.masivoConfirmarDuplicado.map((x) => x.casoId)).toEqual(["c-alta"]);

    expect(errors).toEqual([]);
  });

  test("Procesos Masivos muestra los casos en orden consecutivo del documento original sin saltar por confianza", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await page.getByRole("tab", { name: /Procesos Masivos/i }).click();
    await page.getByLabel("Texto con múltiples audiencias").fill("ORDEN_CONSECUTIVO");
    await page.getByRole("button", { name: "Analizar lote" }).click();

    const tarjetas = page.locator(".masivo-case-card");
    await expect(tarjetas).toHaveCount(4);

    // Aunque las confianzas sean 71%, 96%, 84%, 100%, debe mostrarse Caso #1 -> #2 -> #3 -> #4
    const numeros = await page.locator(".masivo-case-num").allTextContents();
    expect(numeros).toEqual(["Caso #1", "Caso #2", "Caso #3", "Caso #4"]);

    const ids = await tarjetas.evaluateAll((els) => els.map((el) => el.getAttribute("data-caso-id")));
    expect(ids).toEqual(["c-ord-1", "c-ord-2", "c-ord-3", "c-ord-4"]);

    // El envío masivo de >= 95% también respeta el orden consecutivo del documento (#2 antes que #4)
    const trigger = page.locator(".masivo-batch-send-trigger");
    await trigger.click();
    await page.getByRole("menuitem", { name: /100% y ≥ 95% seguros/i }).click();
    await expect(tarjetas).toHaveCount(2);

    const calls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__);
    expect(calls.masivoEnviar.map((c) => c.casoId)).toEqual(["c-ord-2", "c-ord-4"]);

    expect(errors).toEqual([]);
  });

  test("Procesos Masivos respeta prefers-reduced-motion en barra indeterminada y muestra mensaje de preparación sin orden cronológico", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (err) => errors.push(err.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await page.getByRole("tab", { name: /Procesos Masivos/i }).click();
    await page
      .getByLabel("Texto con múltiples audiencias")
      .fill("PREPARACION_LENTA ORDEN_CONSECUTIVO");
    await page.getByRole("button", { name: "Analizar lote" }).click();

    const progressWrap = page.locator(".masivo-progress-wrap");
    await expect(progressWrap).toBeVisible();
    await expect(progressWrap).toContainText("Organizando audiencias del documento con IA...");

    const bar = page.locator(".masivo-progress-fill.is-indeterminate");
    await expect(bar).toBeVisible();
    const styles = await bar.evaluate((el) => {
      const cs = window.getComputedStyle(el);
      const rect = el.getBoundingClientRect();
      return {
        animationName: cs.animationName,
        opacity: Number(cs.opacity),
        width: rect.width,
      };
    });
    expect(styles.animationName).toBe("none");
    expect(styles.opacity).toBeGreaterThan(0.4);
    expect(styles.width).toBeGreaterThan(100);

    // Resolver la preparación controlada después de verificar estilos para evitar carrera temporal
    await page.evaluate(() => window.__LOKUS_RESOLVE_PREPARACION__?.());

    // Tras finalizar la preparación y procesamiento, los 4 casos quedan en orden consecutivo
    await expect(page.locator(".masivo-case-card")).toHaveCount(4);
    expect(errors).toEqual([]);
  });

  test("Procesos Masivos muestra todos los pendientes en Por revisar sin huecos y usa Falta información como filtro rápido", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");

    await page.getByRole("tab", { name: /Procesos Masivos/i }).click();
    await page.getByLabel("Texto con múltiples audiencias").fill("FALTA_INFO_COMO_FILTRO");
    await page.getByRole("button", { name: "Analizar lote" }).click();

    const tabPorRevisar = page.getByRole("tab", { name: /Por revisar/i });
    const tabDuplicados = page.getByRole("tab", { name: /Duplicados/i });
    const tabFaltaInfo = page.getByRole("tab", { name: /Falta información/i });

    await expect(tabPorRevisar).toContainText("4");
    await expect(tabDuplicados).toContainText("1");
    await expect(tabFaltaInfo).toContainText("1");
    await expect(tabFaltaInfo.locator(".tab-count")).toHaveClass(/is-warn/);

    // En Por revisar se muestran los 4 casos en orden consecutivo sin saltarse el #2 (falta_info)
    const tarjetas = page.locator(".masivo-case-card");
    await expect(tarjetas).toHaveCount(4);
    const numeros = await page.locator(".masivo-case-num").allTextContents();
    expect(numeros).toEqual(["Caso #1", "Caso #2", "Caso #3", "Caso #4"]);

    const cardFalta = page.locator('[data-caso-id="c-flt-2"]');
    await expect(cardFalta).toHaveClass(/is-missing/);
    await expect(cardFalta).toContainText("Información incompleta");
    await expect(cardFalta).toContainText("Falta hora según el perfil del defensor.");

    // El menú Enviar en lote solo cuenta 1 elegible (c-flt-1): excluye falta_info (c-flt-2) y duplicado (c-flt-4)
    const trigger = page.locator(".masivo-batch-send-trigger");
    await expect(trigger.locator(".masivo-batch-count")).toHaveText("1");

    // Pestaña Falta información actúa como filtro de solo los casos falta_info
    await tabFaltaInfo.click();
    await expect(tarjetas).toHaveCount(1);
    await expect(page.locator(".masivo-case-num")).toHaveText(["Caso #2"]);
    await expect(cardFalta).toBeVisible();

    // Pestaña Duplicados actúa como filtro de posibles duplicados
    await tabDuplicados.click();
    await expect(tarjetas).toHaveCount(1);
    await expect(page.locator(".masivo-case-num")).toHaveText(["Caso #4"]);

    // Verificar en móvil 360x780 cero desbordamiento horizontal con las 4 subpestañas y filtro activo
    await page.setViewportSize({ width: 360, height: 780 });
    await tabPorRevisar.click();
    await expect(tarjetas).toHaveCount(4);
    const mobileOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth
    );
    expect(mobileOverflow).toBe(false);

    expect(errors).toEqual([]);
  });

  test("muestra botón Actualizar en escritorio cuando hay nueva versión Linux y restaura foco al cerrar", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.addInitScript(mockTauriInit, {
      actualizacionDisponible: {
        version_actual: "6.1.0",
        version_disponible: "6.2.0",
        hay_actualizacion: true,
        notas: "- Actualización automática en Fedora GNOME y KDE.\n- Mejoras de estabilidad.",
        url_release: "https://github.com/Trsitamskull/Lokus/releases/tag/v6.2.0",
        apk_url: null,
        apk_nombre: null,
        apk_sha256: null,
        plataforma: "linux",
        repo_fedora_configurado: true,
        tiene_tienda_linux: true,
        comando_actualizacion_linux: "sudo dnf upgrade --refresh",
      },
    });
    await page.goto("/");

    const btnActualizar = page.locator(".update-trigger-btn");
    await expect(btnActualizar).toBeVisible();
    await expect(btnActualizar).toContainText("Actualizar");

    await btnActualizar.click();
    const dialogo = page.locator("dialog[open]");
    await expect(dialogo).toBeVisible();
    await expect(dialogo).toContainText("Nueva versión de Lokus disponible");
    await expect(dialogo).toContainText("v6.1.0");
    await expect(dialogo).toContainText("v6.2.0");
    await expect(dialogo).toContainText("Actualización automática en Fedora GNOME y KDE.");
    await expect(dialogo).toContainText("sudo dnf upgrade --refresh");
    await expect(dialogo.getByRole("button", { name: "Ver en GitHub" })).toBeVisible();

    // Pulsar "Ver en GitHub" invoca apertura nativa desde Rust (no target="_blank")
    await dialogo.getByRole("button", { name: "Ver en GitHub" }).click();
    const urlsAbiertas = await page.evaluate(
      () => window.__LOKUS_TEST_CALLS__.abrirUrlActualizacion
    );
    expect(urlsAbiertas).toEqual(["https://github.com/Trsitamskull/Lokus/releases/tag/v6.2.0"]);

    // Cerrar con "Más tarde" debe restaurar el foco al botón Actualizar
    await dialogo.getByRole("button", { name: "Más tarde" }).click();
    await expect(dialogo).toBeHidden();
    await expect(btnActualizar).toBeFocused();

    // Reabrir y lanzar tienda del sistema
    await btnActualizar.click();
    await dialogo.getByRole("button", { name: "Abrir actualizaciones del sistema" }).click();
    await expect(dialogo).toBeHidden();
    await expect(page.locator(".toast")).toContainText("Abriendo GNOME Software");
    const calls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__.abrirTiendaLinux);
    expect(calls).toBe(1);

    expect(errors).toEqual([]);
  });

  test("Linux sin repo configurado ofrece descarga nativa en GitHub sin abrir tienda del sistema", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.addInitScript(mockTauriInit, {
      actualizacionDisponible: {
        version_actual: "6.1.0",
        version_disponible: "6.2.0",
        hay_actualizacion: true,
        notas: "Nueva versión.",
        url_release: "https://github.com/Trsitamskull/Lokus/releases/tag/v6.2.0",
        apk_url: null,
        apk_nombre: null,
        apk_sha256: null,
        plataforma: "linux",
        repo_fedora_configurado: false,
        tiene_tienda_linux: false,
        comando_actualizacion_linux: null,
      },
    });
    await page.goto("/");

    await page.locator(".update-trigger-btn").click();
    const dialogo = page.locator("dialog[open]");
    await expect(dialogo).toBeVisible();
    await expect(dialogo).toContainText("Esta copia en Linux se instaló manualmente");
    await expect(dialogo).not.toContainText("curl");
    await expect(
      dialogo.getByRole("button", { name: "Abrir actualizaciones del sistema" })
    ).toHaveCount(0);

    await dialogo.getByRole("button", { name: "Abrir página de descarga" }).click();
    const urls = await page.evaluate(
      () => window.__LOKUS_TEST_CALLS__.abrirUrlActualizacion
    );
    expect(urls).toEqual(["https://github.com/Trsitamskull/Lokus/releases/tag/v6.2.0"]);
    expect(errors).toEqual([]);
  });

  test("móvil 360x780 con botón Actualizar visible mide 40x40, no desborda y abre GitHub vía puente Android", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.setViewportSize({ width: 360, height: 780 });
    await page.addInitScript(mockTauriInit, {
      actualizacionDisponible: {
        version_actual: "6.1.0",
        version_disponible: "6.2.0",
        hay_actualizacion: true,
        notas: "Nueva versión Android lista.",
        url_release: "https://github.com/Trsitamskull/Lokus/releases/tag/v6.2.0",
        apk_url: "https://github.com/Trsitamskull/Lokus/releases/download/v6.2.0/Lokus_6.2.0_android_arm64.apk",
        apk_nombre: "Lokus_6.2.0_android_arm64.apk",
        apk_sha256: null,
        plataforma: "android",
        repo_fedora_configurado: false,
        tiene_tienda_linux: false,
        comando_actualizacion_linux: null,
      },
    });
    await page.addInitScript(() => {
      window.__LOKUS_ANDROID_EXTERNAL_URLS__ = [];
      window.LokusAndroid = {
        isAvailable: () => true,
        openExternalAuthUrl: (url) => {
          window.__LOKUS_ANDROID_EXTERNAL_URLS__.push(url);
          return true;
        },
      };
    });
    await page.goto("/");

    const btnActualizar = page.locator(".update-trigger-btn");
    await expect(btnActualizar).toBeVisible();

    const box = await btnActualizar.boundingBox();
    expect(box).not.toBeNull();
    expect(Math.round(box.width)).toBe(40);
    expect(Math.round(box.height)).toBe(40);

    const mobileOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth
    );
    expect(mobileOverflow).toBe(false);

    await btnActualizar.click();
    const dialogo = page.locator("dialog[open]");
    await expect(dialogo).toBeVisible();
    await expect(dialogo).toContainText("v6.2.0");

    const btnGitHub = dialogo.getByRole("button", { name: "Ver descarga en GitHub" });
    await expect(btnGitHub).toBeVisible();
    await btnGitHub.click();

    const opened = await page.evaluate(() => window.__LOKUS_ANDROID_EXTERNAL_URLS__);
    expect(opened).toEqual(["https://github.com/Trsitamskull/Lokus/releases/tag/v6.2.0"]);

    expect(errors).toEqual([]);
  });

  test("Android 360x780 descarga con SHA-256, guía permiso y lanza instalador nativo", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    const shaValido = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
    await page.setViewportSize({ width: 360, height: 780 });
    await page.addInitScript(mockTauriInit, {
      actualizacionDisponible: {
        version_actual: "6.1.0",
        version_disponible: "6.2.0",
        hay_actualizacion: true,
        notas: "Instalador directo Android.",
        url_release: "https://github.com/Trsitamskull/Lokus/releases/tag/v6.2.0",
        apk_url:
          "https://github.com/Trsitamskull/Lokus/releases/download/v6.2.0/Lokus_6.2.0_android_arm64.apk",
        apk_nombre: "Lokus_6.2.0_android_arm64.apk",
        apk_sha256: shaValido,
        plataforma: "android",
        repo_fedora_configurado: false,
        tiene_tienda_linux: false,
        comando_actualizacion_linux: null,
      },
    });
    await page.addInitScript(() => {
      window.__LOKUS_ANDROID_INSTALL_CALLS__ = [];
      window.LokusAndroid = {
        isAvailable: () => true,
        installUpdateApk: (fileName) => {
          window.__LOKUS_ANDROID_INSTALL_CALLS__.push(fileName);
          if (window.__LOKUS_ANDROID_INSTALL_CALLS__.length === 1) {
            return JSON.stringify({
              ok: false,
              needsPermission: true,
              message:
                "Activa 'Permitir desde esta fuente' para Lokus y vuelve a pulsar Descargar e instalar.",
            });
          }
          return JSON.stringify({ ok: true });
        },
      };
    });
    await page.goto("/");

    const btnActualizar = page.locator(".update-trigger-btn");
    await expect(btnActualizar).toBeVisible();
    await btnActualizar.click();

    const dialogo = page.locator("dialog[open]");
    await expect(dialogo).toBeVisible();
    const btnInstalar = dialogo.getByRole("button", { name: "Descargar e instalar" });
    await expect(btnInstalar).toBeVisible();
    await expect(dialogo.getByRole("button", { name: "Ver en GitHub" })).toBeVisible();

    const mobileOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth
    );
    expect(mobileOverflow).toBe(false);

    // Primera pulsación: Android pide permiso de orígenes desconocidos -> modal sigue abierto con guía
    await btnInstalar.click();
    await expect(dialogo).toBeVisible();
    await expect(dialogo.locator(".update-status-note")).toContainText(
      "Permitir desde esta fuente"
    );

    // Segunda pulsación tras conceder permiso -> reutiliza el APK ya descargado (1 sola descarga), lanza instalador y cierra modal
    await btnInstalar.click();
    await expect(dialogo).toBeHidden();
    await expect(page.locator(".toast")).toContainText("Abriendo instalador de Android");

    const calls = await page.evaluate(() => ({
      descargas: window.__LOKUS_TEST_CALLS__.descargarApkActualizacion,
      nativo: window.__LOKUS_ANDROID_INSTALL_CALLS__,
    }));
    expect(calls.descargas).toHaveLength(1);
    expect(calls.descargas[0]).toEqual({
      url: "https://github.com/Trsitamskull/Lokus/releases/download/v6.2.0/Lokus_6.2.0_android_arm64.apk",
      nombreArchivo: "Lokus_6.2.0_android_arm64.apk",
      sha256Esperado: shaValido,
    });
    expect(calls.nativo).toEqual([
      "Lokus_6.2.0_android_arm64.apk",
      "Lokus_6.2.0_android_arm64.apk",
    ]);

    expect(errors).toEqual([]);
  });

  test("Modo demo offline carga escenarios sintéticos en escritorio y móvil sin errores ni desbordamiento", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.goto("/?demo=1&page=masivo&theme=dark&bar=0");
    await page.waitForFunction(
      () => document.documentElement.dataset.lokusDemoReady === "masivo",
      null,
      { timeout: 15000 }
    );

    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    await expect(page.locator(".masivo-case-card")).toHaveCount(6);
    await expect(page.locator('[data-caso-id="demo-c1"]')).toContainText(
      "CARLOS DEMO PRUEBA"
    );
    const desktopOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth > document.documentElement.clientWidth + 1
    );
    expect(desktopOverflow).toBe(false);

    await page.setViewportSize({ width: 360, height: 780 });
    await page.goto("/?demo=1&page=masivo-duplicados&theme=light&bar=0");
    await page.waitForFunction(
      () => document.documentElement.dataset.lokusDemoReady === "masivo-duplicados",
      null,
      { timeout: 15000 }
    );

    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
    await expect(page.locator(".masivo-dup-compare")).toBeVisible();
    const mobileOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth > document.documentElement.clientWidth + 1
    );
    expect(mobileOverflow).toBe(false);

    expect(errors).toEqual([]);
  });

  test("Masivo: botón 'No es audiencia' descarta bloque sin invocar rechazo por falta de info ni desbordar en móvil", async ({
    page,
  }) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });

    await page.setViewportSize({ width: 360, height: 780 });
    await page.addInitScript(mockTauriInit, { configured: true });
    await page.goto("/");
    await expect(page.getByRole("tab", { name: /Procesos Masivos/i })).toBeVisible();

    await page.getByRole("tab", { name: /Procesos Masivos/i }).click();
    await page
      .locator(".masivo-textarea")
      .fill("1. Resumen Ejecutivo de Gestión\n\nAudiencia real 200016001075202600333");
    await page.getByRole("button", { name: "Analizar lote" }).click();

    await expect(page.locator(".masivo-case-card")).toHaveCount(3);
    const mobileOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth > document.documentElement.clientWidth + 1
    );
    expect(mobileOverflow).toBe(false);

    const card1 = page.locator('[data-caso-id="c-alta"]');
    await card1.getByRole("button", { name: "No es audiencia" }).click();

    await expect(page.locator('[data-caso-id="c-alta"]')).toHaveCount(0);
    await expect(page.locator(".masivo-case-card")).toHaveCount(2);
    await expect(page.locator(".toast")).toContainText("No es audiencia");

    const calls = await page.evaluate(() => window.__LOKUS_TEST_CALLS__);
    expect(calls.masivoNoAudiencia).toEqual([
      { casoId: "c-alta", comentarioUsuario: null },
    ]);
    expect(calls.masivoRechazar).toHaveLength(0);

    expect(errors).toEqual([]);
  });
});
