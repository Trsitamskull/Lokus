export const TIPOS_AUDIENCIA = [
  "Alegatos de conclusión",
  "Aplicación principio de oportunidad",
  "Audiencia concentrada",
  "Audiencia de acusación",
  "Audiencia de celebración de preacuerdo",
  "Audiencia de conciliación",
  "Audiencia de conexidad",
  "Audiencia de continuación de juicio oral",
  "Audiencia de control de legalidad",
  "Audiencia de formulación de acusación",
  "Audiencia de individualización de pena",
  "Audiencia de imputación",
  "Audiencia de incidente de reparación integral",
  "Audiencia de juicio oral",
  "Audiencia de juzgamiento",
  "Audiencia de lectura de decisión",
  "Audiencia de lectura de sentencia",
  "Audiencia de libertad por vencimiento de términos",
  "Audiencia de medidas de aseguramiento",
  "Audiencia de nulidad",
  "Audiencia de preclusión",
  "Audiencia de prórroga",
  "Audiencia de revisión de medida",
  "Audiencia de sentido de fallo",
  "Audiencia de verificación de allanamiento a cargos",
  "Audiencia de verificación de cumplimiento",
  "Audiencia preliminar",
  "Audiencia preparatoria",
  "Sentencia",
  "Otra",
];

export const MOTIVOS_LABELS = [
  "Juez",
  "Fiscalía",
  "Usuario",
  "INPEC",
  "Víctima",
  "ICBF",
  "Defensor Confianza",
  "Defensor Público",
];

export const HORAS_RAPIDAS = [
  { h24: "07", h12: "07", m: "30", periodo: "AM", label: "7:30 AM" },
  { h24: "08", h12: "08", m: "00", periodo: "AM", label: "8:00 AM" },
  { h24: "09", h12: "09", m: "00", periodo: "AM", label: "9:00 AM" },
  { h24: "10", h12: "10", m: "00", periodo: "AM", label: "10:00 AM" },
  { h24: "14", h12: "02", m: "00", periodo: "PM", label: "2:00 PM" },
  { h24: "15", h12: "03", m: "00", periodo: "PM", label: "3:00 PM" },
];

export function normalizarClaveCatalogo(texto = "") {
  return String(texto || "")
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim()
    .replace(/\s+/g, " ")
    .toLowerCase();
}

export const MESES_ES = [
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

export function generarNombrePlanilla(defensor = "", fechaRef = new Date()) {
  const limpio = String(defensor || "")
    .replace(/[<>:"/\\|?*.\u0000-\u001f]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (!limpio) return "";

  const soloLetras = limpio.replace(/[^\p{L}]/gu, "");
  const esTodoMayus =
    soloLetras.length > 0 && soloLetras === soloLetras.toLocaleUpperCase("es");

  const baseDefensor = limpio.replace(/\s+/g, "_").replace(/^_+|_+$/g, "");
  if (!baseDefensor) return "";

  const mesBase = MESES_ES[fechaRef.getMonth()] || "Mes";
  const mes = esTodoMayus ? mesBase.toLocaleUpperCase("es") : mesBase;
  const anio = fechaRef.getFullYear();
  return `${baseDefensor}_${mes}_${anio}`;
}

export const COLORES_CARPETA = [
  { id: "", label: "Predeterminado", cssVar: "var(--text-secondary)" },
  { id: "azul", label: "Azul", cssVar: "var(--folder-azul)" },
  { id: "verde", label: "Verde", cssVar: "var(--folder-verde)" },
  { id: "ambar", label: "Ámbar", cssVar: "var(--folder-ambar)" },
  { id: "coral", label: "Coral", cssVar: "var(--folder-coral)" },
  { id: "rosa", label: "Rosa", cssVar: "var(--folder-rosa)" },
  { id: "violeta", label: "Violeta", cssVar: "var(--folder-violeta)" },
  { id: "turquesa", label: "Turquesa", cssVar: "var(--folder-turquesa)" },
];

export const MODELOS_GEMINI = [
  "gemini-2.5-flash",
  "gemini-2.5-pro",
  "gemini-2.5-flash-lite",
  "gemini-3-flash-preview",
  "gemini-3.1-pro-preview",
  "gemini-3.1-flash-lite-preview",
  "gemini-flash-latest",
  "gemini-pro-latest",
];

export const MODELOS_OPENAI = [
  "gpt-6-luna",
  "gpt-5-mini",
  "gpt-5",
  "gpt-5-nano",
  "gpt-4.1-mini",
  "gpt-4.1",
  "gpt-4.1-nano",
  "o4-mini",
  "gpt-4o-mini",
  "gpt-4o",
];

// Catálogo base de despachos judiciales penales (Cesar, Magdalena, La Guajira y denominaciones generales)
export const JUZGADOS_BASE = [
  // Cesar — Valledupar y municipios
  "Juzgado 1 Penal Municipal con Función de Control de Garantías de Valledupar",
  "Juzgado 2 Penal Municipal con Función de Control de Garantías de Valledupar",
  "Juzgado 3 Penal Municipal con Función de Control de Garantías de Valledupar",
  "Juzgado 4 Penal Municipal con Función de Control de Garantías de Valledupar",
  "Juzgado 5 Penal Municipal con Función de Control de Garantías de Valledupar",
  "Juzgado 7 Penal Municipal con Función de Control de Garantías de Valledupar",
  "Juzgado 1 Penal Municipal con Funciones de Conocimiento de Valledupar",
  "Juzgado 2 Penal Municipal con Funciones de Conocimiento de Valledupar",
  "Juzgado 3 Penal Municipal con Funciones de Conocimiento de Valledupar",
  "Juzgado 8 Penal Municipal con Funciones de Conocimiento de Valledupar",
  "Juzgado 9 Penal Municipal con Funciones de Conocimiento de Valledupar",
  "Juzgado 10 Penal Municipal con Funciones de Conocimiento de Valledupar",
  "Juzgado 11 Penal Municipal con Funciones de Conocimiento de Valledupar",
  "Juzgado 13 Penal Municipal con Funciones de Conocimiento de Valledupar",
  "Juzgado 801 Penal Municipal con Función de Conocimiento Transitorio de Valledupar",
  "Juzgado 1 Penal del Circuito con Funciones de Conocimiento de Valledupar",
  "Juzgado 2 Penal del Circuito con Funciones de Conocimiento de Valledupar",
  "Juzgado 3 Penal del Circuito con Funciones de Conocimiento de Valledupar",
  "Juzgado 4 Penal del Circuito con Funciones de Conocimiento de Valledupar",
  "Juzgado 5 Penal del Circuito con Funciones de Conocimiento de Valledupar",
  "Juzgado 6 Penal del Circuito con Funciones de Conocimiento de Valledupar",
  "Juzgado 7 Penal del Circuito con Funciones de Conocimiento de Valledupar",
  "Juzgado 8 Penal del Circuito con Función de Conocimiento de Valledupar",
  "Juzgado 9 Penal del Circuito con Función de Conocimiento de Valledupar",
  "Juzgado 10 Penal del Circuito con Función de Conocimiento de Valledupar",
  "Juzgado 1 Penal del Circuito Especializado de Valledupar",
  "Juzgado 2 Penal del Circuito Especializado de Valledupar",
  "Juzgado 3 Penal del Circuito Especializado de Valledupar",
  "Juzgado 4 Penal del Circuito Especializado de Valledupar",
  "Juzgado 1 de Ejecución de Penas y Medidas de Seguridad de Valledupar",
  "Juzgado 2 de Ejecución de Penas y Medidas de Seguridad de Valledupar",
  "Juzgado Penal del Circuito para Adolescentes de Valledupar",
  "Juzgado 1 Promiscuo Municipal de Aguachica",
  "Juzgado 2 Promiscuo Municipal de Aguachica",
  "Juzgado 3 Promiscuo Municipal de Aguachica",
  "Juzgado Penal del Circuito de Aguachica",
  "Juzgado 1 Promiscuo del Circuito de Aguachica",
  "Juzgado 2 Promiscuo del Circuito de Aguachica",
  "Juzgado 3 Penal del Circuito con Función de Conocimiento Aguachica",
  "Juzgado 1 Promiscuo Municipal de Agustín Codazzi",
  "Juzgado 2 Promiscuo Municipal de Agustín Codazzi",
  "Juzgado Promiscuo Municipal de Bosconia",
  "Juzgado Promiscuo del Circuito de Chiriguaná",
  "Juzgado Promiscuo Municipal de Chiriguaná",
  "Juzgado Promiscuo Primero Municipal de Chiriguaná",
  "Juzgado Promiscuo Segundo Municipal de Chiriguaná",
  "Juzgado Promiscuo Municipal de Chimichagua",
  "Juzgado Promiscuo Municipal de Curumaní",
  "Juzgado Promiscuo Municipal de La Jagua de Ibirico",
  "Juzgado Promiscuo Municipal de El Copey",
  "Juzgado Promiscuo Municipal del Paso",
  "Juzgado Promiscuo Municipal de San Alberto",
  "Juzgado 1 Promiscuo Municipal de San Alberto",
  "Tribunal Superior del Distrito Judicial de Valledupar - Sala Penal",
  "Tribunal Penal de Valledupar",

  // Magdalena — Santa Marta y municipios
  "Juzgado 1 Penal Municipal con Función de Control de Garantías de Santa Marta",
  "Juzgado 2 Penal Municipal con Función de Control de Garantías de Santa Marta",
  "Juzgado 3 Penal Municipal con Función de Control de Garantías de Santa Marta",
  "Juzgado 4 Penal Municipal con Función de Control de Garantías de Santa Marta",
  "Juzgado 5 Penal Municipal con Función de Control de Garantías de Santa Marta",
  "Juzgado 1 Penal Municipal con Funciones de Conocimiento de Santa Marta",
  "Juzgado 2 Penal Municipal con Funciones de Conocimiento de Santa Marta",
  "Juzgado 1 Penal del Circuito con Funciones de Conocimiento de Santa Marta",
  "Juzgado 2 Penal del Circuito con Funciones de Conocimiento de Santa Marta",
  "Juzgado 3 Penal del Circuito con Funciones de Conocimiento de Santa Marta",
  "Juzgado 4 Penal del Circuito con Funciones de Conocimiento de Santa Marta",
  "Juzgado 5 Penal del Circuito con Funciones de Conocimiento de Santa Marta",
  "Juzgado Penal del Circuito Especializado de Santa Marta",
  "Juzgado 1 de Ejecución de Penas y Medidas de Seguridad de Santa Marta",
  "Juzgado 2 de Ejecución de Penas y Medidas de Seguridad de Santa Marta",
  "Juzgado 1 Promiscuo Municipal de Ciénaga",
  "Juzgado 2 Promiscuo Municipal de Ciénaga",
  "Juzgado 3 Promiscuo Municipal de Ciénaga",
  "Juzgado Penal del Circuito de Ciénaga",
  "Juzgado Promiscuo Municipal de Fundación",
  "Juzgado Penal del Circuito de Fundación",
  "Juzgado Promiscuo Municipal de El Banco",
  "Juzgado Penal del Circuito de El Banco",
  "Juzgado Promiscuo Municipal de Plato",
  "Juzgado Penal del Circuito de Plato",
  "Juzgado Promiscuo Municipal de Pivijay",
  "Juzgado Promiscuo Municipal de Aracataca",
  "Tribunal Superior del Distrito Judicial de Santa Marta - Sala Penal",

  // La Guajira — Riohacha, Maicao y municipios
  "Juzgado 1 Penal Municipal con Función de Control de Garantías de Riohacha",
  "Juzgado 2 Penal Municipal con Función de Control de Garantías de Riohacha",
  "Juzgado 3 Penal Municipal con Función de Control de Garantías de Riohacha",
  "Juzgado 1 Penal Municipal con Funciones de Conocimiento de Riohacha",
  "Juzgado 2 Penal Municipal con Funciones de Conocimiento de Riohacha",
  "Juzgado 1 Penal del Circuito de Riohacha",
  "Juzgado 2 Penal del Circuito de Riohacha",
  "Juzgado 3 Penal del Circuito de Riohacha",
  "Juzgado Penal del Circuito Especializado de Riohacha",
  "Juzgado de Ejecución de Penas y Medidas de Seguridad de Riohacha",
  "Juzgado 1 Promiscuo Municipal de Maicao",
  "Juzgado 2 Promiscuo Municipal de Maicao",
  "Juzgado 3 Promiscuo Municipal de Maicao",
  "Juzgado Penal del Circuito de Maicao",
  "Juzgado 1 Promiscuo Municipal de San Juan del Cesar",
  "Juzgado 2 Promiscuo Municipal de San Juan del Cesar",
  "Juzgado Promiscuo del Circuito de San Juan del Cesar",
  "Juzgado Promiscuo Municipal de Fonseca",
  "Juzgado Promiscuo Municipal de Villanueva",
  "Juzgado Promiscuo del Circuito de Villanueva",
  "Juzgado Promiscuo Municipal de Uribia",
  "Juzgado Promiscuo Municipal de Barrancas",
  "Tribunal Superior del Distrito Judicial de Riohacha - Sala Penal",

  // Denominaciones abreviadas / generales frecuentes
  "Juzgado 1 Penal del Circuito",
  "Juzgado 2 Penal del Circuito",
  "Juzgado 3 Penal del Circuito",
  "Juzgado 4 Penal del Circuito",
  "Juzgado 5 Penal del Circuito",
  "Juzgado 6 Penal del Circuito",
  "Juzgado 7 Penal del Circuito",
  "Juzgado 8 Penal del Circuito",
  "Juzgado 9 Penal del Circuito",
  "Juzgado 10 Penal del Circuito",
  "Juzgado 1 Penal Municipal",
  "Juzgado 2 Penal Municipal",
  "Juzgado 3 Penal Municipal",
  "Juzgado 4 Penal Municipal",
  "Juzgado 5 Penal Municipal",
  "Juzgado 6 Penal Municipal",
  "Juzgado 7 Penal Municipal",
  "Juzgado 8 Penal Municipal",
  "Juzgado 9 Penal Municipal",
  "Juzgado 10 Penal Municipal",
  "Juzgado 11 Penal Municipal",
  "Juzgado 13 Penal Municipal",
  "Juzgado Promiscuo Municipal",
  "Juzgado Promiscuo del Circuito",
  "Juzgado Penal del Circuito Especializado",
];

export function esFechaCalendarioValida(str = "") {
  const m = /^(\d{2})\/(\d{2})\/(\d{4})$/.exec(String(str || "").trim());
  if (!m) return false;
  const dia = Number(m[1]);
  const mes = Number(m[2]);
  const anio = Number(m[3]);
  if (anio < 2018 || anio > 2050 || mes < 1 || mes > 12 || dia < 1 || dia > 31) {
    return false;
  }
  const obj = new Date(anio, mes - 1, dia);
  return (
    obj.getFullYear() === anio &&
    obj.getMonth() === mes - 1 &&
    obj.getDate() === dia
  );
}

export function obtenerFechaHoyStr() {
  const hoy = new Date();
  const d = String(hoy.getDate()).padStart(2, "0");
  const m = String(hoy.getMonth() + 1).padStart(2, "0");
  const y = hoy.getFullYear();
  return `${d}/${m}/${y}`;
}

export function convertir24a12(h24Str) {
  const limpio = String(h24Str || "").trim();
  if (!limpio || !/^\d{1,2}$/.test(limpio)) return null;
  const h = Number(limpio);
  if (h < 0 || h > 23) return null;
  if (h === 0) return { hora12: "12", periodo: "AM" };
  if (h < 12) return { hora12: String(h).padStart(2, "0"), periodo: "AM" };
  if (h === 12) return { hora12: "12", periodo: "PM" };
  return { hora12: String(h - 12).padStart(2, "0"), periodo: "PM" };
}

export function convertir12a24(h12Str, per) {
  const limpio = String(h12Str || "").trim();
  if (!limpio || !/^\d{1,2}$/.test(limpio)) return "";
  const h = Number(limpio);
  if (h < 1 || h > 12) return "";
  if (per === "AM") return String(h === 12 ? 0 : h).padStart(2, "0");
  return String(h === 12 ? 12 : h + 12).padStart(2, "0");
}

export function validarHora12Partes(hora12Str, minutoStr) {
  const h12 = String(hora12Str || "").trim();
  const m = String(minutoStr || "").trim();
  if (!h12 && !m) return "";
  if (!h12 && m) return "Indica la hora (01 a 12) junto con los minutos.";
  if (!/^\d{1,2}$/.test(h12) || Number(h12) < 1 || Number(h12) > 12) {
    return "La hora debe estar entre 01 y 12.";
  }
  if (m && (!/^\d{1,2}$/.test(m) || Number(m) > 59)) {
    return "Los minutos deben estar entre 00 y 59.";
  }
  return "";
}

export function parsearHoraHHMM(hhmmStr = "") {
  const limpio = String(hhmmStr || "").trim();
  const m = /^(\d{1,2}):(\d{1,2})$/.exec(limpio);
  if (!m) return { hora: "", minuto: "" };
  const hNum = Number(m[1]);
  const minNum = Number(m[2]);
  if (hNum < 0 || hNum > 23 || minNum < 0 || minNum > 59) {
    return { hora: "", minuto: "" };
  }
  return {
    hora: String(hNum).padStart(2, "0"),
    minuto: String(minNum).padStart(2, "0"),
  };
}

export function formatearHoraHHMM(hora24Str = "", minutoStr = "") {
  const h = String(hora24Str || "").trim();
  const m = String(minutoStr || "").trim();
  if (!h && !m) return "";
  return `${(h || "00").padStart(2, "0")}:${(m || "00").padStart(2, "0")}`;
}
