import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { pathToFileURL } from "node:url";

import {
  DEMO_PAGES,
  calcularTotalesRegistros,
  construirEstadisticasDemo,
  crearEstadoInicialDemo,
} from "../src/lib/demo/demoFixtures.js";

const DEFAULT_SHOT_PAGES = [
  "formulario",
  "listado",
  "masivo",
  "masivo-duplicados",
  "estadisticas",
];
const ALL_PAGE_IDS = DEMO_PAGES.map((p) => p.id);

export function parseDemoArgs(argv = []) {
  const opts = {
    check: false,
    shot: false,
    open: true,
    page: "formulario",
    pages: DEFAULT_SHOT_PAGES,
    themes: ["dark", "light"],
    theme: "dark",
    viewports: ["desktop", "mobile"],
    out: "/tmp/lokus_demo_shots",
    port: null,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--check") {
      opts.check = true;
    } else if (arg === "--shot") {
      opts.shot = true;
    } else if (arg === "--no-open") {
      opts.open = false;
    } else if (arg === "--page" && argv[i + 1]) {
      opts.page = String(argv[++i]).trim();
    } else if (arg === "--pages" && argv[i + 1]) {
      const raw = String(argv[++i]).trim();
      if (raw.toLowerCase() === "all") {
        opts.pages = [...ALL_PAGE_IDS];
      } else {
        const parsedPages = raw
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean);
        if (parsedPages.length === 0) {
          throw new Error(
            "Debes indicar al menos un escenario en --pages (o usar --pages all)."
          );
        }
        opts.pages = parsedPages;
      }
    } else if (arg === "--theme" && argv[i + 1]) {
      const raw = String(argv[++i]).trim().toLowerCase();
      opts.theme = raw === "light" ? "light" : "dark";
    } else if (arg === "--themes" && argv[i + 1]) {
      opts.themes = String(argv[++i])
        .split(",")
        .map((s) => (s.trim().toLowerCase() === "light" ? "light" : "dark"));
    } else if (arg === "--viewports" && argv[i + 1]) {
      opts.viewports = String(argv[++i])
        .split(",")
        .map((s) => (s.trim().toLowerCase() === "mobile" ? "mobile" : "desktop"));
    } else if (arg === "--out" && argv[i + 1]) {
      opts.out = String(argv[++i]).trim();
    } else if (arg === "--port" && argv[i + 1]) {
      const n = Number(argv[++i]);
      if (Number.isInteger(n) && n > 0 && n < 65536) {
        opts.port = n;
      }
    }
  }

  if (!opts.port) {
    opts.port = opts.shot ? 5179 : 5173;
  }
  return opts;
}

export function validarPrivacidadFixtures(estado) {
  const serialized = JSON.stringify(estado);
  const forbiddenPatterns = [
    { name: "Posible clave OpenAI", re: /\bsk-[a-zA-Z0-9]{16,}/ },
    { name: "Posible clave Gemini", re: /\bAIza[0-9A-Za-z_-]{20,}/ },
    {
      name: "Correo no ficticio",
      re: /[a-zA-Z0-9._%+-]+@(?!example\.invalid\b)[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}/,
    },
  ];
  for (const { name, re } of forbiddenPatterns) {
    if (re.test(serialized)) {
      throw new Error(`Se detectó contenido prohibido en fixtures demo (${name}).`);
    }
  }
  const casos = estado?.loteMasivo?.casos || [];
  casos.forEach((c, idx) => {
    assert.equal(
      c.indice,
      idx,
      `El caso masivo demo en posición ${idx} tiene indice=${c.indice}.`
    );
  });
}

function runChecks() {
  assert.ok(DEMO_PAGES.length >= 10, "Debe haber al menos 10 escenarios demo");
  const ids = new Set();
  for (const page of DEMO_PAGES) {
    assert.ok(page.id && typeof page.id === "string", "Escenario demo sin id");
    assert.ok(page.label && typeof page.label === "string", "Escenario demo sin label");
    assert.equal(ids.has(page.id), false, `Escenario duplicado: ${page.id}`);
    ids.add(page.id);
  }

  const estadoPoblado = crearEstadoInicialDemo({
    empty: false,
    conAclaracion: true,
    theme: "dark",
  });
  validarPrivacidadFixtures(estadoPoblado);
  assert.ok(estadoPoblado.archivos.length >= 2, "Debe haber al menos 2 planillas sintéticas");
  assert.ok(estadoPoblado.loteMasivo?.casos?.length === 6, "El lote demo debe tener 6 casos");
  assert.ok(estadoPoblado.aclaracionPendiente?.campos?.length > 0);

  const novKey = estadoPoblado.archivos[0];
  const totNov = calcularTotalesRegistros(estadoPoblado.registrosPorArchivo[novKey]);
  assert.equal(totNov.num_registros, 4);
  assert.equal(totNov.total_si, 2);
  assert.equal(totNov.total_no, 2);
  assert.equal(totNov.totales_motivos.length, 8);

  const stats = construirEstadisticasDemo(estadoPoblado);
  assert.equal(stats.total_audiencias, 6);
  assert.equal(stats.total_si, 3);
  assert.equal(stats.total_no, 3);
  assert.equal(stats.por_defensor.length, 2);
  assert.equal(stats.por_defensor[0].total, 4);

  const statsNov = construirEstadisticasDemo(estadoPoblado, { anio: 2026, mes: 11 });
  assert.equal(statsNov.total_audiencias, 4);
  assert.equal(statsNov.meses_disponibles.length, 2);

  // Agrupación por fecha del registro (una audiencia de 01/2027 en planilla de nov cuenta en Enero 2027)
  const estadoFechaMix = crearEstadoInicialDemo({ empty: false });
  estadoFechaMix.registrosPorArchivo[novKey].push({
    _demo_id: "nov-extra",
    numero: 5,
    fila_excel: 15,
    radicado: "DEMO FECHA FUTURA - 110016000000202700001",
    tipo: "Audiencia preliminar",
    fecha: "15/01/2027",
    hora: "10:00",
    juzgado: "Juzgado 1 Penal del Circuito Demo",
    realizada: "SI",
    motivo: "",
    observaciones: "",
  });
  const statsEne2027 = construirEstadisticasDemo(estadoFechaMix, {
    anio: 2027,
    mes: 1,
  });
  assert.equal(statsEne2027.total_audiencias, 1);
  assert.ok(
    statsEne2027.meses_disponibles.some((m) => m.anio === 2027 && m.mes === 1)
  );

  // Filtro explícito __SIN_ASIGNAR__
  estadoFechaMix.defensoresPorArchivo[novKey] = "";
  const statsSinAsignar = construirEstadisticasDemo(estadoFechaMix, {
    defensor: "__SIN_ASIGNAR__",
  });
  assert.equal(statsSinAsignar.total_planillas, 1);
  assert.equal(statsSinAsignar.total_audiencias, 5);

  assert.throws(() => parseDemoArgs(["--shot", "--pages", ","]), /--pages/);

  const estadoVacio = crearEstadoInicialDemo({ empty: true, theme: "light" });
  validarPrivacidadFixtures(estadoVacio);
  assert.equal(estadoVacio.archivos.length, 0);
  assert.equal(estadoVacio.loteMasivo, null);

  const parsedDefault = parseDemoArgs([]);
  assert.equal(parsedDefault.port, 5173);
  assert.equal(parsedDefault.page, "formulario");

  const parsedShot = parseDemoArgs([
    "--shot",
    "--pages",
    "all",
    "--themes",
    "dark,light",
    "--viewports",
    "desktop,mobile",
  ]);
  assert.equal(parsedShot.shot, true);
  assert.equal(parsedShot.port, 5179);
  assert.equal(parsedShot.pages.length, DEMO_PAGES.length);
  assert.deepEqual(parsedShot.themes, ["dark", "light"]);
  assert.deepEqual(parsedShot.viewports, ["desktop", "mobile"]);

  console.log(
    `OK: demo checks passed (${DEMO_PAGES.length} escenarios, 0 secretos/PII, totales y estadísticas verificados).`
  );
}

function inspeccionarPuerto(port) {
  return new Promise((resolve) => {
    const req = http.get(`http://localhost:${port}/`, (res) => {
      let body = "";
      let finished = false;
      const concluir = () => {
        if (finished) return;
        finished = true;
        const esLokus =
          res.statusCode === 200 &&
          body.includes("<title>Lokus — Gestor de Audiencias Judiciales</title>") &&
          body.includes("src/main.js");
        resolve(esLokus ? "lokus" : "ocupado");
      };
      res.setEncoding("utf8");
      res.on("data", (chunk) => {
        if (body.length < 65536) {
          body += chunk.slice(0, 65536 - body.length);
        }
        if (body.length >= 65536) {
          req.destroy();
          concluir();
        }
      });
      res.on("end", concluir);
      res.on("close", concluir);
    });
    req.on("error", () => resolve("libre"));
    req.setTimeout(800, () => {
      req.destroy();
      resolve("libre");
    });
  });
}

async function esperarServidor(port, timeoutMs = 20000) {
  const inicio = Date.now();
  while (Date.now() - inicio < timeoutMs) {
    if ((await inspeccionarPuerto(port)) === "lokus") return;
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error(`El servidor Vite de Lokus no respondió en http://localhost:${port}`);
}

function arrancarVite(port, quiet = false) {
  const viteBin = path.resolve("node_modules/vite/bin/vite.js");
  if (!fs.existsSync(viteBin)) {
    throw new Error(
      "No se encontró node_modules/vite/bin/vite.js. Ejecuta npm install primero."
    );
  }
  const child = spawn(
    process.execPath,
    [viteBin, "--port", String(port), "--strictPort"],
    {
      stdio: quiet ? ["ignore", "ignore", "ignore"] : "inherit",
      env: process.env,
    }
  );
  return child;
}

function abrirEnNavegador(url) {
  try {
    let child = null;
    if (process.platform === "linux") {
      child = spawn("xdg-open", [url], { stdio: "ignore", detached: true });
    } else if (process.platform === "darwin") {
      child = spawn("open", [url], { stdio: "ignore", detached: true });
    } else if (process.platform === "win32") {
      child = spawn("cmd.exe", ["/c", "start", "", url], {
        stdio: "ignore",
        detached: true,
        windowsHide: true,
      });
    }
    if (child) {
      child.on("error", () => {});
      child.unref();
    }
  } catch {
    // Si no hay entorno gráfico o comando abridor, el usuario puede abrir la URL impresa.
  }
}

async function runInteractiveDemo(opts) {
  const estadoPuerto = await inspeccionarPuerto(opts.port);
  if (estadoPuerto === "ocupado") {
    throw new Error(
      `El puerto ${opts.port} está ocupado por otro servicio (no es Lokus). Usa --port <otro>.`
    );
  }
  const viteProc = estadoPuerto === "lokus" ? null : arrancarVite(opts.port, false);

  const cerrarVite = () => {
    if (viteProc && !viteProc.killed) {
      viteProc.kill("SIGTERM");
    }
  };
  process.on("SIGINT", () => {
    cerrarVite();
    process.exit(0);
  });
  process.on("SIGTERM", () => {
    cerrarVite();
    process.exit(0);
  });

  await esperarServidor(opts.port);
  const url = `http://localhost:${opts.port}/?demo=1&page=${encodeURIComponent(
    opts.page
  )}&theme=${encodeURIComponent(opts.theme)}`;

  console.log("\n=== Lokus · Modo Demo Offline ===");
  console.log(`URL: ${url}`);
  console.log(
    `Escenarios disponibles: ${DEMO_PAGES.map((p) => p.id).join(", ")}`
  );
  console.log("Pulsa Ctrl+C para detener el modo demo.\n");

  if (opts.open) {
    abrirEnNavegador(url);
  }

  if (!viteProc) {
    return;
  }

  await new Promise((resolve) => {
    viteProc.on("exit", resolve);
  });
}

async function runScreenshots(opts) {
  if (!Array.isArray(opts.pages) || opts.pages.length === 0) {
    throw new Error("Debes indicar al menos un escenario en --pages.");
  }
  for (const pageId of opts.pages) {
    if (!ALL_PAGE_IDS.includes(pageId)) {
      throw new Error(`Escenario demo desconocido: ${pageId}`);
    }
  }
  const outDir = path.resolve(opts.out);
  fs.mkdirSync(outDir, { recursive: true });
  if (!fs.statSync(outDir).isDirectory()) {
    throw new Error(`La ruta de salida no es un directorio válido: ${outDir}`);
  }

  const estadoPuerto = await inspeccionarPuerto(opts.port);
  if (estadoPuerto === "ocupado") {
    throw new Error(
      `El puerto ${opts.port} está ocupado por otro servicio (no es Lokus). Usa --port <otro>.`
    );
  }

  const { chromium } = await import("@playwright/test");
  const viteProc = estadoPuerto === "lokus" ? null : arrancarVite(opts.port, true);

  let browser = null;
  const resumen = [];

  try {
    await esperarServidor(opts.port);
    browser = await chromium.launch({ headless: true });

    for (const pageId of opts.pages) {
      for (const theme of opts.themes) {
        for (const viewportName of opts.viewports) {
          const viewport =
            viewportName === "mobile"
              ? { width: 360, height: 780 }
              : { width: 1280, height: 800 };
          const context = await browser.newContext({ viewport });
          const page = await context.newPage();
          const pageErrors = [];
          const consoleErrors = [];

          page.on("pageerror", (err) => pageErrors.push(String(err)));
          page.on("console", (msg) => {
            if (msg.type() === "error") consoleErrors.push(msg.text());
          });

          const url = `http://localhost:${opts.port}/?demo=1&page=${encodeURIComponent(
            pageId
          )}&theme=${encodeURIComponent(theme)}&bar=0`;
          await page.goto(url, { waitUntil: "domcontentloaded" });
          await page.waitForFunction(
            (expected) => document.documentElement.dataset.lokusDemoReady === expected,
            pageId,
            { timeout: 15000 }
          );
          await page.evaluate(
            () =>
              new Promise((resolve) =>
                requestAnimationFrame(() => requestAnimationFrame(resolve))
              )
          );

          const overflow = await page.evaluate(() => ({
            scrollWidth: document.documentElement.scrollWidth,
            clientWidth: document.documentElement.clientWidth,
          }));

          if (pageErrors.length > 0 || consoleErrors.length > 0) {
            throw new Error(
              `Errores en ${pageId} (${theme}/${viewportName}): pageErrors=${JSON.stringify(
                pageErrors
              )} consoleErrors=${JSON.stringify(consoleErrors)}`
            );
          }
          if (overflow.scrollWidth > overflow.clientWidth + 1) {
            throw new Error(
              `Desbordamiento horizontal en ${pageId} (${theme}/${viewportName}): scrollWidth=${overflow.scrollWidth} > clientWidth=${overflow.clientWidth}`
            );
          }

          const filename = `${pageId}-${theme}-${viewportName}.png`;
          const shotPath = path.join(outDir, filename);
          await page.screenshot({ path: shotPath, fullPage: false });
          resumen.push({ pageId, theme, viewportName, shotPath });
          await context.close();
        }
      }
    }

    console.log(
      `\nOK: ${resumen.length} capturas demo generadas sin errores ni desbordamiento en ${outDir}:`
    );
    for (const item of resumen) {
      console.log(` - ${item.pageId} [${item.theme} / ${item.viewportName}] -> ${item.shotPath}`);
    }
  } finally {
    if (browser) {
      await browser.close().catch(() => {});
    }
    if (viteProc && !viteProc.killed) {
      viteProc.kill("SIGTERM");
    }
  }
}

const isMain =
  process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href;

if (isMain) {
  const opts = parseDemoArgs(process.argv.slice(2));
  if (opts.check) {
    runChecks();
  } else if (opts.shot) {
    runScreenshots(opts).catch((err) => {
      console.error("Error al generar capturas demo:", err);
      process.exit(1);
    });
  } else {
    runInteractiveDemo(opts).catch((err) => {
      console.error("Error al iniciar modo demo:", err);
      process.exit(1);
    });
  }
}
