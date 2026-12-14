import { MOTIVOS_LABELS } from "../constants.js";

export const DEMO_PAGES = [
  { id: "formulario", label: "Formulario principal" },
  { id: "onboarding", label: "Primer uso sin planillas", empty: true },
  {
    id: "formulario-ia",
    label: "Formulario con IA y aclaración",
    conAclaracion: true,
  },
  { id: "listado", label: "Listado de registros" },
  { id: "masivo", label: "Procesos Masivos · Por revisar" },
  { id: "masivo-duplicados", label: "Procesos Masivos · Duplicados" },
  { id: "masivo-falta-info", label: "Procesos Masivos · Falta info" },
  { id: "masivo-editar", label: "Edición en Procesos Masivos" },
  { id: "estadisticas", label: "Estadísticas globales" },
  { id: "config-ia", label: "Configuración y Memoria IA" },
  { id: "portabilidad", label: "Exportar e Importar (.lokus)" },
  { id: "atajos", label: "Atajos de teclado (F1)" },
];

export const TEXTO_IA_DEMO =
  "Juzgado 2 Penal del Circuito Demo, 14 de noviembre de 2026 a las 09:30 a. m., radicado 110016000000202600205, procesado ANDRÉS EJEMPLO TORRES, audiencia de juicio oral, realizada sin novedad con práctica testimonial.";

const INDICE_POR_MOTIVO = new Map(
  MOTIVOS_LABELS.map((label, idx) => [label.toLowerCase(), idx])
);

function normalizarClaveDefensorDemo(nombre = "") {
  return String(nombre || "")
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/^(?:defensora?\s+public[ao]|doctor[a]?|dra?|abg|lic)\.?\s+/i, "")
    .replace(/\s+/g, " ")
    .trim();
}

export function calcularTotalesRegistros(registros = []) {
  const totales_motivos = [0, 0, 0, 0, 0, 0, 0, 0];
  let total_si = 0;
  let total_no = 0;

  for (const reg of registros) {
    const realizada = String(reg?.realizada || "")
      .trim()
      .toUpperCase();
    if (realizada === "SI") {
      total_si += 1;
    } else if (realizada === "NO") {
      total_no += 1;
      const motivoIdx = INDICE_POR_MOTIVO.get(
        String(reg?.motivo || "")
          .trim()
          .toLowerCase()
      );
      if (typeof motivoIdx === "number") {
        totales_motivos[motivoIdx] += 1;
      }
    }
  }

  return {
    num_registros: registros.length,
    total_si,
    total_no,
    totales_motivos,
  };
}

const MESES_ES = [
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

function extraerMesDeArchivoDemo(nombreArchivo) {
  const lower = String(nombreArchivo || "").toLowerCase();
  if (lower.includes("octubre")) {
    return { anio: 2026, mes: 10, etiqueta: "Octubre 2026" };
  }
  if (lower.includes("noviembre")) {
    return { anio: 2026, mes: 11, etiqueta: "Noviembre 2026" };
  }
  return { anio: 2026, mes: 12, etiqueta: "Diciembre 2026" };
}

function extraerMesDeFechaDemo(fecha, archivoFallback) {
  const m = String(fecha || "")
    .trim()
    .match(/^(\d{1,2})\/(\d{1,2})\/(\d{4})$/);
  if (m) {
    const mes = Number(m[2]);
    const anio = Number(m[3]);
    if (mes >= 1 && mes <= 12 && anio >= 2000 && anio <= 2100) {
      return { anio, mes, etiqueta: `${MESES_ES[mes - 1]} ${anio}` };
    }
  }
  return extraerMesDeArchivoDemo(archivoFallback);
}

export function construirEstadisticasDemo(estado, filtros = {}) {
  const totalesGlobalesMotivos = [0, 0, 0, 0, 0, 0, 0, 0];
  let totalAudiencias = 0;
  let totalSi = 0;
  let totalNo = 0;
  let totalPlanillasConDatos = 0;

  const mesesMap = new Map();
  const planillasResumen = [];
  const porDefensorMap = new Map();
  const tieneFiltroMes = Boolean(filtros.anio && filtros.mes);
  const claveFiltroMes = tieneFiltroMes
    ? `${filtros.anio}-${String(filtros.mes).padStart(2, "0")}`
    : "";

  for (const archivo of estado.archivos || []) {
    const defensor = String(estado.defensoresPorArchivo?.[archivo] || "").trim();
    const registros = estado.registrosPorArchivo?.[archivo] || [];

    if (filtros.archivo && filtros.archivo !== archivo) continue;
    if (filtros.defensor) {
      if (filtros.defensor === "__SIN_ASIGNAR__") {
        if (defensor !== "") continue;
      } else if (
        normalizarClaveDefensorDemo(filtros.defensor) !==
        normalizarClaveDefensorDemo(defensor)
      ) {
        continue;
      }
    }

    for (const reg of registros) {
      const mesInfo = extraerMesDeFechaDemo(reg?.fecha, archivo);
      const claveMes = `${mesInfo.anio}-${String(mesInfo.mes).padStart(2, "0")}`;
      const prevMes = mesesMap.get(claveMes) || { ...mesInfo, cantidad: 0 };
      prevMes.cantidad += 1;
      mesesMap.set(claveMes, prevMes);
    }

    const registrosFiltrados = tieneFiltroMes
      ? registros.filter((reg) => {
          const mesInfo = extraerMesDeFechaDemo(reg?.fecha, archivo);
          const claveMes = `${mesInfo.anio}-${String(mesInfo.mes).padStart(2, "0")}`;
          return claveMes === claveFiltroMes;
        })
      : registros;

    if (tieneFiltroMes && registrosFiltrados.length === 0) {
      continue;
    }

    const tot = calcularTotalesRegistros(registrosFiltrados);
    totalAudiencias += tot.num_registros;
    totalSi += tot.total_si;
    totalNo += tot.total_no;
    for (let i = 0; i < 8; i += 1) {
      totalesGlobalesMotivos[i] += tot.totales_motivos[i] || 0;
    }
    if (tot.num_registros > 0) totalPlanillasConDatos += 1;

    const eff =
      tot.num_registros > 0
        ? Math.round((tot.total_si / tot.num_registros) * 1000) / 10
        : 0;

    planillasResumen.push({
      archivo,
      defensor,
      total_audiencias: tot.num_registros,
      total_si: tot.total_si,
      total_no: tot.total_no,
      efectividad_pct: eff,
      archivada: false,
    });

    const claveDef = defensor || "Sin asignar";
    const entryDef = porDefensorMap.get(claveDef) || {
      defensor: claveDef,
      total_audiencias: 0,
      total_si: 0,
      total_no: 0,
      totales_motivos: [0, 0, 0, 0, 0, 0, 0, 0],
      archivos: [],
    };
    entryDef.total_audiencias += tot.num_registros;
    entryDef.total_si += tot.total_si;
    entryDef.total_no += tot.total_no;
    for (let i = 0; i < 8; i += 1) {
      entryDef.totales_motivos[i] += tot.totales_motivos[i] || 0;
    }
    entryDef.archivos.push(archivo);
    porDefensorMap.set(claveDef, entryDef);
  }

  const por_defensor = Array.from(porDefensorMap.values()).map((d) => {
    let maxMotivo = "Sin aplazamientos";
    let maxVal = 0;
    d.totales_motivos.forEach((cnt, idx) => {
      if (cnt > maxVal) {
        maxVal = cnt;
        maxMotivo = MOTIVOS_LABELS[idx] || "Sin aplazamientos";
      }
    });
    return {
      defensor: d.defensor,
      total: d.total_audiencias,
      total_audiencias: d.total_audiencias,
      total_si: d.total_si,
      total_no: d.total_no,
      efectividad_pct:
        d.total_audiencias > 0
          ? Math.round((d.total_si / d.total_audiencias) * 1000) / 10
          : 0,
      motivo_frecuente: maxMotivo,
      archivos: d.archivos,
    };
  });

  const meses_disponibles = Array.from(mesesMap.values()).sort(
    (a, b) => b.anio - a.anio || b.mes - a.mes
  );

  return {
    total_audiencias: totalAudiencias,
    total_si: totalSi,
    total_no: totalNo,
    efectividad_pct:
      totalAudiencias > 0
        ? Math.round((totalSi / totalAudiencias) * 1000) / 10
        : 0,
    totales_motivos: totalesGlobalesMotivos,
    total_planillas: planillasResumen.length,
    total_planillas_con_datos: totalPlanillasConDatos,
    total_archivadas: 0,
    meses_disponibles,
    planillas: planillasResumen,
    defensores_disponibles: [...(estado.defensores || [])],
    por_defensor,
  };
}

function crearRegistrosNoviembreDemo() {
  return [
    {
      _demo_id: "nov-r1",
      numero: 1,
      fila_excel: 11,
      radicado: "CARLOS DEMO PRUEBA - 110016000000202600101",
      tipo: "Audiencia de juicio oral",
      fecha: "12/11/2026",
      hora: "08:30",
      juzgado: "Juzgado 1 Penal del Circuito Demo",
      realizada: "SI",
      motivo: "",
      observaciones: "Se practicaron testimonios y continuó el debate probatorio.",
    },
    {
      _demo_id: "nov-r2",
      numero: 2,
      fila_excel: 12,
      radicado: "LUCÍA MODELO RUIZ - 110016000000202600102",
      tipo: "Audiencia de acusación",
      fecha: "13/11/2026",
      hora: "10:00",
      juzgado: "Juzgado 2 Penal Municipal Demo",
      realizada: "NO",
      motivo: "Fiscalía",
      observaciones: "Aplazada por solicitud de la Fiscalía.",
    },
    {
      _demo_id: "nov-r3",
      numero: 3,
      fila_excel: 13,
      radicado: "MARTÍN FICCIÓN LÓPEZ - 110016000000202600103",
      tipo: "Audiencia preparatoria",
      fecha: "14/11/2026",
      hora: "14:00",
      juzgado: "Juzgado 1 Penal del Circuito Demo",
      realizada: "NO",
      motivo: "Juez",
      observaciones: "Reprogramada por cruce en la agenda del despacho.",
    },
    {
      _demo_id: "nov-r4",
      numero: 4,
      fila_excel: 14,
      radicado: "SOFÍA EJEMPLO DÍAZ - 110016000000202600104",
      tipo: "Audiencia concentrada",
      fecha: "15/11/2026",
      hora: "09:15",
      juzgado: "Juzgado Promiscuo Municipal Demo",
      realizada: "SI",
      motivo: "",
      observaciones: "Instalada y surtida en su totalidad sin novedades.",
    },
  ];
}

function crearRegistrosOctubreDemo() {
  return [
    {
      _demo_id: "oct-r1",
      numero: 1,
      fila_excel: 11,
      radicado: "PEDRO SINTÉTICO VERA - 110016000000202600081",
      tipo: "Audiencia de imputación",
      fecha: "20/10/2026",
      hora: "11:00",
      juzgado: "Juzgado 2 Penal Municipal Demo",
      realizada: "SI",
      motivo: "",
      observaciones: "Legalización de captura e imputación de cargos.",
    },
    {
      _demo_id: "oct-r2",
      numero: 2,
      fila_excel: 12,
      radicado: "VALERIA PRUEBA CANO - 110016000000202600082",
      tipo: "Audiencia de sentido de fallo",
      fecha: "22/10/2026",
      hora: "15:30",
      juzgado: "Juzgado 1 Penal del Circuito Demo",
      realizada: "NO",
      motivo: "Usuario",
      observaciones: "Usuario no compareció por incapacidad médica.",
    },
  ];
}

export function crearLoteMasivoDemo(
  destino,
  {
    incluirEnviado = false,
    defensor = "Dra. Elena Vargas",
    loteId = "lote-demo-1",
    fuenteNombre = "relacion_audiencias_demo.docx",
  } = {}
) {
  const casosBase = [
      {
        id: "demo-c1",
        indice: 0,
        fuente_documento: "relacion_audiencias_demo.docx",
        texto_original:
          "Dentro del radicado 110016000000202600101 CARLOS DEMO PRUEBA, el 18/11/2026 a las 08:30 a. m. ante el Juzgado 1 Penal del Circuito Demo, audiencia de juicio oral realizada sin novedad.",
        texto_organizado:
          "Dentro del radicado 110016000000202600101 (CARLOS DEMO PRUEBA), con fecha 18/11/2026, ante el Juzgado 1 Penal del Circuito Demo, a las 08:30, se llevó a cabo la audiencia de juicio oral, la cual fue realizada. Como observación, transcurrió sin novedad.",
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
          radicado: "CARLOS DEMO PRUEBA - 110016000000202600101",
          tipo: "Audiencia de juicio oral",
          fecha: "18/11/2026",
          hora: "08:30",
          juzgado: "Juzgado 1 Penal del Circuito Demo",
          realizada: "SI",
          motivo: "",
          observaciones: "Audiencia de juicio oral realizada sin novedad.",
        },
      },
      {
        id: "demo-c2",
        indice: 1,
        fuente_documento: "relacion_audiencias_demo.docx",
        texto_original:
          "Radicado 110016000000202600302 LAURA PRUEBA SOLANO, 18/11/2026 09:45 a. m., Juzgado 2 Penal Municipal Demo, audiencia preparatoria fracasada por solicitud de la Fiscalía.",
        texto_organizado:
          "Dentro del radicado 110016000000202600302 (LAURA PRUEBA SOLANO), con fecha 18/11/2026, ante el Juzgado 2 Penal Municipal Demo, a las 09:45, se programó audiencia preparatoria, la cual no fue realizada. Como observación, fracasó por solicitud de la Fiscalía.",
        estado: "por_revisar",
        confianza_porcentaje: 96,
        verificado_100: false,
        banda_confianza: "seguro_95",
        razones_incertidumbre: [
          "Nombre de despacho resuelto con alta coincidencia de historial.",
        ],
        campos_dudosos: [],
        posible_falta_info: false,
        pregunta_falta_info: "",
        archivo_destino: destino,
        prediccion: {
          radicado: "LAURA PRUEBA SOLANO - 110016000000202600302",
          tipo: "Audiencia preparatoria",
          fecha: "18/11/2026",
          hora: "09:45",
          juzgado: "Juzgado 2 Penal Municipal Demo",
          realizada: "NO",
          motivo: "Fiscalía",
          observaciones: "Audiencia no realizada por solicitud de la Fiscalía.",
        },
      },
      {
        id: "demo-c3",
        indice: 2,
        fuente_documento: "relacion_audiencias_demo.docx",
        texto_original:
          "J1PCD - 18 nov 2026 11:00am - DIEG0 EJEMPLO MORA - 110016000000202600303 - preacuerdo - suspendida por cruce juzgado, nueva fecha 02 dic.",
        texto_organizado:
          "Dentro del radicado 110016000000202600303 (DIEGO EJEMPLO MORA), con fecha 18/11/2026, ante el despacho J1PCD, a las 11:00, se convocó audiencia de celebración de preacuerdo, la cual no fue realizada. Como observación, suspendida por cruce del juzgado; nueva fecha 02/12/2026.",
        estado: "por_revisar",
        confianza_porcentaje: 84,
        verificado_100: false,
        banda_confianza: "poco_seguro_80",
        razones_incertidumbre: [
          "Despacho abreviado en el texto; verificar nombre completo.",
        ],
        campos_dudosos: ["juzgado"],
        posible_falta_info: false,
        pregunta_falta_info: "",
        archivo_destino: destino,
        prediccion: {
          radicado: "DIEGO EJEMPLO MORA - 110016000000202600303",
          tipo: "Audiencia de celebración de preacuerdo",
          fecha: "18/11/2026",
          hora: "11:00",
          juzgado: "Juzgado 1 Penal del Circuito Demo",
          realizada: "NO",
          motivo: "Juez",
          observaciones:
            "Suspendida por cruce del juzgado; reprogramada para el 02/12/2026.",
        },
      },
      {
        id: "demo-c4",
        indice: 3,
        fuente_documento: "relacion_audiencias_demo.docx",
        texto_original:
          "Registro repetido: CUI 110016000000202600101 CARLOS DEMO PRUEBA, 18/11/2026 08:30 a. m., J1PC Demo, juicio oral realizada.",
        texto_organizado:
          "Dentro del radicado 110016000000202600101 (CARLOS DEMO PRUEBA), con fecha 18/11/2026, ante J1PC Demo, a las 08:30, se celebró audiencia de juicio oral realizada.",
        estado: "por_revisar",
        confianza_porcentaje: 65,
        verificado_100: false,
        banda_confianza: "baja_seguridad",
        razones_incertidumbre: [
          "Posible duplicado detectado en la planilla o en el lote.",
          "Juzgado con sigla ambigua sin resolver.",
        ],
        campos_dudosos: ["juzgado"],
        posible_falta_info: false,
        pregunta_falta_info: "",
        posible_duplicado: {
          numero: 1,
          fila_excel: 0,
          radicado: "CARLOS DEMO PRUEBA - 110016000000202600101",
          fecha: "18/11/2026",
          hora: "08:30",
          tipo: "Audiencia de juicio oral",
          juzgado: "Juzgado 1 Penal del Circuito Demo",
        },
        archivo_destino: destino,
        prediccion: {
          radicado: "CARLOS DEMO PRUEBA - 110016000000202600101",
          tipo: "Audiencia de juicio oral",
          fecha: "18/11/2026",
          hora: "08:30",
          juzgado: "J1PC Demo",
          realizada: "SI",
          motivo: "",
          observaciones: "Audiencia de juicio oral realizada.",
        },
      },
      {
        id: "demo-c5",
        indice: 4,
        fuente_documento: "relacion_audiencias_demo.docx",
        texto_original:
          "18/11/2026, Juzgado Promiscuo Municipal Demo, CAMILA MODELO ARIAS - 110016000000202600305, audiencia concentrada, se realizó sin novedad (hora no registrada).",
        texto_organizado:
          "Dentro del radicado 110016000000202600305 (CAMILA MODELO ARIAS), con fecha 18/11/2026, ante el Juzgado Promiscuo Municipal Demo, se realizó audiencia concentrada sin novedad.",
        estado: "falta_info",
        confianza_porcentaje: 92,
        verificado_100: false,
        banda_confianza: "revisar_90",
        razones_incertidumbre: ["Falta la hora en el texto fuente."],
        campos_dudosos: ["hora"],
        posible_falta_info: true,
        pregunta_falta_info:
          "Falta la hora de la audiencia según el perfil del defensor.",
        archivo_destino: destino,
        prediccion: {
          radicado: "CAMILA MODELO ARIAS - 110016000000202600305",
          tipo: "Audiencia concentrada",
          fecha: "18/11/2026",
          hora: "",
          juzgado: "Juzgado Promiscuo Municipal Demo",
          realizada: "SI",
          motivo: "",
          observaciones: "Audiencia concentrada realizada sin novedad.",
        },
      },
      {
        id: "demo-c6",
        indice: 5,
        fuente_documento: fuenteNombre,
        texto_original:
          "Radicado 110016000000202600104 SOFÍA EJEMPLO DÍAZ, 15/11/2026 09:15 a. m., Juzgado Promiscuo Municipal Demo, audiencia concentrada realizada.",
        texto_organizado:
          "Dentro del radicado 110016000000202600104 (SOFÍA EJEMPLO DÍAZ), con fecha 15/11/2026, ante el Juzgado Promiscuo Municipal Demo, a las 09:15, se realizó audiencia concentrada sin novedades.",
        estado: "enviado",
        confianza_porcentaje: 100,
        verificado_100: true,
        banda_confianza: "verificado_100",
        razones_incertidumbre: [],
        campos_dudosos: [],
        posible_falta_info: false,
        pregunta_falta_info: "",
        fila_excel: 14,
        huella_excel: "nov-r4",
        archivo_destino: destino,
        prediccion: {
          radicado: "SOFÍA EJEMPLO DÍAZ - 110016000000202600104",
          tipo: "Audiencia concentrada",
          fecha: "15/11/2026",
          hora: "09:15",
          juzgado: "Juzgado Promiscuo Municipal Demo",
          realizada: "SI",
          motivo: "",
          observaciones: "Instalada y surtida en su totalidad sin novedades.",
        },
      },
      {
        id: "demo-c7",
        indice: 6,
        fuente_documento: "relacion_audiencias_demo.docx",
        texto_original:
          "RELACIÓN CRONOLÓGICA DE DILIGENCIAS JUDICIALES · 1. Resumen Ejecutivo de Gestión y Control Procesal: El presente informe consolida la cobertura del período seleccionado.",
        texto_organizado: "",
        estado: "falta_info",
        confianza_porcentaje: 42,
        verificado_100: false,
        banda_confianza: "baja_seguridad",
        razones_incertidumbre: [
          "Falta radicado.",
          "Falta fecha.",
          "Bloque informativo o encabezado sin diligencia concreta.",
        ],
        campos_dudosos: ["radicado", "tipo", "juzgado", "fecha"],
        posible_falta_info: true,
        pregunta_falta_info:
          "Este bloque parece un título o resumen del informe; si no corresponde a una audiencia, pulsa «No es audiencia».",
        archivo_destino: destino,
        prediccion: {
          radicado: "",
          tipo: "",
          fecha: "",
          hora: "",
          juzgado: "",
          realizada: "",
          motivo: "",
          observaciones: "",
        },
      },
  ];
  const casos = incluirEnviado
    ? casosBase
    : casosBase.filter((c) => c.estado !== "enviado");
  return {
    id: loteId,
    creado: "2026-11-18T08:30:00-05:00",
    archivo_destino: destino,
    defensor,
    fuente_nombre: fuenteNombre,
    total_casos: casos.length,
    procesados: casos.length,
    ediciones_desde_ultima_reevaluacion: 0,
    casos: casos.map((c) => ({ ...c, fuente_documento: fuenteNombre })),
  };
}

export function crearEstadoInicialDemo({
  empty = false,
  conAclaracion = false,
  theme = "dark",
} = {}) {
  const defensores = ["Dra. Elena Vargas", "Dr. Mateo Ríos"];
  const archivos = empty
    ? []
    : [
        "2026/Noviembre/audiencias_noviembre_demo.xlsx",
        "2026/Octubre/audiencias_octubre_demo.xlsx",
      ];
  const carpetas = empty ? [] : ["2026", "2026/Octubre", "2026/Noviembre"];
  const coloresCarpetas = empty
    ? {}
    : {
        "2026": "azul",
        "2026/Octubre": "verde",
        "2026/Noviembre": "amber",
      };
  const defensoresPorArchivo = empty
    ? {}
    : {
        "2026/Noviembre/audiencias_noviembre_demo.xlsx": "Dra. Elena Vargas",
        "2026/Octubre/audiencias_octubre_demo.xlsx": "Dr. Mateo Ríos",
      };
  const registrosPorArchivo = empty
    ? {}
    : {
        "2026/Noviembre/audiencias_noviembre_demo.xlsx":
          crearRegistrosNoviembreDemo(),
        "2026/Octubre/audiencias_octubre_demo.xlsx":
          crearRegistrosOctubreDemo(),
      };

  const aclaracionInicial = conAclaracion
    ? {
        id: "demo-corr-1",
        pregunta:
          "En este caso elegiste «Juez» como motivo aunque el acta menciona solicitud de la defensa. ¿Qué criterio quieres recordar?",
        campos: [
          {
            campo: "motivo",
            valor_ia: "Defensor Confianza",
            valor_usuario: "Juez",
          },
        ],
      }
    : null;

  const playbookItems = [
    {
      id: "demo-pb-1",
      seccion: "siglas_y_despachos",
      ambito: "elena vargas",
      texto:
        "J1PCD equivale a Juzgado 1 Penal del Circuito Demo cuando aparece como sigla abreviada.",
      util: 5,
      danino: 0,
      activo: true,
      creado: "2026-11-10T10:00:00-05:00",
      ultima_actualizacion: "2026-11-15T10:00:00-05:00",
    },
  ];

  const hechosSemanticos = [
    {
      id: "demo-hecho-1",
      ambito: "elena vargas",
      categoria: "observaciones",
      clave: "obs-resumen-conciso",
      contenido:
        "En observaciones resumir el motivo principal del aplazamiento y la nueva fecha en una sola oración.",
      confianza: 0.92,
      activo: true,
      origen: "aclaracion_usuario",
      ultima_actualizacion: "2026-11-15T10:00:00-05:00",
    },
  ];

  const heuristicas = [
    {
      id: "inyectar_reprogramacion",
      ambito: "*",
      categoria: "observaciones",
      texto:
        "Añadir 'Reprogramada para: ...' automáticamente en observaciones",
      activo: true,
      estado: "predeterminada",
      confianza: 0.84,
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

  const aliasValidados = [
    {
      campo: "juzgado",
      entrada_norm: "j1pcd",
      canonico: "Juzgado 1 Penal del Circuito Demo",
      defensor_alcance: "elena vargas",
      aciertos: 5,
    },
    {
      campo: "juzgado",
      entrada_norm: "j2pmd",
      canonico: "Juzgado 2 Penal Municipal Demo",
      defensor_alcance: "*",
      aciertos: 4,
    },
  ];

  const completitudCampos = [
    { campo: "radicado", tasa_presencia: 1.0, muestras: 18, modo_usuario: "auto" },
    { campo: "juzgado", tasa_presencia: 0.94, muestras: 18, modo_usuario: "auto" },
    { campo: "hora", tasa_presencia: 0.83, muestras: 18, modo_usuario: "auto" },
  ];

  const reglasDestacadas = [
    {
      id: "demo-regla-1",
      estado: "activa",
      campo_objetivo: "juzgado",
      origen: "induccion_llm",
      defensor_alcance: "*",
      regla:
        "Conservar abreviaciones estándar de juzgados cuando el despacho ya esté validado.",
      impresiones: 14,
      aciertos_directos: 13,
      fallos_directos: 1,
      confianza_q10: 0.86,
    },
  ];

  const respaldosPorArchivo = empty
    ? {}
    : {
        "2026/Noviembre/audiencias_noviembre_demo.xlsx":
          crearRegistrosNoviembreDemo(),
        "2026/Octubre/audiencias_octubre_demo.xlsx":
          crearRegistrosOctubreDemo(),
      };

  return {
    provider: "openai",
    openaiModel: "gpt-6-luna",
    geminiModel: "gemini-2.5-flash",
    theme: theme === "light" ? "light" : "dark",
    consolidacionIaActiva: true,
    usarResumenConsolidado: true,
    defensores,
    juzgados: [
      "Juzgado 1 Penal del Circuito Demo",
      "Juzgado 2 Penal Municipal Demo",
      "Juzgado Promiscuo Municipal Demo",
    ],
    tiposAudiencia: [],
    carpetas,
    ordenCarpetas: [...carpetas],
    coloresCarpetas,
    archivos,
    defensoresPorArchivo,
    registrosPorArchivo,
    respaldosPorArchivo,
    loteMasivo: empty
      ? null
      : crearLoteMasivoDemo("2026/Noviembre/audiencias_noviembre_demo.xlsx", {
          incluirEnviado: true,
        }),
    aciertos: 18,
    totalCorrecciones: 3,
    totalReglas: 4,
    pendientesExportar: 2,
    pendientesIa: 1,
    pendientesUso: 1,
    totalAudienciasContabilizadas: 12,
    aclaracionPendiente: aclaracionInicial,
    ambitoDiagnosticoActual: "*",
    consolidacionesTotales: 1,
    presionGlobal: 0.45,
    ultimaConsolidacion: {
      id: "demo-cons-1",
      fecha: "2026-11-15T14:20:00-05:00",
      ambito: "*",
      nombre_ambito: "General (transversal)",
      modelo: "openai:gpt-6-luna",
      acciones_reglas: [],
      resumen_actualizado:
        "Priorizar juzgados completos en planillas demo y conservar fechas de reprogramación en observaciones.",
      sugerencias_build: [],
      telemetria_disparo: {
        ambito: "*",
        presion: 0.45,
        umbral_adaptativo: 4.5,
        probabilidad_disparo: 0.25,
        muestra_rng: 0.1,
        manual: true,
        razones: ["demo_inicial"],
      },
    },
    perfilesSinteticos: [
      {
        ambito: "*",
        nombre_ambito: "General (transversal)",
        resumen:
          "Uso consistente de formato 24h en Excel y conservación de radicados con nombre completo del procesado.",
        version: 1,
        ultima_actualizacion: "2026-11-15T14:20:00-05:00",
      },
    ],
    playbookItems,
    hechosSemanticos,
    heuristicas,
    aliasValidados,
    completitudCampos,
    reglasDestacadas,
    driveConectado: false,
    driveEmail: "",
    driveNombre: "",
    driveFotoUrl: "",
    driveAutoSync: true,
    driveUltimaSync: "",
  };
}
