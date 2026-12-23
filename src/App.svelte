<script>
  import { onMount, tick } from "svelte";
  import { invoke as tauriInvoke } from "@tauri-apps/api/core";
  import { listen as tauriListen } from "@tauri-apps/api/event";
  import {
    FileText,
    List,
    PanelLeftClose,
    PanelLeftOpen,
    BarChart3,
    Layers,
    Share2,
    Package,
    FileSpreadsheet,
    UserCheck,
    User,
    Pencil,
    Settings,
    ArrowUpCircle,
  } from "@lucide/svelte";
  import {
    TIPOS_AUDIENCIA,
    MOTIVOS_LABELS,
    JUZGADOS_BASE,
    normalizarClaveCatalogo,
    generarNombrePlanilla,
  } from "./lib/constants.js";
  import Sidebar from "./lib/components/Sidebar.svelte";
  import AudienciaForm from "./lib/components/AudienciaForm.svelte";
  import RegistrosTable from "./lib/components/RegistrosTable.svelte";
  import EstadisticasView from "./lib/components/EstadisticasView.svelte";
  import ProcesosMasivosView from "./lib/components/ProcesosMasivosView.svelte";
  import Modals from "./lib/components/Modals.svelte";

  // Navegación y archivos
  let vistaActiva = $state("formulario"); // "formulario" | "listado" | "masivo" | "estadisticas"
  let sidebarMobileOpen = $state(false);
  let sidebarColapsada = $state(false);
  let archivoActual = $state(null);
  let archivosDisponibles = $state([]);
  let carpetasDisponibles = $state([]);
  let ordenCarpetas = $state([]);
  let coloresCarpetas = $state({});
  let registros = $state([]);
  let defensorArchivo = $state("");
  let defensores = $state([]);
  let juzgadosGuardados = $state([]);
  let tiposGuardados = $state([]);
  let totales = $state({
    num_registros: 0,
    total_si: 0,
    total_no: 0,
    totales_motivos: [0, 0, 0, 0, 0, 0, 0, 0],
  });

  // Estadísticas globales / mensuales
  let statsMesSeleccionado = $state(""); // "" = todos los meses, o "YYYY-MM"
  let statsArchivoFiltro = $state(""); // "" = todas las planillas
  let statsDefensorFiltro = $state(""); // "" = todos los defensores
  let estadisticas = $state({
    total_audiencias: 0,
    total_si: 0,
    total_no: 0,
    efectividad_pct: 0,
    totales_motivos: [0, 0, 0, 0, 0, 0, 0, 0],
    total_planillas: 0,
    total_planillas_con_datos: 0,
    meses_disponibles: [],
    planillas: [],
    defensores_disponibles: [],
    por_defensor: [],
  });
  let cargandoEstadisticas = $state(false);

  // Formulario
  let radicado = $state("");
  let juzgadoSeleccionado = $state("");
  let juzgadoOtra = $state("");
  let tipoSeleccionado = $state("");
  let tipoOtra = $state("");
  let realizada = $state(""); // "SI" | "NO" | ""
  let fecha = $state("");
  let hora = $state("");
  let minuto = $state("");
  let motivoSeleccionado = $state("");
  let observaciones = $state("");
  let inputRadicadoEl = $state(null);
  let formResetTick = $state(0);

  // Aprendizaje de la IA: foto de lo que propuso el autocompletado para compararlo al guardar
  let iaSnapshot = $state(null); // { texto, prediccion } | null
  let aprendizaje = $state({
    aciertos: 0,
    total_correcciones: 0,
    total_reglas: 0,
    pendientes_exportar: 0,
    pendientes_ia: 0,
    pendientes_uso: 0,
    total_audiencias_contabilizadas: 0,
    puede_exportar: false,
    aclaracion_pendiente: null,
  });
  let exportandoAprendizaje = $state(false);
  let diagnosticoIa = $state(null);
  let cargandoDiagnosticoIa = $state(false);
  let ambitoDiagnosticoIa = $state("*");
  let consolidandoIa = $state(false);
  let loteMasivo = $state(null);
  let capacidadPlanilla = $state(null);
  let procesandoMasivo = $state(false);
  let mensajePreparacionMasivo = $state("");
  let progresoPreparacionMasivo = $state(null);
  let loteMasivoPendientes = $derived(
    (loteMasivo?.casos ?? []).filter(
      (c) =>
        c.estado === "por_revisar" ||
        c.estado === "falta_info" ||
        c.estado === "error"
    ).length
  );
  let respondiendoAclaracion = $state(false);
  let aclaracionOcultadaId = $state("");
  let driveEstado = $state(null);
  let sincronizandoDrive = $state(false);
  let conectandoDrive = $state(false);
  let errorDrive = $state("");
  let driveClientIdDraft = $state("");
  let driveAvatarError = $state(false);
  let infoActualizacion = $state(null);
  let abriendoTiendaLinux = $state(false);
  let descargandoActualizacion = $state(false);
  let mensajeEstadoActualizacion = $state("");
  let apkDescargadoVerificado = $state(null); // { url, nombre, sha256, archivo } | null

  let nombreCuentaCorto = $derived.by(() => {
    const nombre = String(driveEstado?.nombre || "").trim();
    if (nombre) {
      return nombre.split(/\s+/)[0];
    }
    const email = String(driveEstado?.email || "").trim();
    if (email.includes("@")) {
      return email.split("@")[0];
    }
    return "Cuenta";
  });

  let inicialesCuenta = $derived.by(() => {
    const nombre = String(driveEstado?.nombre || "").trim();
    const email = String(driveEstado?.email || "").trim();
    const fuente = nombre || (email.includes("@") ? email.split("@")[0] : email);
    if (!fuente) return "G";
    const partes = fuente.split(/[\s._-]+/).filter(Boolean);
    if (partes.length >= 2) {
      return `${partes[0][0]}${partes[1][0]}`.toUpperCase();
    }
    return fuente.slice(0, 2).toUpperCase();
  });

  // Edición
  let modoEdicion = $state(false);
  let filaEditando = $state(null);
  let numeroEditando = $state(null);
  let radicadoEditando = $state("");
  let edicionOriginalPayload = $state("");

  // Modales y confirmaciones
  let modalActivo = $state(null);
  let nombreNuevoArchivo = $state("");
  let nombreNuevoEditadoManual = $state(false);
  let defensorNuevoArchivo = $state("");
  let carpetaNuevoArchivo = $state("");
  let errorModalCrear = $state("");
  let errorModalDefensor = $state("");
  let archivoEditarTarget = $state("");
  let archivoEditarNombre = $state("");
  let archivoEditarDefensor = $state("");
  let archivoEditarDefensorInicial = $state("");
  let archivoEditarCarpeta = $state("");
  let archivoEditarCarpetaInicial = $state("");
  let errorModalEditarArchivo = $state("");
  let guardandoEdicionArchivo = $state(false);
  let carpetaPadreNueva = $state("");
  let nombreNuevaCarpeta = $state("");
  let colorNuevaCarpeta = $state("");
  let carpetaRenombrarActual = $state("");
  let carpetaRenombrarNueva = $state("");
  let colorCarpetaRenombrar = $state("");
  let colorCarpetaTarget = $state("");
  let colorCarpetaEditando = $state("");
  let errorModalCarpeta = $state("");
  let archivoMoverTarget = $state("");
  let carpetaDestinoMover = $state("");
  let carpetaDestinoNueva = $state("");
  let errorModalMover = $state("");
  let eliminarTargetNombre = $state("");
  let eliminarTargetResumen = $state(null);
  let eliminarCarpetaTarget = $state(null);
  let conservarEstadisticasAlEliminar = $state(true);
  let portabilidadTab = $state("exportar");
  let tipoExportacion = $state("completo");
  let exportandoPaquete = $state(false);
  let archivoImportNombre = $state("");
  let archivoImportB64 = $state("");
  let inspeccionImportacion = $state(null);
  let errorImportacion = $state("");
  let modoConflictoImport = $state("omitir");
  let importarConfigPaquete = $state(true);
  let importandoPaquete = $state(false);
  let confirmacionPendiente = $state(null);
  let ejecutandoConfirmacion = $state(false);
  let duplicadoDetectado = $state(null);
  let ultimoPermitirHoraVacia = $state(false);

  // Filtros tabla
  let filtroBusqueda = $state("");
  let filtroEstado = $state("TODOS");
  let filtroMotivo = $state("");

  // Defensores y respaldos
  let defensorTargetArchivo = $state(null);
  let defensorTargetNombre = $state("");
  let filtroDefensores = $state("");
  let nuevoDefensorDirectorio = $state("");
  let defensorEditando = $state(null);
  let defensorEditandoValor = $state("");
  let defensorPlanillaDraft = $state("");
  let errorDefensores = $state("");
  let respaldosArchivo = $state([]);
  let respaldosTarget = $state("");
  let cargandoRespaldos = $state(false);

  // IA y configuración
  let textoIa = $state("");
  let procesandoIa = $state(false);
  let errorIa = $state("");
  let nuevaOpenAiKey = $state("");
  let nuevaGeminiKey = $state("");
  let mostrarOpenAiKey = $state(false);
  let mostrarGeminiKey = $state(false);

  let settings = $state({
    provider: "openai",
    openai_model: "gpt-5-mini",
    gemini_model: "gemini-2.5-flash",
    theme: "dark",
    consolidacion_ia_activa: true,
    usar_resumen_consolidado: true,
  });

  let aiStatus = $state({
    configured: false,
    provider: "openai",
    model: "gpt-5-mini",
    has_openai_key: false,
    has_gemini_key: false,
    masked_openai_key: "",
    masked_gemini_key: "",
  });

  let toast = $state(null);
  let toastTimer = null;

  function normalizarNombreDefensor(nombre) {
    return String(nombre || "").trim().replace(/\s+/g, " ");
  }

  function errorPuenteTauriNoDisponible(error) {
    const msg = String(error || "");
    return (
      msg.includes("reading 'invoke'") ||
      msg.includes("__TAURI_INTERNALS__") ||
      msg.toLowerCase().includes("tauri") && msg.toLowerCase().includes("not available")
    );
  }

  function resolverInvokeGlobal() {
    if (typeof window === "undefined") return null;
    const invokeCore = window.__TAURI__?.core?.invoke;
    if (typeof invokeCore === "function") return invokeCore;
    const invokeLegacy = window.__TAURI__?.invoke;
    if (typeof invokeLegacy === "function") return invokeLegacy;
    return null;
  }

  async function invoke(command, payload = {}) {
    try {
      return await tauriInvoke(command, payload);
    } catch (error) {
      const invokeGlobal = resolverInvokeGlobal();
      if (invokeGlobal && errorPuenteTauriNoDisponible(error)) {
        return await invokeGlobal(command, payload);
      }
      throw error;
    }
  }

  function mostrarToast(mensaje, tipo = "info", duracion = 3000) {
    if (toastTimer) clearTimeout(toastTimer);
    toast = { mensaje, tipo };
    toastTimer = setTimeout(() => {
      toast = null;
    }, duracion);
  }

  function obtenerPuenteAndroid() {
    if (typeof window === "undefined") return null;
    const puente = window.LokusAndroid;
    return puente && typeof puente === "object" ? puente : null;
  }

  async function entregarArchivoExportadoEnAndroid(ruta, mensajeEscritorio, duracion = 4500) {
    const puente = obtenerPuenteAndroid();
    const tieneShare = typeof puente?.shareFile === "function";
    const tieneSave = typeof puente?.saveToDownloadsAndShare === "function";
    if (!puente || (!tieneShare && !tieneSave)) {
      mostrarToast(mensajeEscritorio, "success", duracion);
      return;
    }
    try {
      const archivo = await invoke("cmd_leer_archivo_exportado", { ruta });
      const rawRes = tieneShare
        ? puente.shareFile(archivo.contenido_b64, archivo.nombre, archivo.mime)
        : puente.saveToDownloadsAndShare(archivo.contenido_b64, archivo.nombre, archivo.mime, true);
      let res = null;
      try {
        res = typeof rawRes === "string" ? JSON.parse(rawRes) : rawRes;
      } catch (_) {}
      if (res?.ok) {
        invoke("cmd_limpiar_archivo_exportado", { ruta }).catch(() => {});
        mostrarToast(
          res.savedLocation
            ? `Guardado en ${res.savedLocation}`
            : `Listo para compartir o guardar: ${archivo.nombre}`,
          "success",
          5000
        );
        return;
      }
      if (res?.error) {
        mostrarToast(`Copia local guardada. Aviso al compartir: ${res.error}`, "info", 5000);
        return;
      }
    } catch (err) {
      mostrarToast(
        `Copia guardada internamente (${ruta}). No se pudo abrir el menú de compartir: ${err}`,
        "info",
        5000
      );
      return;
    }
    mostrarToast(mensajeEscritorio, "success", duracion);
  }

  function aplicarTema(tema) {
    document.documentElement.setAttribute("data-theme", tema);
    const meta = document.querySelector('meta[name="color-scheme"]');
    if (meta) meta.content = tema;
    try {
      localStorage.setItem("color-scheme", tema);
    } catch (_) {}
    try {
      obtenerPuenteAndroid()?.setTheme?.(tema === "light");
    } catch (_) {}
    settings.theme = tema;
  }

  async function toggleTema() {
    const nuevo = settings.theme === "dark" ? "light" : "dark";
    aplicarTema(nuevo);
    try {
      const res = await invoke("cmd_guardar_tema", { tema: nuevo });
      aiStatus = res.status;
    } catch (_) {}
  }

  async function cargarConfigInicial() {
    try {
      const res = await invoke("cmd_obtener_config");
      settings = {
        provider: res.provider || "openai",
        openai_model: res.openai_model || "gpt-5-mini",
        gemini_model: res.gemini_model || "gemini-2.5-flash",
        theme: res.theme || "dark",
        consolidacion_ia_activa: Boolean(res.consolidacion_ia_activa ?? true),
        usar_resumen_consolidado: Boolean(res.usar_resumen_consolidado ?? true),
      };
      defensores = res.defensores || [];
      juzgadosGuardados = res.juzgados || [];
      tiposGuardados = res.tipos_audiencia || [];
      aiStatus = res.status;
      aplicarTema(settings.theme);
    } catch (_) {
      aplicarTema(settings.theme || "dark");
    }
  }

  async function refrescarListaArchivos() {
    try {
      const [archivos, carpetas, orden, colores] = await Promise.all([
        invoke("cmd_listar_archivos"),
        invoke("cmd_listar_carpetas"),
        invoke("cmd_obtener_orden_carpetas"),
        invoke("cmd_obtener_colores_carpetas"),
      ]);
      archivosDisponibles = archivos;
      carpetasDisponibles = carpetas;
      ordenCarpetas = orden;
      coloresCarpetas = colores || {};
    } catch (_) {}
  }

  async function recargarArchivoActual() {
    if (!archivoActual) return;
    try {
      const res = await invoke("cmd_leer_archivo", { nombre: archivoActual });
      registros = res.registros;
      totales = res.totales;
      defensorArchivo = res.defensor || "";
    } catch (e) {
      mostrarToast(`Error leyendo archivo: ${e}`, "error");
    }
  }

  async function cargarEstadisticas() {
    cargandoEstadisticas = true;
    try {
      let anio = null;
      let mes = null;
      if (statsMesSeleccionado && statsMesSeleccionado.includes("-")) {
        const [yStr, mStr] = statsMesSeleccionado.split("-");
        const yNum = Number.parseInt(yStr, 10);
        const mNum = Number.parseInt(mStr, 10);
        if (Number.isFinite(yNum) && Number.isFinite(mNum)) {
          anio = yNum;
          mes = mNum;
        }
      }
      const resStats = await invoke("cmd_obtener_estadisticas", {
        anio,
        mes,
        archivo: statsArchivoFiltro || null,
        defensor: statsDefensorFiltro || null,
      });
      if (resStats && typeof resStats === "object") {
        estadisticas = resStats;
      }
    } catch (e) {
      mostrarToast(`Error calculando estadísticas: ${e}`, "error");
    } finally {
      cargandoEstadisticas = false;
    }
  }

  function cambiarVista(destino) {
    vistaActiva = destino;
    if (destino === "estadisticas") {
      cargarEstadisticas();
    } else if (destino === "masivo") {
      cargarCapacidadPlanilla(loteMasivo?.archivo_destino || archivoActual);
    }
  }

  async function abrirPlanillaDesdeStats(nombreArchivo) {
    if (!archivosDisponibles.includes(nombreArchivo)) {
      mostrarToast(
        "Planilla archivada: solo se conservan sus estadísticas en el historial (el archivo Excel fue eliminado).",
        "info",
        3800
      );
      return;
    }
    await seleccionarArchivo(nombreArchivo);
    vistaActiva = "listado";
  }

  function solicitarEliminarArchivada(arch) {
    abrirConfirmacion(
      "Eliminar estadística archivada",
      `¿Eliminar del historial el resumen archivado de '${arch.archivo}' (${arch.num_registros} audiencias)?`,
      "Eliminar del historial",
      true,
      async () => {
        try {
          await invoke("cmd_eliminar_estadistica_archivada", { id: arch.id });
          if (statsArchivoFiltro === arch.archivo) {
            statsArchivoFiltro = "";
          }
          await cargarEstadisticas();
          mostrarToast("Resumen archivado eliminado del historial", "info");
        } catch (e) {
          mostrarToast(String(e), "error");
        }
      }
    );
  }

  async function copiarResumenEstadisticas() {
    if (!estadisticas || estadisticas.total_audiencias === 0) return;
    const mesObj = estadisticas.meses_disponibles.find(
      (m) => `${m.anio}-${String(m.mes).padStart(2, "0")}` === statsMesSeleccionado
    );
    const periodo = mesObj ? mesObj.etiqueta : "Todos los meses";
    const defEtiqueta =
      statsDefensorFiltro === "__SIN_ASIGNAR__"
        ? "Sin defensor asignado"
        : statsDefensorFiltro;
    const alcance = statsArchivoFiltro
      ? `Planilla ${statsArchivoFiltro}`
      : defEtiqueta
        ? `Defensor: ${defEtiqueta}`
        : `Todas las planillas (${estadisticas.total_planillas})`;
    const causalesTexto = MOTIVOS_LABELS.map(
      (m, i) => `  - ${m}: ${estadisticas.totales_motivos[i] ?? 0}`
    ).join("\n");

    const resumen = [
      `RESUMEN DE AUDIENCIAS — LOKUS JUDICIAL`,
      `Periodo: ${periodo}`,
      `Alcance: ${alcance}`,
      `Total audiencias: ${estadisticas.total_audiencias}`,
      `Realizadas (SI): ${estadisticas.total_si} (${estadisticas.efectividad_pct.toFixed(1)}%)`,
      `Aplazadas (NO): ${estadisticas.total_no}`,
      `Causales de aplazamiento:`,
      causalesTexto,
    ].join("\n");

    try {
      await navigator.clipboard.writeText(resumen);
      mostrarToast("Resumen mensual copiado al portapapeles", "success");
    } catch (_) {
      let copiadoNativo = false;
      try {
        copiadoNativo = Boolean(obtenerPuenteAndroid()?.copyText?.(resumen));
      } catch (_) {}
      if (copiadoNativo) {
        mostrarToast("Resumen mensual copiado al portapapeles", "success");
      } else {
        mostrarToast("No se pudo copiar al portapapeles", "error");
      }
    }
  }

  function limpiarFormulario() {
    radicado = "";
    juzgadoSeleccionado = "";
    juzgadoOtra = "";
    tipoSeleccionado = "";
    tipoOtra = "";
    realizada = "";
    fecha = "";
    hora = "";
    minuto = "";
    motivoSeleccionado = "";
    observaciones = "";
    iaSnapshot = null;
    formResetTick += 1;
    inputRadicadoEl?.focus();
  }

  function aplicarCancelacionEdicion() {
    modoEdicion = false;
    filaEditando = null;
    numeroEditando = null;
    radicadoEditando = "";
    edicionOriginalPayload = "";
    limpiarFormulario();
  }

  function hayCambiosEdicionSinGuardar() {
    if (!modoEdicion || !edicionOriginalPayload) return false;
    return JSON.stringify(construirPayloadFormulario()) !== edicionOriginalPayload;
  }

  function cancelarEdicion(forzar = false) {
    if (!forzar && hayCambiosEdicionSinGuardar()) {
      abrirConfirmacion(
        "Descartar cambios sin guardar",
        `Tienes modificaciones sin guardar en el registro #${numeroEditando}. ¿Descartar los cambios y salir de la edición?`,
        "Descartar cambios",
        true,
        () => {
          aplicarCancelacionEdicion();
        }
      );
      return;
    }
    aplicarCancelacionEdicion();
  }

  function construirPayloadFormulario() {
    const tipoFinal =
      tipoSeleccionado === "Otra" ? tipoOtra.trim() : tipoSeleccionado.trim();
    const juzgadoFinal =
      juzgadoSeleccionado === "Otra"
        ? juzgadoOtra.trim()
        : juzgadoSeleccionado.trim();
    const h = hora.trim();
    const m = minuto.trim();
    const horaFinal =
      !h && !m
        ? ""
        : `${(h || "00").padStart(2, "0")}:${(m || "00").padStart(2, "0")}`;

    return {
      radicado: radicado.trim(),
      tipo: tipoFinal,
      fecha: fecha.trim(),
      hora: horaFinal,
      juzgado: juzgadoFinal,
      realizada,
      motivo: realizada === "NO" ? motivoSeleccionado : "",
      observaciones: observaciones.trim(),
    };
  }

  async function guardarOActualizar(permitirHoraVacia = false, permitirDuplicado = false) {
    if (!archivoActual) {
      mostrarToast("Selecciona o crea un archivo en el panel izquierdo", "error");
      return;
    }

    ultimoPermitirHoraVacia = permitirHoraVacia;
    const datos = construirPayloadFormulario();

    try {
      if (modoEdicion && filaEditando) {
        totales = await invoke("cmd_actualizar_audiencia", {
          nombreArchivo: archivoActual,
          filaExcel: filaEditando,
          radicadoEsperado: radicadoEditando,
          datos,
          permitirHoraVacia,
          permitirDuplicado,
        });
        await recargarArchivoActual();
        modoEdicion = false;
        filaEditando = null;
        numeroEditando = null;
        radicadoEditando = "";
        edicionOriginalPayload = "";
        duplicadoDetectado = null;
        limpiarFormulario();
        modalActivo = null;
        mostrarToast("Registro actualizado en Excel", "success");
        cargarResumenAprendizaje();
        programarAutoSyncDrive();
      } else {
        const snapshotIa = iaSnapshot;
        totales = await invoke("cmd_guardar_audiencia", {
          nombreArchivo: archivoActual,
          datos,
          permitirHoraVacia,
          permitirDuplicado,
        });
        await recargarArchivoActual();
        duplicadoDetectado = null;
        limpiarFormulario();
        modalActivo = null;
        mostrarToast("Audiencia registrada correctamente", "success");
        if (snapshotIa) {
          registrarResultadoIa(snapshotIa, datos);
        } else {
          cargarResumenAprendizaje();
        }
        programarAutoSyncDrive();
      }
    } catch (err) {
      const msg = String(err);
      if (msg.includes("HORA_VACIA_REQUIERE_CONFIRMACION")) {
        modalActivo = "confirmar_sin_hora";
      } else if (msg.startsWith("POSIBLE_DUPLICADO:")) {
        try {
          duplicadoDetectado = JSON.parse(msg.slice("POSIBLE_DUPLICADO:".length));
          modalActivo = "confirmar_duplicado";
        } catch (_) {
          mostrarToast("Posible registro duplicado detectado en la misma fecha.", "error", 4000);
        }
      } else {
        mostrarToast(msg, "error", 4000);
      }
    }
  }

  function abrirCrearArchivoModal(carpetaInicial = "") {
    nombreNuevoArchivo = "";
    nombreNuevoEditadoManual = false;
    defensorNuevoArchivo = "";
    carpetaNuevoArchivo = typeof carpetaInicial === "string" ? carpetaInicial : "";
    errorModalCrear = "";
    errorModalDefensor = "";
    modalActivo = "crear";
  }

  function sincronizarNombreDesdeDefensorCrear(valorDef) {
    if (!nombreNuevoEditadoManual) {
      nombreNuevoArchivo = generarNombrePlanilla(valorDef);
      errorModalCrear = "";
    }
  }

  function marcarNombreNuevoEditadoManual(valor) {
    nombreNuevoEditadoManual = String(valor || "").trim().length > 0;
  }

  function aplicarFormatoAutomaticoCrear() {
    nombreNuevoArchivo = generarNombrePlanilla(defensorNuevoArchivo);
    nombreNuevoEditadoManual = false;
    errorModalCrear = "";
  }

  async function crearNuevoArchivo() {
    errorModalCrear = "";
    errorModalDefensor = "";
    const nombreTrim = nombreNuevoArchivo.trim();
    const defensorTrim = normalizarNombreDefensor(defensorNuevoArchivo);
    if (!nombreTrim) {
      errorModalCrear = "Ingresa un nombre para el archivo";
    }
    if (!defensorTrim) {
      errorModalDefensor = "Debes asignar un Defensor Público para crear la planilla";
    }
    if (!nombreTrim || !defensorTrim) {
      return;
    }
    const carpetaTrim = carpetaNuevoArchivo.trim();
    try {
      const creado = await invoke("cmd_crear_archivo", {
        nombre: nombreTrim,
        defensor: defensorTrim,
        carpeta: carpetaTrim || null,
      });
      try {
        const cfg = await invoke("cmd_agregar_defensor", { nombre: defensorTrim });
        defensores = cfg.defensores || [];
      } catch (_) {}
      await refrescarListaArchivos();
      if (creado !== archivoActual) {
        ocultarAclaracionDescontextualizada();
      }
      archivoActual = creado;
      await recargarArchivoActual();
      modalActivo = null;
      nombreNuevoArchivo = "";
      nombreNuevoEditadoManual = false;
      defensorNuevoArchivo = "";
      carpetaNuevoArchivo = "";
      errorModalCrear = "";
      errorModalDefensor = "";
      mostrarToast(`Archivo '${creado}' creado`, "success");
      programarAutoSyncDrive();
    } catch (e) {
      const msg = String(e);
      if (errorPuenteTauriNoDisponible(msg)) {
        errorModalCrear =
          "No se detectó el motor nativo de Lokus. Abre la app de escritorio o Android para crear planillas y guardar defensores.";
      } else if (msg.toLowerCase().includes("defensor")) {
        errorModalDefensor = msg;
      } else {
        errorModalCrear = msg;
      }
    }
  }

  function abrirCrearCarpetaModal(carpetaPadre = "") {
    carpetaPadreNueva = typeof carpetaPadre === "string" ? carpetaPadre : "";
    nombreNuevaCarpeta = "";
    colorNuevaCarpeta = "";
    errorModalCarpeta = "";
    modalActivo = "crear_carpeta";
  }

  async function crearNuevaCarpeta() {
    const limpio = nombreNuevaCarpeta.trim().replace(/^\/+|\/+$/g, "");
    if (!limpio) {
      errorModalCarpeta = "Ingresa el nombre de la carpeta";
      return;
    }
    const rutaCompleta = carpetaPadreNueva ? `${carpetaPadreNueva}/${limpio}` : limpio;
    try {
      const creada = await invoke("cmd_crear_carpeta", {
        ruta: rutaCompleta,
        color: colorNuevaCarpeta || null,
      });
      await refrescarListaArchivos();
      modalActivo = null;
      nombreNuevaCarpeta = "";
      colorNuevaCarpeta = "";
      errorModalCarpeta = "";
      mostrarToast(`Carpeta '${creada}' creada`, "success");
    } catch (e) {
      errorModalCarpeta = String(e);
    }
  }

  function abrirRenombrarCarpetaModal(carpeta) {
    carpetaRenombrarActual = carpeta;
    carpetaRenombrarNueva = carpeta;
    colorCarpetaRenombrar = coloresCarpetas[carpeta] || "";
    errorModalCarpeta = "";
    modalActivo = "renombrar_carpeta";
  }

  async function renombrarCarpetaExistente() {
    const nueva = carpetaRenombrarNueva.trim();
    if (!nueva) {
      errorModalCarpeta = "Ingresa el nuevo nombre de la carpeta";
      return;
    }
    const colorActual = coloresCarpetas[carpetaRenombrarActual] || "";
    const colorNuevo = colorCarpetaRenombrar || "";
    if (nueva === carpetaRenombrarActual) {
      if (colorNuevo === colorActual) {
        modalActivo = null;
        return;
      }
      try {
        coloresCarpetas = await invoke("cmd_guardar_color_carpeta", {
          ruta: carpetaRenombrarActual,
          color: colorNuevo,
        });
        modalActivo = null;
        errorModalCarpeta = "";
        mostrarToast("Color de carpeta actualizado", "success");
      } catch (e) {
        errorModalCarpeta = String(e);
      }
      return;
    }
    try {
      const renombrada = await aplicarMovimientoCarpeta(
        carpetaRenombrarActual,
        nueva,
        colorNuevo,
      );
      modalActivo = null;
      errorModalCarpeta = "";
      mostrarToast(`Carpeta movida/renombrada a '${renombrada}'`, "success");
      programarAutoSyncDrive();
    } catch (e) {
      errorModalCarpeta = String(e);
    }
  }

  function abrirColorCarpetaModal(carpeta) {
    colorCarpetaTarget = carpeta;
    colorCarpetaEditando = coloresCarpetas[carpeta] || "";
    modalActivo = "color_carpeta";
  }

  async function guardarColorCarpetaModal() {
    if (!colorCarpetaTarget) return;
    try {
      coloresCarpetas = await invoke("cmd_guardar_color_carpeta", {
        ruta: colorCarpetaTarget,
        color: colorCarpetaEditando || "",
      });
      modalActivo = null;
      mostrarToast("Color de carpeta actualizado", "success");
    } catch (e) {
      mostrarToast(`No se pudo guardar el color: ${e}`, "error");
    }
  }

  async function aplicarMovimientoCarpeta(actual, nueva, color = null) {
    const renombrada = await invoke("cmd_renombrar_carpeta", {
      actual,
      nueva,
      color,
    });
    const prefijo = `${actual}/`;
    if (archivoActual && archivoActual.startsWith(prefijo)) {
      archivoActual = `${renombrada}/${archivoActual.slice(prefijo.length)}`;
    }
    if (statsArchivoFiltro && statsArchivoFiltro.startsWith(prefijo)) {
      statsArchivoFiltro = `${renombrada}/${statsArchivoFiltro.slice(prefijo.length)}`;
    }
    await refrescarListaArchivos();
    return renombrada;
  }

  async function aplicarMovimientoArchivo(nombre, destino) {
    const nuevaRuta = await invoke("cmd_mover_archivo", {
      nombre,
      carpetaDestino: destino,
    });
    if (archivoActual === nombre) {
      archivoActual = nuevaRuta;
    }
    if (statsArchivoFiltro === nombre) {
      statsArchivoFiltro = nuevaRuta;
    }
    await refrescarListaArchivos();
    return nuevaRuta;
  }

  async function finalizarEliminacionCarpeta(
    carpeta,
    eliminarContenido,
    conservarEstadisticas
  ) {
    try {
      await invoke("cmd_eliminar_carpeta", {
        ruta: carpeta,
        eliminarContenido,
        conservarEstadisticas,
      });
      const prefijo = `${carpeta}/`;
      await refrescarListaArchivos();
      if (archivoActual && archivoActual.startsWith(prefijo)) {
        ocultarAclaracionDescontextualizada();
        archivoActual = archivosDisponibles[0] || null;
        if (archivoActual) {
          await recargarArchivoActual();
        } else {
          registros = [];
          defensorArchivo = "";
          totales = {
            num_registros: 0,
            total_si: 0,
            total_no: 0,
            totales_motivos: [0, 0, 0, 0, 0, 0, 0, 0],
          };
        }
      }
      if (statsArchivoFiltro && statsArchivoFiltro.startsWith(prefijo)) {
        statsArchivoFiltro = "";
      }
      if (vistaActiva === "estadisticas") {
        cargarEstadisticas();
      }
      cargarResumenAprendizaje();
      mostrarToast(
        eliminarContenido && conservarEstadisticas
          ? `Carpeta '${carpeta}' eliminada (estadísticas conservadas)`
          : `Carpeta '${carpeta}' eliminada`,
        "info"
      );
    } catch (e) {
      mostrarToast(String(e), "error", 4200);
    }
  }

  function eliminarCarpetaSolicitada(carpeta) {
    const prefijo = `${carpeta}/`;
    const totalArchivos = archivosDisponibles.filter((a) =>
      a.startsWith(prefijo)
    ).length;
    const totalSubcarpetas = carpetasDisponibles.filter((c) =>
      c.startsWith(prefijo)
    ).length;

    if (totalArchivos === 0 && totalSubcarpetas === 0) {
      abrirConfirmacion(
        "Eliminar carpeta",
        `¿Eliminar la carpeta vacía '${carpeta}'?`,
        "Eliminar carpeta",
        true,
        () => finalizarEliminacionCarpeta(carpeta, false, false)
      );
      return;
    }

    eliminarCarpetaTarget = { carpeta, totalArchivos, totalSubcarpetas };
    conservarEstadisticasAlEliminar = true;
    modalActivo = "eliminar_carpeta";
  }

  async function confirmarEliminacionCarpeta() {
    if (!eliminarCarpetaTarget) return;
    const { carpeta, totalArchivos } = eliminarCarpetaTarget;
    const conservar = totalArchivos > 0 ? conservarEstadisticasAlEliminar : false;
    modalActivo = null;
    eliminarCarpetaTarget = null;
    await finalizarEliminacionCarpeta(carpeta, true, conservar);
  }

  function abrirModalPortabilidad(tabInicial = "exportar") {
    portabilidadTab = tabInicial;
    archivoImportNombre = "";
    archivoImportB64 = "";
    inspeccionImportacion = null;
    errorImportacion = "";
    modoConflictoImport = "omitir";
    importarConfigPaquete = true;
    errorDrive = "";
    cargarEstadoDrive();
    modalActivo = "portabilidad";
  }

  async function exportarPaqueteLokus() {
    if (exportandoPaquete) return;
    exportandoPaquete = true;
    try {
      const ruta = await invoke("cmd_exportar_paquete", {
        tipoPaquete: tipoExportacion,
      });
      modalActivo = null;
      const mensajeExito =
        tipoExportacion === "completo"
          ? `Respaldo completo guardado en: ${ruta}`
          : tipoExportacion === "aprendizaje_ia"
            ? `Aprendizaje de IA exportado en: ${ruta}`
            : `Estadísticas exportadas en: ${ruta}`;
      await entregarArchivoExportadoEnAndroid(ruta, mensajeExito, 5000);
    } catch (e) {
      mostrarToast(String(e), "error", 4500);
    } finally {
      exportandoPaquete = false;
    }
  }

  async function seleccionarArchivoImportar(nombre, b64) {
    archivoImportNombre = nombre;
    archivoImportB64 = b64;
    inspeccionImportacion = null;
    errorImportacion = "";
    try {
      inspeccionImportacion = await invoke("cmd_inspeccionar_importacion", {
        contenidoB64: b64,
      });
    } catch (e) {
      archivoImportB64 = "";
      errorImportacion = String(e);
    }
  }

  async function ejecutarImportacionPaquete() {
    if (!archivoImportB64 || importandoPaquete) return;
    importandoPaquete = true;
    errorImportacion = "";
    try {
      const res = await invoke("cmd_importar_paquete", {
        contenidoB64: archivoImportB64,
        modoConflicto: modoConflictoImport,
        importarConfig: Boolean(importarConfigPaquete),
      });
      await refrescarListaArchivos();
      await cargarConfigInicial();
      await cargarResumenAprendizaje();
      if (!archivoActual && archivosDisponibles.length > 0) {
        archivoActual = archivosDisponibles[0];
        await recargarArchivoActual();
      } else if (archivoActual) {
        await recargarArchivoActual();
      }
      if (vistaActiva === "estadisticas") {
        await cargarEstadisticas();
      }
      modalActivo = null;

      const partes = [];
      const planillasTocadas = res.planillas_importadas + res.planillas_reemplazadas;
      const resumenesTocados = res.resumenes_importados + res.resumenes_reemplazados;
      if (planillasTocadas > 0) {
        partes.push(`${planillasTocadas} planilla(s)`);
      }
      if (resumenesTocados > 0) {
        partes.push(`${resumenesTocados} resumen(es) estadístico(s)`);
      }
      if (res.planillas_omitidas + res.resumenes_omitidos > 0) {
        partes.push(`${res.planillas_omitidas + res.resumenes_omitidos} repetido(s) omitido(s)`);
      }
      if (res.ia_fusionada) {
        const novedadesIa =
          (res.ia_reglas_nuevas ?? 0) +
          (res.ia_reglas_actualizadas ?? 0) +
          (res.ia_correcciones_nuevas ?? 0) +
          (res.ia_alias_nuevos ?? 0) +
          (res.ia_perfiles_actualizados ?? 0);
        partes.push(
          novedadesIa > 0
            ? `IA sincronizada (${novedadesIa} novedad(es))`
            : "métricas de IA actualizadas"
        );
      }
      mostrarToast(
        partes.length > 0
          ? `Importación lista: ${partes.join(" · ")}`
          : res.tipo_paquete === "aprendizaje_ia"
            ? "Tu IA ya estaba sincronizada con ese archivo (0 duplicados)"
            : "Importación completada sin cambios (todo ya existía)",
        "success",
        4800
      );
    } catch (e) {
      errorImportacion = String(e);
    } finally {
      importandoPaquete = false;
    }
  }

  function abrirMoverArchivoModal(arch) {
    archivoMoverTarget = arch;
    const idx = arch.lastIndexOf("/");
    carpetaDestinoMover = idx >= 0 ? arch.slice(0, idx) : "";
    carpetaDestinoNueva = "";
    errorModalMover = "";
    modalActivo = "mover_archivo";
  }

  async function abrirEditarArchivoModal(arch) {
    if (!arch) return;
    const idx = arch.lastIndexOf("/");
    const carpetaActual = idx >= 0 ? arch.slice(0, idx) : "";
    const nombreBase = (idx >= 0 ? arch.slice(idx + 1) : arch).replace(/\.xlsx$/i, "");
    let defActual = "";
    if (arch === archivoActual) {
      defActual = defensorArchivo || "";
    } else {
      try {
        const res = await invoke("cmd_leer_archivo", { nombre: arch });
        defActual = res.defensor || "";
      } catch (_) {}
    }
    archivoEditarTarget = arch;
    archivoEditarNombre = nombreBase;
    archivoEditarCarpeta = carpetaActual;
    archivoEditarCarpetaInicial = carpetaActual;
    archivoEditarDefensor = defActual;
    archivoEditarDefensorInicial = defActual;
    errorModalEditarArchivo = "";
    guardandoEdicionArchivo = false;
    sidebarMobileOpen = false;
    modalActivo = "editar_archivo";
  }

  function aplicarFormatoAutomaticoEditar() {
    const sugerido = generarNombrePlanilla(archivoEditarDefensor);
    if (sugerido) {
      archivoEditarNombre = sugerido;
      errorModalEditarArchivo = "";
    }
  }

  async function guardarEdicionArchivo() {
    if (!archivoEditarTarget || guardandoEdicionArchivo) return;
    const nuevoNombre = archivoEditarNombre.trim().replace(/\.xlsx$/i, "");
    if (!nuevoNombre) {
      errorModalEditarArchivo = "Ingresa un nombre para la planilla.";
      return;
    }

    const idx = archivoEditarTarget.lastIndexOf("/");
    const nombreActualBase = (
      idx >= 0 ? archivoEditarTarget.slice(idx + 1) : archivoEditarTarget
    ).replace(/\.xlsx$/i, "");
    const cambioRuta =
      nuevoNombre !== nombreActualBase ||
      archivoEditarCarpeta !== archivoEditarCarpetaInicial;
    const defNuevo = archivoEditarDefensor.trim();
    const defAnterior = archivoEditarDefensorInicial.trim();
    const cambioDefensor = defNuevo !== defAnterior;

    if (!cambioRuta && !cambioDefensor) {
      modalActivo = null;
      return;
    }

    guardandoEdicionArchivo = true;
    errorModalEditarArchivo = "";
    let rutaFinal = archivoEditarTarget;

    try {
      if (cambioRuta) {
        rutaFinal = await invoke("cmd_renombrar_archivo", {
          actual: archivoEditarTarget,
          nuevoNombre,
          carpetaDestino: archivoEditarCarpeta,
        });
        if (archivoActual === archivoEditarTarget) {
          archivoActual = rutaFinal;
        }
        if (statsArchivoFiltro === archivoEditarTarget) {
          statsArchivoFiltro = rutaFinal;
        }
        archivoEditarTarget = rutaFinal;
        archivoEditarCarpetaInicial = archivoEditarCarpeta;
      }

      if (cambioDefensor) {
        const guardado = await invoke("cmd_actualizar_defensor_archivo", {
          nombreArchivo: rutaFinal,
          defensor: defNuevo,
        });
        if (defNuevo) {
          try {
            const cfg = await invoke("cmd_agregar_defensor", { nombre: defNuevo });
            defensores = cfg.defensores || [];
          } catch (_) {}
        }
        if (rutaFinal === archivoActual) {
          if (guardado.trim() !== defensorArchivo.trim()) {
            ocultarAclaracionDescontextualizada();
          }
          defensorArchivo = guardado;
        }
        archivoEditarDefensorInicial = guardado;
      }

      if (cambioRuta) {
        await refrescarListaArchivos();
      }
      if (vistaActiva === "estadisticas") {
        cargarEstadisticas();
      }
      modalActivo = null;
      mostrarToast(`Planilla actualizada: '${rutaFinal}'`, "success");
      programarAutoSyncDrive();
    } catch (e) {
      if (cambioRuta) {
        await refrescarListaArchivos();
      }
      errorModalEditarArchivo = String(e);
    } finally {
      guardandoEdicionArchivo = false;
    }
  }

  async function moverArchivoACarpeta() {
    const destino =
      carpetaDestinoMover === "__NUEVA__"
        ? carpetaDestinoNueva.trim()
        : carpetaDestinoMover.trim();
    if (carpetaDestinoMover === "__NUEVA__" && !destino) {
      errorModalMover = "Escribe el nombre de la nueva carpeta";
      return;
    }
    try {
      const nuevaRuta = await aplicarMovimientoArchivo(archivoMoverTarget, destino);
      modalActivo = null;
      errorModalMover = "";
      mostrarToast(`Planilla movida a '${nuevaRuta}'`, "success");
      programarAutoSyncDrive();
    } catch (e) {
      errorModalMover = String(e);
    }
  }

  async function moverPorArrastre(elemento, destinoCarpeta) {
    try {
      if (elemento.tipo === "archivo") {
        const nuevaRuta = await aplicarMovimientoArchivo(
          elemento.ruta,
          destinoCarpeta
        );
        mostrarToast(`Planilla movida a '${nuevaRuta}'`, "success", 2600);
        programarAutoSyncDrive();
        return nuevaRuta;
      } else if (elemento.tipo === "carpeta") {
        const partes = elemento.ruta.split("/");
        const nombreBase = partes[partes.length - 1];
        const nuevaRuta = destinoCarpeta
          ? `${destinoCarpeta}/${nombreBase}`
          : nombreBase;
        if (nuevaRuta === elemento.ruta) return elemento.ruta;
        const movida = await aplicarMovimientoCarpeta(elemento.ruta, nuevaRuta);
        mostrarToast(`Carpeta movida a '${movida}'`, "success", 2600);
        programarAutoSyncDrive();
        return movida;
      }
    } catch (e) {
      mostrarToast(String(e), "error", 4000);
    }
    return null;
  }

  async function guardarOrdenCarpetas(nuevoOrden) {
    ordenCarpetas = nuevoOrden;
    try {
      ordenCarpetas = await invoke("cmd_guardar_orden_carpetas", {
        orden: nuevoOrden,
      });
    } catch (_) {}
  }

  function ocultarAclaracionDescontextualizada() {
    const id = aprendizaje.aclaracion_pendiente?.correccion_id;
    if (id) {
      aclaracionOcultadaId = id;
      aprendizaje = { ...aprendizaje, aclaracion_pendiente: null };
    }
  }

  async function seleccionarArchivo(nombre, forzar = false) {
    if (nombre !== archivoActual && !forzar && hayCambiosEdicionSinGuardar()) {
      abrirConfirmacion(
        "Cambiar de planilla con cambios sin guardar",
        `Tienes modificaciones sin guardar en el registro #${numeroEditando}. Si cambias a '${nombre}' se descartarán esos cambios.`,
        "Descartar y cambiar",
        true,
        async () => {
          aplicarCancelacionEdicion();
          await seleccionarArchivo(nombre, true);
        }
      );
      return;
    }
    if (nombre !== archivoActual) {
      ocultarAclaracionDescontextualizada();
      if (modoEdicion) {
        aplicarCancelacionEdicion();
      }
    }
    archivoActual = nombre;
    await recargarArchivoActual();
  }

  function abrirConfirmacion(titulo, mensaje, textoConfirmar, peligroso, onConfirm) {
    confirmacionPendiente = { titulo, mensaje, textoConfirmar, peligroso, onConfirm };
    ejecutandoConfirmacion = false;
    modalActivo = "confirmar";
  }

  async function ejecutarConfirmacionModal() {
    if (!confirmacionPendiente || ejecutandoConfirmacion) return;
    ejecutandoConfirmacion = true;
    try {
      await confirmacionPendiente.onConfirm();
      modalActivo = null;
      confirmacionPendiente = null;
    } finally {
      ejecutandoConfirmacion = false;
    }
  }

  async function finalizarEliminacionArchivo(nombre, conservarEstadisticas) {
    try {
      await invoke("cmd_eliminar_archivo", {
        nombre,
        conservarEstadisticas,
      });
      await refrescarListaArchivos();
      if (archivoActual === nombre) {
        ocultarAclaracionDescontextualizada();
        archivoActual = archivosDisponibles[0] || null;
        if (archivoActual) {
          await recargarArchivoActual();
        } else {
          registros = [];
          defensorArchivo = "";
          totales = {
            num_registros: 0,
            total_si: 0,
            total_no: 0,
            totales_motivos: [0, 0, 0, 0, 0, 0, 0, 0],
          };
        }
      }
      if (vistaActiva === "estadisticas") {
        cargarEstadisticas();
      }
      cargarResumenAprendizaje();
      mostrarToast(
        conservarEstadisticas
          ? `Archivo '${nombre}' eliminado (estadísticas conservadas)`
          : `Archivo '${nombre}' eliminado`,
        "info"
      );
      programarAutoSyncDrive();
    } catch (e) {
      mostrarToast(`Error al eliminar: ${e}`, "error");
    }
  }

  async function eliminarArchivo(nombre) {
    let resumen = null;
    if (nombre === archivoActual) {
      resumen = totales;
    } else {
      try {
        const res = await invoke("cmd_leer_archivo", { nombre });
        resumen = res.totales;
      } catch (_) {}
    }

    if (resumen && resumen.num_registros > 0) {
      eliminarTargetNombre = nombre;
      eliminarTargetResumen = resumen;
      conservarEstadisticasAlEliminar = true;
      modalActivo = "eliminar_archivo";
      return;
    }

    abrirConfirmacion(
      "Eliminar planilla Excel",
      `¿Eliminar permanentemente '${nombre}'? Esta acción no se puede deshacer.`,
      "Eliminar archivo",
      true,
      () => finalizarEliminacionArchivo(nombre, false)
    );
  }

  async function confirmarEliminacionConOpciones() {
    if (!eliminarTargetNombre) return;
    const nombre = eliminarTargetNombre;
    const conservar = conservarEstadisticasAlEliminar;
    modalActivo = null;
    eliminarTargetNombre = "";
    eliminarTargetResumen = null;
    await finalizarEliminacionArchivo(nombre, conservar);
  }

  async function descargarArchivo(nombre) {
    try {
      const ruta = await invoke("cmd_descargar_archivo", { nombre });
      await entregarArchivoExportadoEnAndroid(ruta, `Copia exportada en: ${ruta}`, 4200);
    } catch (e) {
      mostrarToast(`Error al exportar: ${e}`, "error");
    }
  }

  async function abrirModalDefensoresArchivo(nombreArchivo) {
    defensorTargetArchivo = nombreArchivo;
    let actualDef = "";
    if (nombreArchivo && nombreArchivo === archivoActual) {
      actualDef = defensorArchivo || "";
    } else if (nombreArchivo) {
      try {
        const res = await invoke("cmd_leer_archivo", { nombre: nombreArchivo });
        actualDef = res.defensor || "";
      } catch (_) {}
    }
    defensorTargetNombre = actualDef;
    defensorPlanillaDraft = actualDef;
    filtroDefensores = "";
    nuevoDefensorDirectorio = "";
    defensorEditando = null;
    defensorEditandoValor = "";
    errorDefensores = "";
    sidebarMobileOpen = false;
    modalActivo = "defensores";
  }

  async function asignarDefensorAPlanilla(nombreDefensor) {
    const target = defensorTargetArchivo || archivoActual;
    if (!target) return;
    const limpio = normalizarNombreDefensor(nombreDefensor);
    const defensorAnterior = defensorArchivo.trim();
    errorDefensores = "";
    try {
      const guardado = await invoke("cmd_actualizar_defensor_archivo", {
        nombreArchivo: target,
        defensor: limpio,
      });
      defensorTargetNombre = guardado;
      defensorPlanillaDraft = guardado;
      if (target === archivoActual) {
        if (guardado.trim() !== defensorAnterior) {
          ocultarAclaracionDescontextualizada();
        }
        defensorArchivo = guardado;
      }
      if (limpio) {
        const cfg = await invoke("cmd_agregar_defensor", { nombre: limpio });
        defensores = cfg.defensores || [];
      }
      if (vistaActiva === "estadisticas") {
        cargarEstadisticas();
      }
      mostrarToast(
        guardado
          ? `'${target}' asignada a ${guardado}`
          : `Se quitó la asignación de defensor en '${target}'`,
        "success"
      );
    } catch (e) {
      errorDefensores = String(e);
    }
  }

  async function agregarDefensorADirectorio() {
    errorDefensores = "";
    const limpio = normalizarNombreDefensor(nuevoDefensorDirectorio);
    if (!limpio) {
      errorDefensores = "Escribe un nombre de defensor para agregarlo al directorio.";
      return;
    }
    try {
      const cfg = await invoke("cmd_agregar_defensor", {
        nombre: limpio,
      });
      defensores = cfg.defensores || [];
      nuevoDefensorDirectorio = "";
    } catch (e) {
      if (errorPuenteTauriNoDisponible(e)) {
        errorDefensores =
          "No se detectó el motor nativo de Lokus. Abre la app de escritorio o Android para guardar defensores.";
      } else {
        errorDefensores = String(e);
      }
    }
  }

  async function guardarRenombreDefensor() {
    if (!defensorEditando) return;
    errorDefensores = "";
    try {
      const cfg = await invoke("cmd_renombrar_defensor", {
        actual: defensorEditando,
        nuevo: defensorEditandoValor,
      });
      defensores = cfg.defensores || [];
      defensorEditando = null;
      defensorEditandoValor = "";
    } catch (e) {
      errorDefensores = String(e);
    }
  }

  function eliminarDefensorDeDirectorio(nombre) {
    abrirConfirmacion(
      "Quitar defensor del directorio",
      `¿Quitar a '${nombre}' de la lista guardada? Las planillas Excel ya creadas no se modificarán.`,
      "Quitar de la lista",
      true,
      async () => {
        try {
          const cfg = await invoke("cmd_eliminar_defensor", { nombre });
          defensores = cfg.defensores || [];
          mostrarToast(`'${nombre}' eliminado del directorio`, "info");
        } catch (e) {
          mostrarToast(`Error: ${e}`, "error");
        }
      }
    );
  }

  async function renombrarDefensorDirecto(actual, nuevo) {
    const limpioNuevo = (nuevo || "").trim().replace(/\s+/g, " ");
    if (!limpioNuevo) {
      return { ok: false, error: "El nuevo nombre del defensor no puede estar vacío." };
    }
    try {
      const cfg = await invoke("cmd_renombrar_defensor", {
        actual,
        nuevo: limpioNuevo,
      });
      const lista = cfg.defensores || [];
      defensores = lista;
      const actualLower = actual.trim().toLowerCase();
      const nuevoLower = limpioNuevo.toLowerCase();
      const guardado =
        lista.find((d) => d.toLowerCase() === nuevoLower) || limpioNuevo;
      if (defensorNuevoArchivo.trim().toLowerCase() === actualLower) {
        defensorNuevoArchivo = guardado;
        sincronizarNombreDesdeDefensorCrear(guardado);
      }
      if (archivoEditarDefensor.trim().toLowerCase() === actualLower) {
        archivoEditarDefensor = guardado;
      }
      if (defensorPlanillaDraft.trim().toLowerCase() === actualLower) {
        defensorPlanillaDraft = guardado;
      }
      if (defensorEditando && defensorEditando.trim().toLowerCase() === actualLower) {
        defensorEditando = null;
        defensorEditandoValor = "";
      }
      cargarResumenAprendizaje();
      mostrarToast(`Defensor renombrado a '${guardado}'`, "success");
      return { ok: true, valor: guardado };
    } catch (e) {
      return { ok: false, error: String(e) };
    }
  }

  async function eliminarDefensorDirecto(nombre) {
    try {
      const cfg = await invoke("cmd_eliminar_defensor", { nombre });
      defensores = cfg.defensores || [];
      const targetLower = nombre.trim().toLowerCase();
      if (defensorNuevoArchivo.trim().toLowerCase() === targetLower) {
        defensorNuevoArchivo = "";
        sincronizarNombreDesdeDefensorCrear("");
      }
      if (archivoEditarDefensor.trim().toLowerCase() === targetLower) {
        archivoEditarDefensor = "";
      }
      if (defensorPlanillaDraft.trim().toLowerCase() === targetLower) {
        defensorPlanillaDraft = "";
      }
      if (defensorEditando && defensorEditando.trim().toLowerCase() === targetLower) {
        defensorEditando = null;
        defensorEditandoValor = "";
      }
      mostrarToast(`'${nombre}' eliminado de los defensores guardados`, "info");
    } catch (e) {
      mostrarToast(`Error: ${e}`, "error");
    }
  }

  async function abrirRespaldos(nombre) {
    respaldosTarget = nombre;
    respaldosArchivo = [];
    cargandoRespaldos = true;
    modalActivo = "respaldos";
    try {
      respaldosArchivo = await invoke("cmd_listar_respaldos", {
        nombreArchivo: nombre,
      });
    } catch (e) {
      mostrarToast(`Error cargando respaldos: ${e}`, "error");
    } finally {
      cargandoRespaldos = false;
    }
  }

  function solicitarRestaurarRespaldo(respaldo) {
    const objetivo = respaldosTarget;
    abrirConfirmacion(
      "Restaurar versión anterior",
      `¿Restaurar '${objetivo}' a la copia del ${respaldo.fecha_legible}? Se guardará antes un respaldo del estado actual.`,
      "Restaurar copia",
      false,
      async () => {
        try {
          await invoke("cmd_restaurar_respaldo", {
            nombreArchivo: objetivo,
            archivoRespaldo: respaldo.archivo,
          });
          if (archivoActual === objetivo) {
            await recargarArchivoActual();
          }
          mostrarToast(`Planilla restaurada a ${respaldo.fecha_legible}`, "success", 3800);
        } catch (e) {
          mostrarToast(`Error al restaurar: ${e}`, "error", 4000);
        }
      }
    );
  }

  function aplicarTipoAlFormulario(tipo, otraExplicita = "") {
    const limpio = (tipo || "").trim();
    if (!limpio) {
      tipoSeleccionado = "";
      tipoOtra = "";
      return;
    }
    const key = normalizarClaveCatalogo(limpio);
    if (key === "otra") {
      tipoSeleccionado = "Otra";
      tipoOtra = (otraExplicita || "").trim();
      return;
    }
    const matchGuardado = tiposGuardados.find(
      (t) => normalizarClaveCatalogo(t) === key
    );
    if (matchGuardado) {
      tipoSeleccionado = matchGuardado;
      tipoOtra = "";
      return;
    }
    const matchBase = TIPOS_AUDIENCIA.find(
      (t) => t !== "Otra" && normalizarClaveCatalogo(t) === key
    );
    if (matchBase) {
      tipoSeleccionado = matchBase;
      tipoOtra = "";
      return;
    }
    tipoSeleccionado = "Otra";
    tipoOtra = limpio;
  }

  function aplicarJuzgadoAlFormulario(juzgadoValor) {
    const limpio = (juzgadoValor || "").trim();
    if (!limpio) {
      juzgadoSeleccionado = "";
      juzgadoOtra = "";
      return;
    }
    const key = normalizarClaveCatalogo(limpio);
    if (key === "otra") {
      juzgadoSeleccionado = "Otra";
      juzgadoOtra = "";
      return;
    }
    const matchGuardado = juzgadosGuardados.find(
      (j) => normalizarClaveCatalogo(j) === key
    );
    if (matchGuardado) {
      juzgadoSeleccionado = matchGuardado;
      juzgadoOtra = "";
      return;
    }
    const matchBase = JUZGADOS_BASE.find(
      (j) => normalizarClaveCatalogo(j) === key
    );
    if (matchBase) {
      juzgadoSeleccionado = matchBase;
      juzgadoOtra = "";
      return;
    }
    juzgadoSeleccionado = "Otra";
    juzgadoOtra = limpio;
  }

  async function agregarJuzgadoUsuario(nombre) {
    try {
      const key = normalizarClaveCatalogo(nombre);
      const prevKeys = new Set(juzgadosGuardados.map((j) => normalizarClaveCatalogo(j)));
      const cfg = await invoke("cmd_agregar_juzgado", { nombre });
      const nuevaLista = cfg.juzgados || [];
      const enUsuario = nuevaLista.find((j) => normalizarClaveCatalogo(j) === key);
      const enBase = JUZGADOS_BASE.find((j) => normalizarClaveCatalogo(j) === key);
      const canonical = enUsuario || enBase || nombre.trim().replace(/\s+/g, " ");
      const yaExistia = Boolean(enBase) || prevKeys.has(key);
      juzgadosGuardados = nuevaLista;
      juzgadoOtra = "";
      cargarResumenAprendizaje();
      mostrarToast(
        yaExistia
          ? `'${canonical}' ya existe en la lista de juzgados`
          : `'${canonical}' agregado a la lista de juzgados`,
        yaExistia ? "info" : "success",
        2400
      );
      if (!yaExistia) programarAutoSyncDrive();
      return canonical;
    } catch (e) {
      mostrarToast(String(e), "error");
      return null;
    }
  }

  async function eliminarJuzgadoUsuario(nombre) {
    try {
      const cfg = await invoke("cmd_eliminar_juzgado", { nombre });
      juzgadosGuardados = cfg.juzgados || [];
      cargarResumenAprendizaje();
      mostrarToast(`'${nombre}' eliminado de la lista`, "info", 2200);
      programarAutoSyncDrive();
    } catch (e) {
      mostrarToast(String(e), "error");
    }
  }

  async function agregarTipoAudienciaUsuario(nombre) {
    try {
      const key = normalizarClaveCatalogo(nombre);
      const prevKeys = new Set(tiposGuardados.map((t) => normalizarClaveCatalogo(t)));
      const cfg = await invoke("cmd_agregar_tipo_audiencia", { nombre });
      const nuevaLista = cfg.tipos_audiencia || [];
      const enUsuario = nuevaLista.find((t) => normalizarClaveCatalogo(t) === key);
      const enBase = TIPOS_AUDIENCIA.find(
        (t) => t !== "Otra" && normalizarClaveCatalogo(t) === key
      );
      const canonical = enUsuario || enBase || nombre.trim().replace(/\s+/g, " ");
      const yaExistia = Boolean(enBase) || prevKeys.has(key);
      tiposGuardados = nuevaLista;
      tipoOtra = "";
      cargarResumenAprendizaje();
      mostrarToast(
        yaExistia
          ? `'${canonical}' ya existe en los tipos de audiencia`
          : `'${canonical}' agregado a los tipos de audiencia`,
        yaExistia ? "info" : "success",
        2400
      );
      if (!yaExistia) programarAutoSyncDrive();
      return canonical;
    } catch (e) {
      mostrarToast(String(e), "error");
      return null;
    }
  }

  async function eliminarTipoAudienciaUsuario(nombre) {
    try {
      const cfg = await invoke("cmd_eliminar_tipo_audiencia", { nombre });
      tiposGuardados = cfg.tipos_audiencia || [];
      cargarResumenAprendizaje();
      mostrarToast(`'${nombre}' eliminado de la lista`, "info", 2200);
      programarAutoSyncDrive();
    } catch (e) {
      mostrarToast(String(e), "error");
    }
  }

  function cargarRegistroParaEdicion(reg) {
    limpiarFormulario();
    modoEdicion = true;
    filaEditando = reg.fila_excel;
    numeroEditando = reg.numero;
    radicadoEditando = reg.radicado;
    radicado = reg.radicado;
    aplicarJuzgadoAlFormulario(reg.juzgado);
    aplicarTipoAlFormulario(reg.tipo);
    fecha = reg.fecha;

    if (reg.hora && reg.hora.includes(":")) {
      const [h, m] = reg.hora.split(":");
      hora = h.padStart(2, "0");
      minuto = m.padStart(2, "0");
    } else {
      hora = "";
      minuto = "";
    }

    realizada = reg.realizada || "";
    motivoSeleccionado = reg.realizada === "NO" ? reg.motivo : "";
    observaciones = reg.observaciones || "";
    edicionOriginalPayload = JSON.stringify(construirPayloadFormulario());
    vistaActiva = "formulario";
  }

  function clonarBaseParaNuevaSesion(reg) {
    cancelarEdicion(true);
    radicado = reg.radicado;
    aplicarJuzgadoAlFormulario(reg.juzgado);
    aplicarTipoAlFormulario(reg.tipo);
    vistaActiva = "formulario";
    mostrarToast("Radicado y despacho copiados para nueva sesión", "info", 2200);
  }

  function eliminarRegistroFila(reg) {
    abrirConfirmacion(
      "Eliminar registro de audiencia",
      `¿Eliminar el registro #${reg.numero} (${reg.radicado}) de la planilla?`,
      "Eliminar registro",
      true,
      async () => {
        try {
          totales = await invoke("cmd_eliminar_registro", {
            nombreArchivo: archivoActual,
            filaExcel: reg.fila_excel,
            radicadoEsperado: reg.radicado,
          });
          await recargarArchivoActual();
          cargarResumenAprendizaje();
          if (modoEdicion && filaEditando === reg.fila_excel) {
            cancelarEdicion(true);
          }
          mostrarToast(`Registro #${reg.numero} eliminado`, "info");
          programarAutoSyncDrive();
        } catch (e) {
          mostrarToast(`Error eliminando registro: ${e}`, "error");
        }
      }
    );
  }

  async function cargarDiagnosticoIa(ambito = ambitoDiagnosticoIa) {
    const ambNorm = String(ambito || "*").trim() || "*";
    ambitoDiagnosticoIa = ambNorm;
    cargandoDiagnosticoIa = true;
    try {
      diagnosticoIa = await invoke("cmd_diagnostico_aprendizaje_ia", {
        ambito: ambNorm === "*" ? null : ambNorm,
      });
    } catch {
      diagnosticoIa = null;
    } finally {
      cargandoDiagnosticoIa = false;
    }
  }

  async function abrirConfiguracionIa() {
    nuevaOpenAiKey = "";
    nuevaGeminiKey = "";
    mostrarOpenAiKey = false;
    mostrarGeminiKey = false;
    await cargarConfigInicial();
    modalActivo = "config_ia";
    cargarDiagnosticoIa(ambitoDiagnosticoIa);
  }

  function abrirAutocompletarIa() {
    if (modoEdicion) {
      mostrarToast("Finaliza o cancela la edición actual antes de usar la IA", "info", 2800);
      return;
    }
    if (!aiStatus.configured) {
      abrirConfiguracionIa();
      return;
    }
    vistaActiva = "formulario";
    if (textoIa.trim()) {
      procesarConIa();
    } else {
      errorIa = "";
      setTimeout(() => {
        document.getElementById("ia-inline-textarea")?.focus();
      }, 15);
    }
  }

  async function procesarConIa() {
    if (modoEdicion) {
      return;
    }
    if (!textoIa.trim()) {
      errorIa = "Pega el texto de la audiencia";
      return;
    }
    errorIa = "";
    procesandoIa = true;
    try {
      const defensorActivo = defensorArchivo.trim() || null;
      const datos = await invoke("cmd_autocompletar_ia", {
        texto: textoIa,
        defensor: defensorActivo,
      });
      radicado = datos.radicado || "";
      aplicarTipoAlFormulario(
        datos.tipo_audiencia === "Otra"
          ? datos.tipo_otra || "Otra"
          : datos.tipo_audiencia || "",
        datos.tipo_otra || ""
      );
      fecha = datos.fecha || "";
      hora = datos.hora || "";
      minuto = datos.minuto || "";
      aplicarJuzgadoAlFormulario(datos.juzgado || "");
      if (datos.se_realizo === "SI" || datos.se_realizo === "NO") {
        realizada = datos.se_realizo;
        motivoSeleccionado = datos.se_realizo === "NO" ? datos.motivo || "" : "";
      } else {
        realizada = "";
        motivoSeleccionado = "";
      }
      observaciones = datos.observaciones || "";
      formResetTick += 1;

      // Foto de lo que quedó en el formulario tras la IA, para aprender de las correcciones
      iaSnapshot = {
        texto: textoIa,
        prediccion: construirPayloadFormulario(),
        reglas_inyectadas: datos.reglas_inyectadas || [],
        ejemplos_inyectados: datos.ejemplos_inyectados || [],
        prediccion_local: datos.prediccion_local || null,
        defensor: defensorActivo,
      };

      modalActivo = null;
      vistaActiva = "formulario";
      textoIa = "";
      mostrarToast("Datos extraídos al formulario", "success");
    } catch (e) {
      errorIa = String(e);
    } finally {
      procesandoIa = false;
    }
  }

  function aplicarResumenAprendizajeSeguro(res) {
    if (!res) return;
    const id = res.aclaracion_pendiente?.correccion_id;
    if (id && id === aclaracionOcultadaId) {
      aprendizaje = { ...res, aclaracion_pendiente: null };
      return;
    }
    if (id) {
      aclaracionOcultadaId = "";
    }
    aprendizaje = res;
  }

  // Aprendizaje silencioso: compara lo propuesto por la IA con lo guardado (no bloquea al usuario)
  async function registrarResultadoIa(snapshot, datosFinales) {
    try {
      const defensorEfectivo =
        snapshot.defensor || defensorArchivo.trim() || null;
      const res = await invoke("cmd_registrar_resultado_ia", {
        texto: snapshot.texto,
        prediccion: snapshot.prediccion,
        finalUsuario: datosFinales,
        reglasInyectadas: snapshot.reglas_inyectadas || [],
        defensor: defensorEfectivo,
        prediccionLocal: snapshot.prediccion_local || null,
      });
      aplicarResumenAprendizajeSeguro(res);
    } catch (e) {
      console.warn("No se pudo registrar el aprendizaje de la IA:", e);
    }
  }

  async function cargarResumenAprendizaje() {
    try {
      const res = await invoke("cmd_resumen_aprendizaje_ia");
      aplicarResumenAprendizajeSeguro(res);
    } catch (_) {}
  }

  async function responderAclaracionIa(nota, esDatoExterno = false) {
    const id = aprendizaje.aclaracion_pendiente?.correccion_id;
    if (!id || respondiendoAclaracion) return false;
    const notaTexto = (nota || "").trim();
    if (!esDatoExterno && !notaTexto) return false;
    respondiendoAclaracion = true;
    try {
      const res = await invoke("cmd_responder_aclaracion_ia", {
        correccionId: id,
        nota: esDatoExterno
          ? notaTexto || "Dato externo (no estaba en el texto)"
          : notaTexto,
        esDatoExterno: Boolean(esDatoExterno),
      });
      if (aclaracionOcultadaId === id) {
        aclaracionOcultadaId = "";
      }
      aplicarResumenAprendizajeSeguro(res);
      mostrarToast(
        esDatoExterno
          ? "Marcado como dato externo — no se creará regla"
          : "Aclaración guardada en el aprendizaje de la IA",
        esDatoExterno ? "info" : "success",
        3200
      );
      return true;
    } catch (e) {
      mostrarToast(`No se pudo guardar la aclaración: ${e}`, "error");
      return false;
    } finally {
      respondiendoAclaracion = false;
    }
  }

  async function omitirAclaracionIa() {
    const id = aprendizaje.aclaracion_pendiente?.correccion_id;
    if (!id || respondiendoAclaracion) return;
    respondiendoAclaracion = true;
    try {
      const res = await invoke("cmd_descartar_aclaracion_ia", {
        correccionId: id,
      });
      if (aclaracionOcultadaId === id) {
        aclaracionOcultadaId = "";
      }
      aplicarResumenAprendizajeSeguro(res);
    } catch (_) {
      aprendizaje = { ...aprendizaje, aclaracion_pendiente: null };
    } finally {
      respondiendoAclaracion = false;
    }
  }

  async function consolidarMemoriaIaManual(ambito = null) {
    if (consolidandoIa) return;
    consolidandoIa = true;
    try {
      diagnosticoIa = await invoke("cmd_consolidar_memoria_ia", {
        ambito: ambito || null,
      });
      await cargarResumenAprendizaje();
      mostrarToast(
        ambito && ambito !== "*"
          ? `Memoria de IA consolidada para ${ambito}`
          : "Memoria general de IA consolidada",
        "success",
        3200
      );
    } catch (e) {
      mostrarToast(`No se pudo consolidar la memoria de IA: ${e}`, "error", 4200);
    } finally {
      consolidandoIa = false;
    }
  }

  async function agregarHechoIa({ ambito = "*", categoria = "general", contenido = "" } = {}) {
    const texto = String(contenido || "").trim();
    if (!texto) return false;
    try {
      diagnosticoIa = await invoke("cmd_agregar_hecho_ia", {
        ambito: ambito || "*",
        categoria: categoria || "general",
        contenido: texto,
      });
      await cargarResumenAprendizaje();
      mostrarToast("Criterio permanente guardado para la IA", "success", 2800);
      return true;
    } catch (e) {
      mostrarToast(`No se pudo guardar el criterio: ${e}`, "error", 3600);
      return false;
    }
  }

  async function eliminarHechoIa(hechoId) {
    if (!hechoId) return;
    try {
      diagnosticoIa = await invoke("cmd_eliminar_hecho_ia", { hechoId });
      await cargarResumenAprendizaje();
      mostrarToast("Hecho eliminado de la memoria de IA", "info", 2800);
    } catch (e) {
      mostrarToast(`No se pudo eliminar el hecho: ${e}`, "error", 3600);
    }
  }

  async function eliminarItemPlaybookIa(itemId) {
    if (!itemId) return;
    try {
      diagnosticoIa = await invoke("cmd_eliminar_item_playbook_ia", { itemId });
      await cargarResumenAprendizaje();
      mostrarToast("Entrada retirada del Playbook de IA", "info", 2800);
    } catch (e) {
      mostrarToast(`No se pudo retirar la entrada del Playbook: ${e}`, "error", 3600);
    }
  }

  async function gestionarCriterioIa({
    accion,
    tipoObjeto,
    id,
    textoNuevo = null,
    ambitoNuevo = null,
    ambitoActual = ambitoDiagnosticoIa,
  } = {}) {
    if (!accion || !tipoObjeto || !id) return false;
    try {
      const amb = String(ambitoActual || ambitoDiagnosticoIa || "*").trim() || "*";
      diagnosticoIa = await invoke("cmd_gestionar_criterio_ia", {
        accion,
        tipoObjeto,
        id,
        textoNuevo: textoNuevo ?? null,
        ambitoNuevo: ambitoNuevo ?? null,
        ambitoActual: amb === "*" ? null : amb,
      });
      await cargarResumenAprendizaje();
      const etiquetaAccion =
        accion === "editar"
          ? "Criterio actualizado"
          : accion === "olvidar"
            ? "Criterio olvidado"
            : accion === "pausar"
              ? "Criterio pausado"
              : accion === "reactivar"
                ? "Criterio reactivado"
                : accion === "invertir"
                  ? "Preferencia invertida"
                  : accion === "mover_ambito"
                    ? "Alcance actualizado"
                    : "Memoria actualizada";
      mostrarToast(etiquetaAccion, "info", 2600);
      return true;
    } catch (e) {
      mostrarToast(`No se pudo actualizar el criterio: ${e}`, "error", 3600);
      return false;
    }
  }

  async function eliminarAliasIa({
    campo,
    entradaNorm,
    canonico,
    defensorAlcance = "*",
    ambitoActual = ambitoDiagnosticoIa,
  } = {}) {
    if (!campo || !entradaNorm || !canonico) return false;
    try {
      const amb = String(ambitoActual || ambitoDiagnosticoIa || "*").trim() || "*";
      diagnosticoIa = await invoke("cmd_eliminar_alias_ia", {
        campo,
        entradaNorm,
        canonico,
        defensorAlcance: defensorAlcance || "*",
        ambitoActual: amb === "*" ? null : amb,
      });
      await cargarResumenAprendizaje();
      mostrarToast("Abreviación olvidada de la memoria de IA", "info", 2600);
      return true;
    } catch (e) {
      mostrarToast(`No se pudo olvidar la abreviación: ${e}`, "error", 3600);
      return false;
    }
  }

  async function configurarCompletitudCampoIa({
    ambito = ambitoDiagnosticoIa,
    campo,
    modo,
  } = {}) {
    if (!campo || !modo) return false;
    try {
      const amb = String(ambito || ambitoDiagnosticoIa || "*").trim() || "*";
      diagnosticoIa = await invoke("cmd_configurar_completitud_campo_ia", {
        ambito: amb === "*" ? null : amb,
        campo,
        modo,
      });
      await cargarResumenAprendizaje();
      mostrarToast("Perfil de completitud actualizado", "success", 2400);
      return true;
    } catch (e) {
      mostrarToast(`No se pudo actualizar el perfil de completitud: ${e}`, "error", 3600);
      return false;
    }
  }

  async function reiniciarMemoriaAmbitoIa(ambito = ambitoDiagnosticoIa) {
    try {
      const amb = String(ambito || ambitoDiagnosticoIa || "*").trim() || "*";
      diagnosticoIa = await invoke("cmd_reiniciar_memoria_ambito", {
        ambito: amb === "*" ? null : amb,
      });
      await cargarResumenAprendizaje();
      mostrarToast(
        amb === "*"
          ? "Memoria general reiniciada (sin reglas ni hábitos previos)"
          : `Memoria reiniciada para ${amb}`,
        "info",
        3400
      );
      return true;
    } catch (e) {
      mostrarToast(`No se pudo reiniciar la memoria: ${e}`, "error", 3800);
      return false;
    }
  }

  async function cargarCapacidadPlanilla(nombreArchivo = archivoActual) {
    const dest = String(nombreArchivo || "").trim();
    if (!dest) {
      capacidadPlanilla = null;
      return;
    }
    try {
      capacidadPlanilla = await invoke("cmd_obtener_capacidad_planilla", {
        nombreArchivo: dest,
      });
    } catch {
      capacidadPlanilla = null;
    }
  }

  async function cargarLoteMasivoActivo() {
    try {
      loteMasivo = await invoke("cmd_obtener_lote_masivo_activo");
      if (loteMasivo?.archivo_destino) {
        await cargarCapacidadPlanilla(loteMasivo.archivo_destino);
      }
    } catch {
      loteMasivo = null;
    }
  }

  async function sincronizarTrasEnvioMasivo(res, { refrescar = true } = {}) {
    if (!res) return;
    loteMasivo = res.lote;
    if (res.capacidad) {
      capacidadPlanilla = res.capacidad;
    }
    if (res.totales && archivoActual && res.lote?.archivo_destino === archivoActual) {
      totales = res.totales;
      if (refrescar) {
        await recargarArchivoActual();
      }
    }
    if (refrescar) {
      await cargarResumenAprendizaje();
      programarAutoSyncDrive();
    }
  }

  async function prepararYProcesarMasivo({
    archivoDestino,
    textoDirecto = null,
    archivoNombre = null,
    archivoB64 = null,
    archivos = null,
  }) {
    if (procesandoMasivo) return;
    procesandoMasivo = true;
    mensajePreparacionMasivo = "Organizando audiencias del documento con IA...";
    progresoPreparacionMasivo = null;
    try {
      loteMasivo = await invoke("cmd_preparar_lote_masivo", {
        archivoDestino,
        textoDirecto,
        archivoNombre,
        archivoB64,
        archivos,
      });
      mensajePreparacionMasivo = "";
      progresoPreparacionMasivo = null;
      await cargarCapacidadPlanilla(archivoDestino);
      loteMasivo = await invoke("cmd_procesar_lote_masivo");
      mostrarToast(
        `Lote analizado (${loteMasivo?.total_casos ?? 0} casos)`,
        "success",
        3000
      );
    } catch (e) {
      mostrarToast(`Error procesando lote: ${e}`, "error", 4500);
    } finally {
      mensajePreparacionMasivo = "";
      progresoPreparacionMasivo = null;
      procesandoMasivo = false;
    }
  }

  async function guardarEdicionCasoMasivo({
    caso,
    datosFinales,
    comentarioUsuario = null,
  }) {
    const res = await invoke("cmd_guardar_edicion_caso_masivo", {
      casoId: caso.id,
      datosFinales,
      comentarioUsuario: comentarioUsuario || null,
    });
    if (res) {
      loteMasivo = res;
    }
    mostrarToast(`Cambios guardados en el caso #${caso.indice + 1}`, "success", 2400);
    return res;
  }

  async function enviarCasoMasivo({
    caso,
    datosFinales,
    comentarioUsuario = null,
    permitirDuplicado = false,
    refrescar = true,
  }) {
    const res = await invoke("cmd_enviar_caso_masivo", {
      casoId: caso.id,
      datosFinales,
      comentarioUsuario: comentarioUsuario || null,
      permitirDuplicado: Boolean(permitirDuplicado),
    });
    await sincronizarTrasEnvioMasivo(res, { refrescar });
    if (refrescar) {
      mostrarToast(`Caso #${caso.indice + 1} guardado en Excel`, "success", 2400);
    }
    return res;
  }

  async function enviarSegurosMasivo(listaSeguros = []) {
    if (!Array.isArray(listaSeguros) || listaSeguros.length === 0) return { enviados: 0 };
    if (capacidadPlanilla === null && loteMasivo?.archivo_destino) {
      await cargarCapacidadPlanilla(loteMasivo.archivo_destino);
    }
    if (capacidadPlanilla && capacidadPlanilla.disponibles === 0) {
      mostrarToast(
        "La planilla alcanzó el límite máximo de 100 registros. Selecciona o crea otra planilla.",
        "error",
        4200
      );
      return { enviados: 0, stoppedCaso: null, duplicado: null };
    }

    let enviados = 0;
    let detenidoPorLimite = false;
    let detenidoPorError = false;
    try {
      for (const c of listaSeguros) {
        if (capacidadPlanilla && capacidadPlanilla.disponibles === 0) {
          detenidoPorLimite = true;
          break;
        }
        try {
          await enviarCasoMasivo({
            caso: c,
            datosFinales: c.prediccion,
            comentarioUsuario: null,
            permitirDuplicado: false,
            refrescar: false,
          });
          enviados += 1;
        } catch (e) {
          const msg = String(e || "");
          if (msg.startsWith("POSIBLE_DUPLICADO:")) {
            let dup = null;
            try {
              dup = JSON.parse(msg.slice("POSIBLE_DUPLICADO:".length));
            } catch (_) {}
            mostrarToast(
              enviados > 0
                ? `${enviados} casos enviados. Caso #${c.indice + 1} requiere revisión por posible duplicado (${dup?.radicado || "revisa la planilla"}).`
                : `Caso #${c.indice + 1} requiere revisión: posible audiencia duplicada (${dup?.radicado || "revisa la planilla"}).`,
              "info",
              4200
            );
            return { enviados, stoppedCaso: c, duplicado: dup };
          }
          if (msg.toLowerCase().includes("límite máximo de 100") || msg.includes("100 audiencias")) {
            detenidoPorLimite = true;
            break;
          }
          detenidoPorError = true;
          mostrarToast(
            enviados > 0
              ? `${enviados} casos enviados. Se detuvo en caso #${c.indice + 1}: ${e}`
              : `Se detuvo en caso #${c.indice + 1}: ${e}`,
            "error",
            4000
          );
          break;
        }
      }
      if (detenidoPorLimite) {
        mostrarToast(
          enviados > 0
            ? `${enviados} casos enviados. La planilla alcanzó el límite máximo de 100 registros.`
            : "La planilla alcanzó el límite máximo de 100 registros.",
          "info",
          4200
        );
      } else if (enviados > 0 && !detenidoPorError) {
        mostrarToast(`${enviados} casos seguros enviados a Excel`, "success", 2800);
      }
      return { enviados, stoppedCaso: null, duplicado: null };
    } finally {
      if (enviados > 0) {
        if (archivoActual && loteMasivo?.archivo_destino === archivoActual) {
          await recargarArchivoActual();
        }
        await cargarResumenAprendizaje();
        programarAutoSyncDrive();
      }
    }
  }

  async function rechazarCasoMasivo({ caso, comentarioUsuario = null }) {
    try {
      loteMasivo = await invoke("cmd_rechazar_caso_masivo", {
        casoId: caso.id,
        comentarioUsuario: comentarioUsuario || null,
      });
      await cargarResumenAprendizaje();
      mostrarToast(`Caso #${caso.indice + 1} descartado por falta de información`, "info", 2800);
      programarAutoSyncDrive();
    } catch (e) {
      mostrarToast(`No se pudo descartar el caso: ${e}`, "error", 3600);
    }
  }

  async function confirmarDuplicadoCasoMasivo({
    caso,
    comentarioUsuario = null,
    casoConservado = null,
  }) {
    try {
      loteMasivo = await invoke("cmd_confirmar_duplicado_masivo", {
        casoId: caso.id,
        comentarioUsuario: comentarioUsuario || null,
      });
      await cargarResumenAprendizaje();
      const msg = casoConservado
        ? `Caso #${caso.indice + 1} descartado como duplicado. Caso #${casoConservado.indice + 1} queda disponible para revisar, enviar o rechazar.`
        : `Caso #${caso.indice + 1} descartado como duplicado (aprendizaje guardado)`;
      mostrarToast(msg, "info", 3200);
      programarAutoSyncDrive();
    } catch (e) {
      mostrarToast(`No se pudo marcar como duplicado: ${e}`, "error", 3600);
    }
  }

  async function descartarNoAudienciaCasoMasivo({ caso, comentarioUsuario = null }) {
    try {
      loteMasivo = await invoke("cmd_descartar_no_audiencia_masivo", {
        casoId: caso.id,
        comentarioUsuario: comentarioUsuario || null,
      });
      await cargarResumenAprendizaje();
      mostrarToast(
        `Caso #${caso.indice + 1} descartado como "No es audiencia" (aprendido para futuros lotes)`,
        "info",
        3000
      );
      programarAutoSyncDrive();
    } catch (e) {
      mostrarToast(`No se pudo marcar como no audiencia: ${e}`, "error", 3600);
    }
  }

  async function reevaluarPendientesMasivo() {
    if (procesandoMasivo) return;
    procesandoMasivo = true;
    try {
      loteMasivo = await invoke("cmd_reevaluar_pendientes_masivo");
      mostrarToast("Casos pendientes re-evaluados con tus últimos criterios", "success", 3000);
    } catch (e) {
      mostrarToast(`No se pudieron re-evaluar los pendientes: ${e}`, "error", 4000);
    } finally {
      procesandoMasivo = false;
    }
  }

  async function editarRecienEnviadoMasivo({
    caso,
    datosFinales,
    comentarioUsuario = null,
    permitirDuplicado = false,
  }) {
    const res = await invoke("cmd_editar_recien_enviado_masivo", {
      casoId: caso.id,
      datosFinales,
      comentarioUsuario: comentarioUsuario || null,
      permitirDuplicado: Boolean(permitirDuplicado),
    });
    await sincronizarTrasEnvioMasivo(res);
    mostrarToast(`Caso #${caso.indice + 1} actualizado en Excel`, "success", 2600);
    return res;
  }

  async function deshacerEnvioMasivo(caso) {
    try {
      const res = await invoke("cmd_deshacer_envio_masivo", {
        casoId: caso.id,
      });
      await sincronizarTrasEnvioMasivo(res);
      mostrarToast(`Envío del caso #${caso.indice + 1} revertido`, "info", 2800);
    } catch (e) {
      mostrarToast(`No se pudo deshacer el envío: ${e}`, "error", 3800);
    }
  }

  async function limpiarLoteMasivo() {
    try {
      await invoke("cmd_limpiar_lote_masivo");
      loteMasivo = null;
      mostrarToast("Lote masivo limpiado", "info", 2200);
    } catch (e) {
      mostrarToast(`No se pudo limpiar el lote: ${e}`, "error", 3200);
    }
  }

  function abrirModalCuenta() {
    errorDrive = "";
    modalActivo = "cuenta";
    cargarEstadoDrive();
  }

  async function cargarEstadoDrive() {
    try {
      const est = await invoke("cmd_obtener_estado_drive");
      driveEstado = est;
      driveAvatarError = false;
      if (est && typeof est.client_id_custom === "string") {
        driveClientIdDraft = est.client_id_custom;
      }
      return est;
    } catch (_) {
      return null;
    }
  }

  const INTERVALO_AUTO_SYNC_DRIVE_MS = 20 * 60 * 1000;
  let ultimoSyncCierreMs = 0;
  let ultimoSyncResumeMs = 0;
  let timerAutoSyncDrive = null;
  let cambiosPendientesDrive = false;
  let saliendoAndroidConSync = false;

  function cancelarAutoSyncDriveProgramado() {
    if (timerAutoSyncDrive !== null) {
      clearTimeout(timerAutoSyncDrive);
      timerAutoSyncDrive = null;
    }
  }

  function programarAutoSyncDrive(retrasoMs = 4000) {
    cambiosPendientesDrive = true;
    if (!driveEstado?.conectado || !driveEstado?.auto_sync) return;
    cancelarAutoSyncDriveProgramado();
    timerAutoSyncDrive = setTimeout(() => {
      timerAutoSyncDrive = null;
      if (driveEstado?.conectado && driveEstado?.auto_sync && !sincronizandoDrive) {
        sincronizarGoogleDrive(true);
      }
    }, retrasoMs);
  }

  function sincronizarAlCerrarEnSegundoPlano(forzarExplicito = false) {
    if (!driveEstado?.conectado || !driveEstado?.auto_sync || sincronizandoDrive) return;
    const forzar = Boolean(forzarExplicito || cambiosPendientesDrive);
    const ahora = Date.now();
    if (!forzar && ahora - ultimoSyncCierreMs < 15000) return;
    cancelarAutoSyncDriveProgramado();
    ultimoSyncCierreMs = ahora;
    invoke("cmd_sincronizar_drive_al_cerrar", { forzar })
      .then((ok) => {
        if (ok) cambiosPendientesDrive = false;
      })
      .catch(() => {});
  }

  function sincronizarAlVolverEnSegundoPlano() {
    if (!driveEstado?.conectado || !driveEstado?.auto_sync || sincronizandoDrive) return;
    const ahora = Date.now();
    if (ahora - ultimoSyncResumeMs < 60000) return;
    ultimoSyncResumeMs = ahora;
    sincronizarGoogleDrive(true);
  }

  async function sincronizarGoogleDrive(silencioso = false) {
    if (sincronizandoDrive) return;
    cancelarAutoSyncDriveProgramado();
    sincronizandoDrive = true;
    errorDrive = "";
    try {
      const res = await invoke("cmd_sincronizar_drive");
      cambiosPendientesDrive = false;
      ultimoSyncCierreMs = Date.now();
      await Promise.all([
        refrescarListaArchivos(),
        cargarConfigInicial(),
        cargarResumenAprendizaje(),
        cargarEstadoDrive(),
      ]);
      if (!archivoActual && archivosDisponibles.length > 0) {
        archivoActual = archivosDisponibles[0];
        await recargarArchivoActual();
      } else if (archivoActual) {
        await recargarArchivoActual();
      }
      if (vistaActiva === "estadisticas") {
        await cargarEstadisticas();
      }
      if (!silencioso || !res?.sin_cambios) {
        mostrarToast(
          res?.resumen_mensaje || "Sincronización con Google Drive completada",
          "success",
          4200
        );
      }
    } catch (e) {
      const msg = String(e);
      errorDrive = msg;
      await cargarEstadoDrive();
      if (!silencioso) {
        mostrarToast(msg, "error", 4800);
      }
    } finally {
      sincronizandoDrive = false;
    }
  }

  async function procesarCallbackGoogleAndroid(payload) {
    if (!payload) return;
    conectandoDrive = true;
    errorDrive = "";
    try {
      if (payload.error) {
        throw new Error(payload.errorDescription || payload.error);
      }
      if (!payload.code || !payload.state) {
        return;
      }
      const est = await invoke("cmd_completar_auth_drive_android", {
        code: String(payload.code),
        state: String(payload.state),
      });
      driveEstado = est;
      driveAvatarError = false;
      if (est && typeof est.client_id_custom === "string") {
        driveClientIdDraft = est.client_id_custom;
      }
      mostrarToast(
        est?.nombre
          ? `Sesión iniciada como ${est.nombre}`
          : est?.email
            ? `Conectado con Google Drive (${est.email})`
            : "Conectado con Google Drive",
        "success",
        4200
      );
      await sincronizarGoogleDrive(true);
    } catch (e) {
      const msg = String(e?.message || e);
      errorDrive = msg;
      mostrarToast(`No se pudo completar la conexión con Google: ${msg}`, "error", 4800);
    } finally {
      conectandoDrive = false;
    }
  }

  async function conectarGoogleDrive(clientIdCustom = "") {
    if (conectandoDrive) return;
    conectandoDrive = true;
    errorDrive = "";
    const override = String(clientIdCustom || "").trim() || null;
    try {
      const puente = obtenerPuenteAndroid();
      if (puente && typeof puente.openExternalAuthUrl === "function") {
        const inicio = await invoke("cmd_preparar_auth_drive_android", {
          clientIdOverride: override,
        });
        const abierto = puente.openExternalAuthUrl(inicio.auth_url);
        if (!abierto) {
          throw new Error("No se pudo abrir el navegador en Android para autorizar Google Drive.");
        }
        conectandoDrive = false;
        return;
      }

      const est = await invoke("cmd_conectar_drive_desktop", {
        clientIdOverride: override,
      });
      driveEstado = est;
      driveAvatarError = false;
      if (est && typeof est.client_id_custom === "string") {
        driveClientIdDraft = est.client_id_custom;
      }
      mostrarToast(
        est?.nombre
          ? `Sesión iniciada como ${est.nombre}`
          : est?.email
            ? `Conectado con Google Drive (${est.email})`
            : "Conectado con Google Drive",
        "success",
        4200
      );
      await sincronizarGoogleDrive(true);
    } catch (e) {
      const msg = String(e?.message || e);
      errorDrive = msg;
      mostrarToast(msg, "error", 4800);
    } finally {
      conectandoDrive = false;
    }
  }

  async function desconectarGoogleDrive() {
    errorDrive = "";
    cancelarAutoSyncDriveProgramado();
    cambiosPendientesDrive = false;
    try {
      const est = await invoke("cmd_desconectar_drive");
      driveEstado = est;
      driveAvatarError = false;
      mostrarToast("Sesión de Google cerrada", "info", 3200);
    } catch (e) {
      errorDrive = String(e);
      mostrarToast(`Error al desconectar Drive: ${e}`, "error", 4200);
    }
  }

  async function guardarConfigDrive(autoSync, clientIdCustom = "") {
    errorDrive = "";
    try {
      const limpio = String(clientIdCustom || "").trim();
      const est = await invoke("cmd_guardar_config_drive", {
        autoSync: Boolean(autoSync),
        clientIdCustom: limpio ? limpio : "",
      });
      driveEstado = est;
      if (est && typeof est.client_id_custom === "string") {
        driveClientIdDraft = est.client_id_custom;
      }
      mostrarToast("Preferencias de Google Drive guardadas", "success", 2800);
    } catch (e) {
      errorDrive = String(e);
      mostrarToast(`No se pudo guardar configuración de Drive: ${e}`, "error", 4200);
    }
  }

  async function exportarAprendizajeIa() {
    if (exportandoAprendizaje) return;
    exportandoAprendizaje = true;
    try {
      const ruta = await invoke("cmd_exportar_aprendizaje_ia");
      aprendizaje = {
        ...aprendizaje,
        pendientes_exportar: 0,
        pendientes_ia: 0,
        pendientes_uso: 0,
      };
      await entregarArchivoExportadoEnAndroid(
        ruta,
        `Uso de catálogos y aprendizaje exportados en: ${ruta}`,
        5000
      );
    } catch (e) {
      mostrarToast(String(e), "info", 4200);
    } finally {
      exportandoAprendizaje = false;
    }
  }

  async function guardarConfiguracionIa() {
    try {
      const res = await invoke("cmd_guardar_config", {
        config: {
          provider: settings.provider,
          openai_api_key: nuevaOpenAiKey.trim() || null,
          openai_model: settings.openai_model,
          gemini_api_key: nuevaGeminiKey.trim() || null,
          gemini_model: settings.gemini_model,
          theme: settings.theme,
          consolidacion_ia_activa: Boolean(settings.consolidacion_ia_activa),
          usar_resumen_consolidado: Boolean(settings.usar_resumen_consolidado),
        },
      });
      aiStatus = res.status;
      settings = {
        ...settings,
        provider: res.provider || settings.provider,
        openai_model: res.openai_model || settings.openai_model,
        gemini_model: res.gemini_model || settings.gemini_model,
        theme: res.theme || settings.theme,
        consolidacion_ia_activa: Boolean(
          res.consolidacion_ia_activa ?? settings.consolidacion_ia_activa
        ),
        usar_resumen_consolidado: Boolean(
          res.usar_resumen_consolidado ?? settings.usar_resumen_consolidado
        ),
      };
      nuevaOpenAiKey = "";
      nuevaGeminiKey = "";
      mostrarOpenAiKey = false;
      mostrarGeminiKey = false;
      modalActivo = null;
      mostrarToast("Configuración guardada", "success");
    } catch (e) {
      mostrarToast(`Error: ${e}`, "error");
    }
  }

  async function enfocarBusquedaRegistros() {
    if (vistaActiva !== "listado") {
      cambiarVista("listado");
    }
    await tick();
    const inputEl = document.getElementById("registros-busqueda-input");
    if (inputEl instanceof HTMLElement) {
      inputEl.focus();
      if (inputEl instanceof HTMLInputElement) {
        inputEl.select();
      }
    }
  }

  function manejarTecladoGlobal(e) {
    if (e.isComposing) return;
    const key = e.key.toLowerCase();

    if (modalActivo === "ia" && e.ctrlKey && e.key === "Enter") {
      e.preventDefault();
      procesarConIa();
      return;
    }

    if (e.key === "Escape") {
      if (modalActivo) {
        if (modalActivo === "actualizacion" && descargandoActualizacion) {
          return;
        }
        modalActivo = null;
        return;
      }
      if (modoEdicion) {
        cancelarEdicion();
        return;
      }
    }

    if (e.key === "F1") {
      e.preventDefault();
      modalActivo = modalActivo === "atajos" ? null : "atajos";
      return;
    }

    if (e.key === "F5") {
      e.preventDefault();
      if (modoEdicion) {
        guardarOActualizar(false);
      } else if (vistaActiva === "estadisticas") {
        cargarEstadisticas();
        mostrarToast("Estadísticas actualizadas", "info", 1400);
      } else {
        recargarArchivoActual();
        mostrarToast("Sincronizado con Excel", "info", 1400);
      }
      return;
    }

    if (!e.ctrlKey) return;

    if (e.shiftKey && key === "s") {
      e.preventDefault();
      if (archivoActual) descargarArchivo(archivoActual);
    } else if (key === "s") {
      e.preventDefault();
      guardarOActualizar(false);
    } else if (key === "n") {
      e.preventDefault();
      abrirCrearArchivoModal();
    } else if (key === "1") {
      e.preventDefault();
      cambiarVista("formulario");
    } else if (key === "2") {
      e.preventDefault();
      cambiarVista("listado");
    } else if (key === "3") {
      e.preventDefault();
      cambiarVista("estadisticas");
    } else if (key === "k") {
      e.preventDefault();
      enfocarBusquedaRegistros();
    } else if (key === "f" || key === "e") {
      e.preventDefault();
      cambiarVista(vistaActiva === "listado" ? "formulario" : "listado");
    } else if (key === "i") {
      e.preventDefault();
      abrirAutocompletarIa();
    } else if (key === "l") {
      e.preventDefault();
      limpiarFormulario();
    } else if (key === "t") {
      e.preventDefault();
      toggleTema();
    } else if (key === "b") {
      e.preventDefault();
      toggleSidebar();
    }
  }

  function toggleSidebar() {
    const esPantallaEstrecha =
      typeof window !== "undefined" && window.matchMedia("(max-width: 960px)").matches;
    if (esPantallaEstrecha) {
      sidebarMobileOpen = !sidebarMobileOpen;
      return;
    }
    sidebarColapsada = !sidebarColapsada;
    try {
      localStorage.setItem("sidebar-collapsed", String(sidebarColapsada));
    } catch (_) {}
  }

  function manejarAtrasAndroid() {
    if (typeof document !== "undefined") {
      try {
        const popoverAbierto = document.querySelector("[popover]:popover-open");
        if (popoverAbierto && typeof popoverAbierto.hidePopover === "function") {
          popoverAbierto.hidePopover();
          return "handled";
        }
      } catch (_) {}

      const menuFallback = document.querySelector(".folder-context-menu.is-fallback-open");
      if (menuFallback) {
        document.body?.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
        return "handled";
      }

      const desplegableAbierto = document.querySelector(".custom-select-popover, .calendar-popover");
      if (desplegableAbierto) {
        document.body?.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
        return "handled";
      }
    }

    if (!modalActivo && typeof document !== "undefined") {
      const dialogoAbierto = document.querySelector("dialog[open]");
      if (dialogoAbierto) {
        const cancelEvt = new Event("cancel", { cancelable: true });
        dialogoAbierto.dispatchEvent(cancelEvt);
        if (dialogoAbierto.open && typeof dialogoAbierto.close === "function") {
          dialogoAbierto.close();
        }
        return "handled";
      }
    }

    if (modalActivo) {
      if (modalActivo === "actualizacion" && descargandoActualizacion) {
        return "handled";
      }
      modalActivo = null;
      return "handled";
    }
    if (sidebarMobileOpen) {
      sidebarMobileOpen = false;
      return "handled";
    }
    if (modoEdicion) {
      cancelarEdicion();
      return "handled";
    }
    if (vistaActiva !== "formulario") {
      cambiarVista("formulario");
      return "handled";
    }
    const puente = obtenerPuenteAndroid();
    if (
      driveEstado?.conectado &&
      driveEstado?.auto_sync &&
      typeof puente?.moveToBackground === "function"
    ) {
      if (saliendoAndroidConSync) {
        return "exit";
      }
      saliendoAndroidConSync = true;
      cancelarAutoSyncDriveProgramado();
      mostrarToast("Sincronizando en la nube antes de salir...", "info", 3200);
      (async () => {
        try {
          await invoke("cmd_sincronizar_drive_al_cerrar", { forzar: true });
          cambiosPendientesDrive = false;
          ultimoSyncCierreMs = Date.now();
        } catch (_) {
        } finally {
          saliendoAndroidConSync = false;
          try {
            puente.moveToBackground();
          } catch (_) {}
        }
      })();
      return "handled";
    }
    return "exit";
  }

  onMount(() => {
    const actualizarImeInset = () => {
      if (typeof window === "undefined" || typeof document === "undefined") return;
      const vv = window.visualViewport;
      if (!vv) {
        document.documentElement.style.setProperty("--ime-inset", "0px");
        return;
      }
      const inset = Math.max(0, Math.round(window.innerHeight - vv.height - vv.offsetTop));
      document.documentElement.style.setProperty("--ime-inset", `${inset}px`);
    };
    let focusScrollTimer = null;
    const manejarFocusInScroll = (e) => {
      const target = e?.target;
      if (!(target instanceof HTMLElement)) return;
      const tag = target.tagName;
      if (tag !== "INPUT" && tag !== "TEXTAREA" && tag !== "SELECT") return;
      if (target instanceof HTMLInputElement && target.type === "hidden") return;
      if (target.hidden) return;
      if (focusScrollTimer) clearTimeout(focusScrollTimer);
      focusScrollTimer = setTimeout(() => {
        focusScrollTimer = null;
        if (!target.isConnected || document.activeElement !== target) return;
        const prefersReduced =
          typeof window !== "undefined" &&
          window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches;
        try {
          target.scrollIntoView({
            block: "center",
            behavior: prefersReduced ? "auto" : "smooth",
          });
        } catch (_) {}
      }, 140);
    };
    const manejarVisibilitySync = () => {
      if (typeof document === "undefined") return;
      if (document.visibilityState === "hidden") {
        sincronizarAlCerrarEnSegundoPlano();
      } else if (document.visibilityState === "visible") {
        sincronizarAlVolverEnSegundoPlano();
      }
    };
    actualizarImeInset();
    const vv = typeof window !== "undefined" ? window.visualViewport : null;
    vv?.addEventListener("resize", actualizarImeInset);
    vv?.addEventListener("scroll", actualizarImeInset);
    if (typeof window !== "undefined") {
      window.__lokusHandleAndroidBack = manejarAtrasAndroid;
      window.__lokusOnGoogleAuthCallback = procesarCallbackGoogleAndroid;
      window.__lokusOnAppBackground = sincronizarAlCerrarEnSegundoPlano;
      window.__lokusOnAppResume = sincronizarAlVolverEnSegundoPlano;
    }
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", manejarVisibilitySync);
      document.addEventListener("focusin", manejarFocusInScroll);
    }
    const intervaloAutoSyncDrive = setInterval(() => {
      if (typeof document !== "undefined" && document.visibilityState !== "visible") return;
      if (
        !driveEstado?.conectado ||
        !driveEstado?.auto_sync ||
        sincronizandoDrive ||
        conectandoDrive ||
        procesandoMasivo
      ) {
        return;
      }
      sincronizarGoogleDrive(true);
    }, INTERVALO_AUTO_SYNC_DRIVE_MS);
    return () => {
      cancelarAutoSyncDriveProgramado();
      clearInterval(intervaloAutoSyncDrive);
      if (focusScrollTimer) clearTimeout(focusScrollTimer);
      vv?.removeEventListener("resize", actualizarImeInset);
      vv?.removeEventListener("scroll", actualizarImeInset);
      if (typeof document !== "undefined") {
        document.documentElement.style.setProperty("--ime-inset", "0px");
        document.removeEventListener("visibilitychange", manejarVisibilitySync);
        document.removeEventListener("focusin", manejarFocusInScroll);
      }
      if (typeof window !== "undefined") {
        if (window.__lokusHandleAndroidBack === manejarAtrasAndroid) {
          delete window.__lokusHandleAndroidBack;
        }
        if (window.__lokusOnGoogleAuthCallback === procesarCallbackGoogleAndroid) {
          delete window.__lokusOnGoogleAuthCallback;
        }
        if (window.__lokusOnAppBackground === sincronizarAlCerrarEnSegundoPlano) {
          delete window.__lokusOnAppBackground;
        }
        if (window.__lokusOnAppResume === sincronizarAlVolverEnSegundoPlano) {
          delete window.__lokusOnAppResume;
        }
      }
    };
  });

  async function verificarActualizacionSilenciosa() {
    try {
      const res = await invoke("cmd_verificar_actualizacion");
      if (res?.hay_actualizacion) {
        infoActualizacion = res;
      }
    } catch (_) {
      // Verificación silenciosa: si no hay conexión o falla GitHub, no interrumpe al usuario.
    }
  }

  function abrirModalActualizacion() {
    if (!infoActualizacion?.hay_actualizacion) return;
    if (!descargandoActualizacion) {
      mensajeEstadoActualizacion = "";
    }
    modalActivo = "actualizacion";
  }

  async function instalarActualizacionAndroid() {
    if (descargandoActualizacion) return;
    const puente = obtenerPuenteAndroid();
    if (
      !infoActualizacion?.apk_url ||
      !infoActualizacion?.apk_nombre ||
      !infoActualizacion?.apk_sha256 ||
      typeof puente?.installUpdateApk !== "function"
    ) {
      mostrarToast("Abre la descarga desde GitHub para completar la actualización.", "info", 4500);
      return;
    }

    descargandoActualizacion = true;
    try {
      const cacheCoincide =
        apkDescargadoVerificado &&
        apkDescargadoVerificado.url === infoActualizacion.apk_url &&
        apkDescargadoVerificado.nombre === infoActualizacion.apk_nombre &&
        apkDescargadoVerificado.sha256 === infoActualizacion.apk_sha256 &&
        apkDescargadoVerificado.archivo;

      let archivo = cacheCoincide ? apkDescargadoVerificado.archivo : null;
      if (!archivo) {
        mensajeEstadoActualizacion = "Descargando y verificando la integridad del instalador...";
        archivo = await invoke("cmd_descargar_apk_actualizacion", {
          url: infoActualizacion.apk_url,
          nombreArchivo: infoActualizacion.apk_nombre,
          sha256Esperado: infoActualizacion.apk_sha256,
        });
        apkDescargadoVerificado = {
          url: infoActualizacion.apk_url,
          nombre: infoActualizacion.apk_nombre,
          sha256: infoActualizacion.apk_sha256,
          archivo,
        };
      }

      let raw = puente.installUpdateApk(archivo);
      let res = null;
      try {
        res = typeof raw === "string" ? JSON.parse(raw) : raw;
      } catch (_) {}

      // Si el archivo cacheado ya no existiera en disco, re-descargarlo una sola vez automáticamente.
      if (cacheCoincide && !res?.ok && !res?.needsPermission) {
        apkDescargadoVerificado = null;
        mensajeEstadoActualizacion = "Descargando y verificando la integridad del instalador...";
        archivo = await invoke("cmd_descargar_apk_actualizacion", {
          url: infoActualizacion.apk_url,
          nombreArchivo: infoActualizacion.apk_nombre,
          sha256Esperado: infoActualizacion.apk_sha256,
        });
        apkDescargadoVerificado = {
          url: infoActualizacion.apk_url,
          nombre: infoActualizacion.apk_nombre,
          sha256: infoActualizacion.apk_sha256,
          archivo,
        };
        raw = puente.installUpdateApk(archivo);
        res = null;
        try {
          res = typeof raw === "string" ? JSON.parse(raw) : raw;
        } catch (_) {}
      }

      if (res?.ok) {
        apkDescargadoVerificado = null;
        mensajeEstadoActualizacion = "";
        mostrarToast("Abriendo instalador de Android...", "success", 4500);
        if (modalActivo === "actualizacion") {
          modalActivo = null;
        }
        return;
      }
      if (res?.needsPermission) {
        const msg =
          res.message ||
          "Activa 'Permitir desde esta fuente' para Lokus y vuelve a pulsar Descargar e instalar.";
        mensajeEstadoActualizacion = msg;
        mostrarToast(msg, "info", 6000);
        return;
      }
      const errMsg = res?.error || "No se pudo iniciar la instalación en Android.";
      mensajeEstadoActualizacion = errMsg;
      mostrarToast(errMsg, "error", 6000);
    } catch (e) {
      const errMsg = String(e);
      mensajeEstadoActualizacion = errMsg;
      mostrarToast(errMsg, "error", 6000);
    } finally {
      descargandoActualizacion = false;
    }
  }

  async function abrirTiendaActualizacionesLinux() {
    if (abriendoTiendaLinux) return;
    abriendoTiendaLinux = true;
    try {
      const msg = await invoke("cmd_abrir_tienda_actualizaciones_linux");
      mostrarToast(msg || "Abriendo actualizaciones del sistema...", "success", 4500);
      modalActivo = null;
    } catch (e) {
      mostrarToast(String(e), "error", 6000);
    } finally {
      abriendoTiendaLinux = false;
    }
  }

  async function copiarComandoActualizacion(comando) {
    try {
      if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(comando);
        mostrarToast("Comando copiado al portapapeles", "success", 3000);
        return;
      }
      mostrarToast("Copia manualmente el comando mostrado en pantalla", "info", 4000);
    } catch (_) {
      mostrarToast("No se pudo copiar automáticamente; selecciona y copia el comando", "info", 4000);
    }
  }

  async function abrirDescargaActualizacion(url) {
    const raw = String(url || "").trim();
    const urlSegura = raw.startsWith("https://github.com/Trsitamskull/Lokus/")
      ? raw
      : "https://github.com/Trsitamskull/Lokus/releases/latest";

    const puente = obtenerPuenteAndroid();
    if (typeof puente?.openExternalAuthUrl === "function") {
      const abrio = puente.openExternalAuthUrl(urlSegura);
      if (abrio) {
        mostrarToast("Abriendo página oficial de descarga en el navegador...", "info", 4000);
      } else {
        mostrarToast("No se pudo abrir el navegador en este teléfono.", "error", 5000);
      }
      return;
    }

    try {
      await invoke("cmd_abrir_url_actualizacion", { url: urlSegura });
      mostrarToast("Abriendo página oficial de descarga en el navegador...", "info", 4000);
    } catch (e) {
      mostrarToast(String(e), "error", 5500);
    }
  }

  onMount(async () => {
    try {
      sidebarColapsada = localStorage.getItem("sidebar-collapsed") === "true";
    } catch (_) {}
    await cargarConfigInicial();
    cargarResumenAprendizaje();
    await refrescarListaArchivos();
    if (archivosDisponibles.length > 0 && !archivoActual) {
      archivoActual = archivosDisponibles[0];
      await recargarArchivoActual();
    }
    cargarLoteMasivoActivo();
    void verificarActualizacionSilenciosa();
    if (typeof window !== "undefined" && typeof window.__TAURI_INTERNALS__?.transformCallback === "function") {
      try {
        tauriListen("masivo://preparacion", (event) => {
          const p = event?.payload;
          if (p) {
            mensajePreparacionMasivo =
              p.mensaje || "Organizando audiencias del documento con IA...";
            progresoPreparacionMasivo = {
              bloque_actual: p.bloque_actual ?? 0,
              total_bloques: p.total_bloques ?? 0,
            };
          }
        });
        tauriListen("masivo://progreso", (event) => {
          const p = event?.payload;
          if (p && loteMasivo && p.lote_id === loteMasivo.id) {
            loteMasivo = {
              ...loteMasivo,
              procesados: p.procesados ?? loteMasivo.procesados,
            };
          }
        });
        tauriListen("drive://sincronizando-cierre", () => {
          mostrarToast("Sincronizando en la nube antes de cerrar...", "info", 4000);
        });
      } catch (_) {}
    }
    const puente = obtenerPuenteAndroid();
    const rawPending = puente?.consumePendingGoogleAuthCallback?.();
    if (rawPending) {
      try {
        await procesarCallbackGoogleAndroid(JSON.parse(rawPending));
      } catch (_) {}
    } else {
      const est = await cargarEstadoDrive();
      if (est?.conectado && est?.auto_sync) {
        sincronizarGoogleDrive(true);
      }
    }
  });
</script>

<svelte:window onkeydown={manejarTecladoGlobal} />

<div class="desktop-frame {sidebarColapsada ? 'sidebar-collapsed' : ''}">
  <Sidebar
    {archivosDisponibles}
    {carpetasDisponibles}
    {ordenCarpetas}
    {coloresCarpetas}
    {archivoActual}
    {totales}
    {aiStatus}
    theme={settings.theme}
    mobileOpen={sidebarMobileOpen}
    onCloseMobile={() => (sidebarMobileOpen = false)}
    onCrearArchivo={abrirCrearArchivoModal}
    onCrearCarpeta={abrirCrearCarpetaModal}
    onRenombrarCarpeta={abrirRenombrarCarpetaModal}
    onCambiarColorCarpeta={abrirColorCarpetaModal}
    onEliminarCarpeta={eliminarCarpetaSolicitada}
    onMoverArchivo={abrirMoverArchivoModal}
    onMoverPorArrastre={moverPorArrastre}
    onReordenarCarpetas={guardarOrdenCarpetas}
    onSeleccionarArchivo={seleccionarArchivo}
    onEditarArchivo={abrirEditarArchivoModal}
    onAbrirDefensorArchivo={abrirModalDefensoresArchivo}
    onAbrirRespaldos={abrirRespaldos}
    onDescargarArchivo={descargarArchivo}
    onEliminarArchivo={eliminarArchivo}
    onAbrirConfigIa={abrirConfiguracionIa}
    onAbrirAtajos={() => (modalActivo = "atajos")}
    onToggleTema={toggleTema}
  />

  <div class="workspace-pane">
    <header class="workspace-header">
      <div class="header-nav-wrap">
        <button
          type="button"
          class="mini-icon-btn sidebar-toggle-btn"
          onclick={toggleSidebar}
          aria-expanded={!sidebarColapsada}
          title={sidebarColapsada
            ? "Mostrar panel de planillas (Ctrl+B)"
            : "Ocultar panel de planillas (Ctrl+B)"}
          aria-label={sidebarColapsada
            ? "Mostrar panel de planillas"
            : "Ocultar panel de planillas"}
        >
          {#if sidebarColapsada}
            <PanelLeftOpen size={16} />
          {:else}
            <PanelLeftClose size={16} />
          {/if}
        </button>

        <span class="mobile-brand-title" aria-hidden="true">Lokus</span>

        <div class="topbar-nav" role="tablist" aria-label="Secciones principales">
          <button
            type="button"
            role="tab"
            aria-selected={vistaActiva === "formulario"}
            class="topbar-tab {vistaActiva === 'formulario' ? 'active' : ''}"
            onclick={() => cambiarVista("formulario")}
          >
            <FileText size={14} strokeWidth={2} />
            <span>Nueva Audiencia</span>
          </button>

          <span class="topbar-sep" aria-hidden="true"></span>

          <button
            type="button"
            role="tab"
            aria-selected={vistaActiva === "listado"}
            class="topbar-tab {vistaActiva === 'listado' ? 'active' : ''}"
            onclick={() => cambiarVista("listado")}
          >
            <List size={14} strokeWidth={2} />
            <span>Registros</span>
            <span class="tab-count">{totales.num_registros}</span>
          </button>

          <span class="topbar-sep" aria-hidden="true"></span>

          <button
            type="button"
            role="tab"
            aria-selected={vistaActiva === "masivo"}
            class="topbar-tab {vistaActiva === 'masivo' ? 'active' : ''}"
            onclick={() => cambiarVista("masivo")}
          >
            <Layers size={14} strokeWidth={2} />
            <span>Procesos Masivos</span>
            {#if loteMasivoPendientes > 0}
              <span class="tab-count">{loteMasivoPendientes}</span>
            {/if}
          </button>

          <span class="topbar-sep" aria-hidden="true"></span>

          <button
            type="button"
            role="tab"
            aria-selected={vistaActiva === "estadisticas"}
            class="topbar-tab {vistaActiva === 'estadisticas' ? 'active' : ''}"
            onclick={() => cambiarVista("estadisticas")}
          >
            <BarChart3 size={14} strokeWidth={2} />
            <span>Estadísticas</span>
          </button>
        </div>
      </div>

      <div class="header-right">
        {#if infoActualizacion?.hay_actualizacion}
          <button
            type="button"
            class="update-trigger-btn"
            onclick={abrirModalActualizacion}
            title={`Nueva versión v${infoActualizacion.version_disponible} disponible`}
            aria-label={`Nueva versión v${infoActualizacion.version_disponible} disponible`}
          >
            <ArrowUpCircle size={15} />
            <span class="update-trigger-label">Actualizar</span>
            <span class="update-trigger-dot" aria-hidden="true"></span>
          </button>
        {/if}

        <button
          type="button"
          class="mini-icon-btn share-learning-btn"
          onclick={abrirConfiguracionIa}
          title={aiStatus.configured
            ? `Configuración de IA (${aiStatus.model})`
            : "Configuración de IA"}
          aria-label="Configuración de IA"
        >
          <Settings size={15} />
        </button>

        <button
          type="button"
          class="mini-icon-btn share-learning-btn"
          onclick={() => abrirModalPortabilidad("exportar")}
          title="Exportar o importar respaldos y estadísticas"
          aria-label="Exportar o importar datos"
        >
          <Package size={15} />
        </button>

        <button
          type="button"
          class="mini-icon-btn share-learning-btn"
          onclick={exportarAprendizajeIa}
          disabled={exportandoAprendizaje}
          title={aprendizaje.puede_exportar || aprendizaje.total_correcciones > 0 || aprendizaje.total_audiencias_contabilizadas > 0
            ? `Compartir uso de catálogos y aprendizaje IA (${aprendizaje.total_audiencias_contabilizadas ?? 0} audiencias, ${aprendizaje.total_correcciones} correcciones, ${aprendizaje.pendientes_exportar} novedades)`
            : "Compartir uso de catálogos y aprendizaje IA (aún sin registros ni correcciones)"}
          aria-label="Compartir uso de catálogos y aprendizaje IA"
        >
          <Share2 size={15} />
          {#if aprendizaje.pendientes_exportar > 0}
            <span class="share-badge" aria-hidden="true">
              {aprendizaje.pendientes_exportar > 99 ? "99+" : aprendizaje.pendientes_exportar}
            </span>
          {/if}
        </button>

        <button
          type="button"
          class="account-trigger-btn {driveEstado?.conectado ? 'is-connected' : ''}"
          onclick={abrirModalCuenta}
          title={driveEstado?.conectado
            ? `Cuenta conectada: ${driveEstado.nombre || driveEstado.email || "Google Drive"}`
            : "Entrar con Google para guardar y sincronizar tus datos"}
          aria-label={driveEstado?.conectado
            ? "Cuenta de Google conectada"
            : "Cuenta de Google — Iniciar sesión"}
        >
          {#if driveEstado?.conectado}
            {#if driveEstado.foto_url && !driveAvatarError}
              <img
                src={driveEstado.foto_url}
                alt=""
                class="account-avatar"
                referrerpolicy="no-referrer"
                onerror={() => (driveAvatarError = true)}
              />
            {:else}
              <span class="account-avatar account-avatar-initials" aria-hidden="true">
                {inicialesCuenta}
              </span>
            {/if}
            <span class="account-trigger-label">{nombreCuentaCorto}</span>
            <span
              class="account-status-dot {sincronizandoDrive ? 'is-syncing' : ''}"
              aria-hidden="true"
            ></span>
          {:else}
            <User size={15} />
            <span class="account-trigger-label">Entrar</span>
          {/if}
        </button>
      </div>
    </header>

    {#if vistaActiva !== "estadisticas" && vistaActiva !== "masivo"}
      <div class="active-doc-bar">
        <div class="active-doc-left">
          <FileSpreadsheet size={14} strokeWidth={2} class="active-doc-icon" />
          <span class="active-doc-prefix">Trabajando en:</span>
          {#if archivoActual}
            {@const idxSlash = archivoActual.lastIndexOf("/")}
            {@const carpetaPart = idxSlash >= 0 ? archivoActual.slice(0, idxSlash) : ""}
            {@const nombrePart = idxSlash >= 0 ? archivoActual.slice(idxSlash + 1) : archivoActual}
            {#if carpetaPart}
              <span class="active-doc-folder">{carpetaPart.replaceAll("/", " / ")} /</span>
            {/if}
            <strong class="active-doc-name" title={archivoActual}>
              {nombrePart}
            </strong>
            <button
              type="button"
              class="mini-icon-btn active-doc-edit-btn"
              onclick={() => abrirEditarArchivoModal(archivoActual)}
              title="Editar o renombrar esta planilla"
              aria-label="Editar o renombrar esta planilla"
            >
              <Pencil size={13} />
            </button>
          {:else}
            <span class="active-doc-empty">Ninguna planilla abierta</span>
          {/if}
        </div>

        <div class="active-doc-right">
          {#if archivoActual}
            <button
              type="button"
              class="active-doc-defensor-btn {defensorArchivo ? '' : 'is-empty'}"
              onclick={() => abrirModalDefensoresArchivo(archivoActual)}
              title={defensorArchivo
                ? `Defensor asignado: ${defensorArchivo} (clic para cambiar)`
                : "Planilla sin defensor asignado: la IA usará el perfil general. Haz clic para asignar un defensor."}
            >
              <UserCheck size={12} />
              <span>
                {defensorArchivo || "Sin defensor (perfil general) · Asignar"}
              </span>
            </button>
            <span class="active-doc-sep" aria-hidden="true">·</span>
            <span class="active-doc-meta">{totales.num_registros}/100 reg.</span>
          {/if}
          <button
            type="button"
            class="inline-action-link active-doc-switch"
            onclick={() => (sidebarMobileOpen = true)}
          >
            Cambiar
          </button>
        </div>
      </div>
    {/if}

    <main class="workspace-scroll scroller">
      {#if vistaActiva === "formulario"}
        <AudienciaForm
          {archivoActual}
          sinPlanillas={archivosDisponibles.length === 0}
          {registros}
          {juzgadosGuardados}
          {tiposGuardados}
          {totales}
          {aiStatus}
          bind:textoIa
          {procesandoIa}
          {errorIa}
          {modoEdicion}
          {filaEditando}
          {numeroEditando}
          bind:radicado
          bind:juzgadoSeleccionado
          bind:juzgadoOtra
          bind:tipoSeleccionado
          bind:tipoOtra
          bind:realizada
          bind:fecha
          bind:hora
          bind:minuto
          bind:motivoSeleccionado
          bind:observaciones
          bind:inputRadicadoEl
          {formResetTick}
          onSubmit={() => guardarOActualizar(false)}
          onCancelarEdicion={() => cancelarEdicion()}
          onLimpiar={limpiarFormulario}
          onCrearArchivo={() => abrirCrearArchivoModal()}
          onAbrirImportar={() => abrirModalPortabilidad("importar")}
          onProcesarConIa={procesarConIa}
          onAbrirConfigIa={abrirConfiguracionIa}
          onVerTodos={() => cambiarVista("listado")}
          onEditarRegistro={cargarRegistroParaEdicion}
          onAgregarJuzgado={agregarJuzgadoUsuario}
          onEliminarJuzgado={eliminarJuzgadoUsuario}
          onAgregarTipo={agregarTipoAudienciaUsuario}
          onEliminarTipo={eliminarTipoAudienciaUsuario}
          aclaracionPendiente={aprendizaje.aclaracion_pendiente}
          {respondiendoAclaracion}
          onResponderAclaracion={responderAclaracionIa}
          onOmitirAclaracion={omitirAclaracionIa}
        />
      {:else if vistaActiva === "listado"}
        <RegistrosTable
          {registros}
          {totales}
          bind:filtroBusqueda
          bind:filtroEstado
          bind:filtroMotivo
          onClonar={clonarBaseParaNuevaSesion}
          onEditar={cargarRegistroParaEdicion}
          onEliminar={eliminarRegistroFila}
        />
      {:else if vistaActiva === "masivo"}
        <ProcesosMasivosView
          {archivosDisponibles}
          {archivoActual}
          {defensorArchivo}
          {aiStatus}
          {juzgadosGuardados}
          {tiposGuardados}
          {registros}
          lote={loteMasivo}
          {capacidadPlanilla}
          procesando={procesandoMasivo}
          mensajePreparacion={mensajePreparacionMasivo}
          progresoPreparacion={progresoPreparacionMasivo}
          onCambiarArchivoDestino={cargarCapacidadPlanilla}
          onPrepararYProcesar={prepararYProcesarMasivo}
          onGuardarEdicionCaso={guardarEdicionCasoMasivo}
          onEnviarCaso={enviarCasoMasivo}
          onEnviarSeguros={enviarSegurosMasivo}
          onRechazarCaso={rechazarCasoMasivo}
          onConfirmarDuplicado={confirmarDuplicadoCasoMasivo}
          onDescartarNoAudiencia={descartarNoAudienciaCasoMasivo}
          onReevaluarPendientes={reevaluarPendientesMasivo}
          onEditarRecienEnviado={editarRecienEnviadoMasivo}
          onDeshacerEnvio={deshacerEnvioMasivo}
          onLimpiarLote={limpiarLoteMasivo}
          onAbrirConfigIa={abrirConfiguracionIa}
          onAgregarJuzgado={agregarJuzgadoUsuario}
          onEliminarJuzgado={eliminarJuzgadoUsuario}
          onAgregarTipo={agregarTipoAudienciaUsuario}
          onEliminarTipo={eliminarTipoAudienciaUsuario}
        />
      {:else}
        <EstadisticasView
          stats={estadisticas}
          cargando={cargandoEstadisticas}
          bind:mesSeleccionado={statsMesSeleccionado}
          bind:archivoFiltro={statsArchivoFiltro}
          bind:defensorFiltro={statsDefensorFiltro}
          onFiltrarChange={cargarEstadisticas}
          onAbrirPlanilla={abrirPlanillaDesdeStats}
          onCopiarResumen={copiarResumenEstadisticas}
          onEliminarArchivada={solicitarEliminarArchivada}
        />
      {/if}
    </main>
  </div>
</div>

<Modals
  bind:modalActivo
  {defensorTargetArchivo}
  {defensorTargetNombre}
  {defensores}
  {carpetasDisponibles}
  bind:settings
  {aiStatus}
  bind:nombreNuevoArchivo
  bind:defensorNuevoArchivo
  bind:carpetaNuevoArchivo
  errorModalCrear={errorModalCrear}
  {errorModalDefensor}
  {archivoEditarTarget}
  bind:archivoEditarNombre
  bind:archivoEditarDefensor
  bind:archivoEditarCarpeta
  {errorModalEditarArchivo}
  {guardandoEdicionArchivo}
  bind:carpetaPadreNueva
  bind:nombreNuevaCarpeta
  bind:colorNuevaCarpeta
  {carpetaRenombrarActual}
  bind:carpetaRenombrarNueva
  bind:colorCarpetaRenombrar
  {colorCarpetaTarget}
  bind:colorCarpetaEditando
  {errorModalCarpeta}
  {archivoMoverTarget}
  bind:carpetaDestinoMover
  bind:carpetaDestinoNueva
  {errorModalMover}
  {eliminarTargetNombre}
  {eliminarTargetResumen}
  {eliminarCarpetaTarget}
  bind:conservarEstadisticasAlEliminar
  bind:portabilidadTab
  bind:tipoExportacion
  {exportandoPaquete}
  {archivoImportNombre}
  {inspeccionImportacion}
  {errorImportacion}
  bind:modoConflictoImport
  bind:importarConfigPaquete
  {importandoPaquete}
  bind:textoIa
  {procesandoIa}
  {errorIa}
  bind:nuevaOpenAiKey
  bind:nuevaGeminiKey
  bind:mostrarOpenAiKey
  bind:mostrarGeminiKey
  bind:confirmacionPendiente
  {ejecutandoConfirmacion}
  bind:duplicadoDetectado
  bind:filtroDefensores
  bind:nuevoDefensorDirectorio
  bind:defensorEditando
  bind:defensorEditandoValor
  bind:defensorPlanillaDraft
  {errorDefensores}
  {respaldosArchivo}
  {respaldosTarget}
  {cargandoRespaldos}
  {diagnosticoIa}
  {cargandoDiagnosticoIa}
  {ambitoDiagnosticoIa}
  {defensorArchivo}
  {consolidandoIa}
  {toast}
  onRefrescarDiagnosticoIa={cargarDiagnosticoIa}
  onConsolidarMemoriaIa={consolidarMemoriaIaManual}
  onAgregarHechoIa={agregarHechoIa}
  onEliminarHechoIa={eliminarHechoIa}
  onEliminarItemPlaybookIa={eliminarItemPlaybookIa}
  onGestionarCriterioIa={gestionarCriterioIa}
  onEliminarAliasIa={eliminarAliasIa}
  onConfigurarCompletitudCampoIa={configurarCompletitudCampoIa}
  onReiniciarMemoriaAmbito={reiniciarMemoriaAmbitoIa}
  {driveEstado}
  {sincronizandoDrive}
  {conectandoDrive}
  {errorDrive}
  bind:driveClientIdDraft
  onConectarDrive={conectarGoogleDrive}
  onDesconectarDrive={desconectarGoogleDrive}
  onSincronizarDrive={() => sincronizarGoogleDrive(false)}
  onGuardarConfigDrive={guardarConfigDrive}
  onCrearNuevoArchivo={crearNuevoArchivo}
  onDefensorNuevoChange={sincronizarNombreDesdeDefensorCrear}
  onNombreNuevoInput={marcarNombreNuevoEditadoManual}
  onUsarFormatoAutomaticoCrear={aplicarFormatoAutomaticoCrear}
  onGuardarEdicionArchivo={guardarEdicionArchivo}
  onUsarFormatoAutomaticoEditar={aplicarFormatoAutomaticoEditar}
  onCrearCarpeta={crearNuevaCarpeta}
  onRenombrarCarpeta={renombrarCarpetaExistente}
  onGuardarColorCarpeta={guardarColorCarpetaModal}
  onMoverArchivo={moverArchivoACarpeta}
  onConfirmarEliminarArchivo={confirmarEliminacionConOpciones}
  onConfirmarEliminarCarpeta={confirmarEliminacionCarpeta}
  onExportarPaquete={exportarPaqueteLokus}
  onSeleccionarArchivoImportar={seleccionarArchivoImportar}
  onEjecutarImportacion={ejecutarImportacionPaquete}
  onAbrirConfigIa={abrirConfiguracionIa}
  onProcesarConIa={procesarConIa}
  onGuardarConfigIa={guardarConfiguracionIa}
  onConfirmarSinHora={() => guardarOActualizar(true)}
  onConfirmarDuplicado={() => guardarOActualizar(ultimoPermitirHoraVacia, true)}
  onEjecutarConfirmacion={ejecutarConfirmacionModal}
  onAsignarDefensor={asignarDefensorAPlanilla}
  onAgregarDefensor={agregarDefensorADirectorio}
  onGuardarRenombreDefensor={guardarRenombreDefensor}
  onEliminarDefensor={eliminarDefensorDeDirectorio}
  onRenombrarDefensorDirecto={renombrarDefensorDirecto}
  onEliminarDefensorDirecto={eliminarDefensorDirecto}
  onRestaurarRespaldo={solicitarRestaurarRespaldo}
  {infoActualizacion}
  {abriendoTiendaLinux}
  {descargandoActualizacion}
  {mensajeEstadoActualizacion}
  onAbrirTiendaLinux={abrirTiendaActualizacionesLinux}
  onAbrirDescarga={abrirDescargaActualizacion}
  onInstalarAndroid={instalarActualizacionAndroid}
  onCopiarComandoActualizacion={copiarComandoActualizacion}
/>

{#if toast && !modalActivo}
  <div class="toast" role="status" aria-live="polite">
    <span>{toast.mensaje}</span>
  </div>
{/if}
