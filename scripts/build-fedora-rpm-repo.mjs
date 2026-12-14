import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

const DEFAULT_BASE_URL = "https://trsitamskull.github.io/Lokus";
const RELEASES_URL = "https://github.com/Trsitamskull/Lokus/releases";

export function normalizarBaseUrl(url) {
  const raw = String(url ?? "").trim();
  if (!raw) {
    throw new Error("La URL base del repositorio RPM no puede estar vacía.");
  }
  if (/\s/.test(raw)) {
    throw new Error("La URL base del repositorio RPM no puede contener espacios.");
  }
  let parsed;
  try {
    parsed = new URL(raw);
  } catch {
    throw new Error(`URL base del repositorio RPM inválida: ${raw}`);
  }
  if (parsed.protocol !== "https:") {
    throw new Error(
      `La URL base del repositorio RPM debe usar https:// (recibido: ${parsed.protocol}).`
    );
  }
  return raw.replace(/\/+$/, "");
}

export function escaparHtml(texto) {
  return String(texto ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

export function normalizarNombreRpm(fileName) {
  const limpio = String(fileName ?? "").trim();
  if (!limpio) {
    throw new Error("El nombre del archivo RPM no puede estar vacío.");
  }
  return limpio.replace(/\.rpm$/i, ".rpm");
}

function parsearSemverTriple(version) {
  const raw = String(version ?? "")
    .trim()
    .replace(/^[vV]/, "")
    .split("+")[0]
    .trim();
  if (!raw || raw.includes("-")) return null;
  const parts = raw.split(".");
  if (parts.length !== 3) return null;
  const nums = parts.map((p) => (/^\d+$/.test(p) ? Number(p) : NaN));
  if (nums.some((n) => !Number.isSafeInteger(n))) return null;
  return nums;
}

export function compararSemver(a, b) {
  const va = parsearSemverTriple(a);
  const vb = parsearSemverTriple(b);
  if (!va || !vb) return null;
  for (let i = 0; i < 3; i += 1) {
    if (va[i] > vb[i]) return 1;
    if (va[i] < vb[i]) return -1;
  }
  return 0;
}

function resolverRutaParaComparar(p) {
  const resolved = path.resolve(p);
  try {
    return fs.realpathSync(resolved);
  } catch {
    return resolved;
  }
}

function esSubrutaOIgual(base, candidata) {
  const rel = path.relative(base, candidata);
  return rel === "" || (!rel.startsWith("..") && !path.isAbsolute(rel));
}

export function validarRutasNoSolapadas(dirA, dirB, etiquetaA, etiquetaB) {
  const realA = resolverRutaParaComparar(dirA);
  const realB = resolverRutaParaComparar(dirB);
  if (esSubrutaOIgual(realA, realB) || esSubrutaOIgual(realB, realA)) {
    throw new Error(
      `${etiquetaA} (${realA}) y ${etiquetaB} (${realB}) no pueden ser iguales ni contenerse mutuamente.`
    );
  }
}

export function renderRepoFile({ baseUrl, gpgEnabled }) {
  const cleanBaseUrl = normalizarBaseUrl(baseUrl);
  const gpgFlag = gpgEnabled ? "1" : "0";
  const lines = [
    "[lokus]",
    "name=Lokus - Gestor de Audiencias Judiciales",
    `baseurl=${cleanBaseUrl}/rpm`,
    "enabled=1",
    "type=rpm-md",
    "metadata_expire=1h",
    `repo_gpgcheck=${gpgFlag}`,
    `gpgcheck=${gpgFlag}`,
  ];
  if (gpgEnabled) {
    lines.push(`gpgkey=${cleanBaseUrl}/RPM-GPG-KEY-lokus`);
  }
  return `${lines.join("\n")}\n`;
}

export function renderIndexHtml({
  baseUrl,
  version,
  packageName,
  gpgEnabled,
  rpmFilenames,
}) {
  const cleanBaseUrl = normalizarBaseUrl(baseUrl);
  const safeBaseUrl = escaparHtml(cleanBaseUrl);
  const safeVersion = escaparHtml(String(version || "desconocida").trim());
  const safePackageName = escaparHtml(String(packageName || "lokus").trim() || "lokus");
  const listaRpms = Array.isArray(rpmFilenames)
    ? rpmFilenames
        .map((name) => `<li><code>${escaparHtml(name)}</code></li>`)
        .join("\n        ")
    : "";

  const estadoGpg = gpgEnabled
    ? `<p><strong>Firma GPG activa:</strong> tanto los paquetes como los metadatos están firmados. Llave pública: <a href="${safeBaseUrl}/RPM-GPG-KEY-lokus">RPM-GPG-KEY-lokus</a>.</p>`
    : `<p><strong>Distribución por HTTPS:</strong> este repositorio se sirve cifrado por HTTPS (sin llave GPG configurada por ahora).</p>`;

  const comandoInstalacion = `sudo curl -fsSL ${safeBaseUrl}/lokus.repo -o /etc/yum.repos.d/lokus.repo\nsudo dnf install -y ${safePackageName}`;

  return `<!doctype html>
<html lang="es">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>Lokus — Repositorio oficial RPM para Fedora</title>
    <style>
      :root {
        color-scheme: light dark;
        --bg: #0f172a;
        --card: #1e293b;
        --text: #e2e8f0;
        --muted: #94a3b8;
        --border: #334155;
        --accent: #38bdf8;
      }
      @media (prefers-color-scheme: light) {
        :root {
          --bg: #f8fafc;
          --card: #ffffff;
          --text: #0f172a;
          --muted: #475569;
          --border: #cbd5e1;
          --accent: #0284c7;
        }
      }
      body {
        margin: 0;
        padding: 2rem 1rem;
        font-family: system-ui, -apple-system, sans-serif;
        background: var(--bg);
        color: var(--text);
        line-height: 1.6;
      }
      main {
        max-width: 720px;
        margin: 0 auto;
        background: var(--card);
        border: 1px solid var(--border);
        border-radius: 12px;
        padding: 1.5rem 2rem;
      }
      h1 {
        margin-top: 0;
        font-size: 1.5rem;
      }
      pre {
        padding: 1rem;
        border-radius: 8px;
        border: 1px solid var(--border);
        overflow-x: auto;
        font-size: 0.92rem;
      }
      a {
        color: var(--accent);
      }
      .muted {
        color: var(--muted);
      }
    </style>
  </head>
  <body>
    <main>
      <h1>Lokus — Repositorio RPM para Fedora (GNOME y KDE)</h1>
      <p class="muted">Última versión publicada: <strong>v${safeVersion}</strong> · Paquete: <code>${safePackageName}</code></p>
      <p>Ejecuta estos dos comandos una sola vez en tu terminal de Fedora (válido para DNF4 y DNF5):</p>
      <pre><code>${comandoInstalacion}</code></pre>
      <p>Después de configurarlo una vez, <strong>GNOME Software</strong>, <strong>KDE Discover</strong> y <code>sudo dnf upgrade</code> descargarán e instalarán las actualizaciones futuras de Lokus automáticamente junto con el sistema.</p>
      ${estadoGpg}
      <h2>Paquetes disponibles</h2>
      <ul>
        ${listaRpms}
      </ul>
      <p>Archivo de configuración: <a href="${safeBaseUrl}/lokus.repo">lokus.repo</a> · Releases en GitHub: <a href="${RELEASES_URL}">${RELEASES_URL}</a></p>
    </main>
  </body>
</html>
`;
}

function buscarRpmsRecursivo(dirPath) {
  if (!fs.existsSync(dirPath)) {
    throw new Error(`El directorio de paquetes RPM no existe: ${dirPath}`);
  }
  const encontrados = [];
  const visitar = (actual) => {
    const entries = fs.readdirSync(actual, { withFileTypes: true });
    for (const entry of entries) {
      const fullPath = path.join(actual, entry.name);
      if (entry.isDirectory()) {
        visitar(fullPath);
      } else if (entry.isFile() && entry.name.toLowerCase().endsWith(".rpm")) {
        encontrados.push(fullPath);
      }
    }
  };
  visitar(dirPath);
  encontrados.sort((a, b) => a.localeCompare(b));
  return encontrados;
}

function leerVersionTauri(tauriConfPath = "src-tauri/tauri.conf.json") {
  const absPath = path.resolve(tauriConfPath);
  if (!fs.existsSync(absPath)) {
    return "0.0.0";
  }
  const contenido = JSON.parse(fs.readFileSync(absPath, "utf8"));
  return String(contenido.version || "0.0.0").trim().replace(/^v/i, "");
}

function detectarNombrePaqueteRpm(rpmPath) {
  try {
    const out = execFileSync("rpm", ["-qp", "--qf", "%{NAME}\n", rpmPath], {
      encoding: "utf8",
    }).trim();
    if (out) {
      return out.split(/\r?\n/)[0].trim();
    }
  } catch {
    // Fallback seguro si `rpm` no está disponible en un entorno de prueba local.
  }
  return "lokus";
}

function extraerFingerprintSecreto(gnupgHome) {
  const out = execFileSync("gpg", ["--batch", "--list-secret-keys", "--with-colons"], {
    encoding: "utf8",
    env: { ...process.env, GNUPGHOME: gnupgHome },
  });
  let sawSecretKey = false;
  for (const line of out.split(/\r?\n/)) {
    if (line.startsWith("sec:")) {
      sawSecretKey = true;
    } else if (sawSecretKey && line.startsWith("fpr:")) {
      const parts = line.split(":");
      if (parts[9]) {
        return parts[9].trim();
      }
    }
  }
  throw new Error("No se encontró ningún fingerprint válido tras importar LOKUS_RPM_GPG_PRIVATE_KEY.");
}

function prepararArchivoPassphrase(gnupgHome, passphrase) {
  if (!passphrase) return "";
  const passFile = path.join(gnupgHome, "passphrase.txt");
  fs.writeFileSync(passFile, passphrase, { mode: 0o600 });
  return passFile;
}

export function ordenarRpmsPreviosRecientes(rutasRpms, manifestRpms = []) {
  const ordenManifiesto = new Map();
  if (Array.isArray(manifestRpms)) {
    manifestRpms.forEach((nombre, idx) => {
      if (typeof nombre === "string" && nombre.trim()) {
        try {
          ordenManifiesto.set(normalizarNombreRpm(nombre), idx);
        } catch {}
      }
    });
  }

  const extraerSemverNombre = (nombre) => {
    const m = nombre.match(/(\d+\.\d+\.\d+)/);
    return m ? m[1] : "";
  };

  return [...rutasRpms].sort((a, b) => {
    const na = normalizarNombreRpm(path.basename(a));
    const nb = normalizarNombreRpm(path.basename(b));
    const ia = ordenManifiesto.has(na) ? ordenManifiesto.get(na) : Number.MAX_SAFE_INTEGER;
    const ib = ordenManifiesto.has(nb) ? ordenManifiesto.get(nb) : Number.MAX_SAFE_INTEGER;
    if (ia !== ib) return ia - ib;

    const va = extraerSemverNombre(na);
    const vb = extraerSemverNombre(nb);
    if (va && vb) {
      const cmp = compararSemver(vb, va);
      if (cmp !== null && cmp !== 0) return cmp;
    } else if (vb && !va) {
      return 1;
    } else if (va && !vb) {
      return -1;
    }

    return nb.localeCompare(na);
  });
}

export function buildFedoraRpmRepo({
  rpmDir,
  outputDir,
  baseUrl = DEFAULT_BASE_URL,
  version = "",
  existingRpmDir = "",
  existingVersion = "",
  existingManifestPath = "",
  skipIfOlder = false,
  maxPreservedRpms = 3,
}) {
  const cleanBaseUrl = normalizarBaseUrl(baseUrl);
  const absRpmDir = path.resolve(rpmDir);
  const absOutputDir = path.resolve(outputDir);
  const resolvedVersion = (version || leerVersionTauri()).trim().replace(/^v/i, "");

  validarRutasNoSolapadas(absRpmDir, absOutputDir, "--rpm-dir", "--output-dir");

  const absExistingDir = existingRpmDir ? path.resolve(existingRpmDir) : "";
  if (absExistingDir) {
    validarRutasNoSolapadas(absExistingDir, absOutputDir, "--existing-rpm-dir", "--output-dir");
    validarRutasNoSolapadas(absRpmDir, absExistingDir, "--rpm-dir", "--existing-rpm-dir");
  }

  if (skipIfOlder && existingVersion) {
    const cmp = compararSemver(existingVersion, resolvedVersion);
    if (cmp === null) {
      return {
        skipped: true,
        reason: `No se pudo comparar versiones de forma segura (v${resolvedVersion} frente a publicada v${existingVersion}).`,
        outputDir: absOutputDir,
        packageName: "lokus",
        version: resolvedVersion,
        gpgEnabled: false,
        rpmFilenames: [],
      };
    }
    if (cmp > 0) {
      return {
        skipped: true,
        reason: `La versión ya publicada (v${existingVersion}) es más reciente que v${resolvedVersion}.`,
        outputDir: absOutputDir,
        packageName: "lokus",
        version: resolvedVersion,
        gpgEnabled: false,
        rpmFilenames: [],
      };
    }
  }

  const sourceRpms = buscarRpmsRecursivo(absRpmDir);
  if (sourceRpms.length === 0) {
    throw new Error(`No se encontró ningún archivo .rpm dentro de: ${absRpmDir}`);
  }

  const rpmOutDir = path.join(absOutputDir, "rpm");
  fs.rmSync(absOutputDir, { recursive: true, force: true });
  fs.mkdirSync(rpmOutDir, { recursive: true });

  const newRpmFilenames = [];
  const seenNames = new Set();
  for (const src of sourceRpms) {
    const baseName = normalizarNombreRpm(path.basename(src));
    if (seenNames.has(baseName)) {
      throw new Error(`Se encontraron archivos .rpm duplicados con el mismo nombre: ${baseName}`);
    }
    seenNames.add(baseName);
    const dest = path.join(rpmOutDir, baseName);
    fs.copyFileSync(src, dest);
    newRpmFilenames.push(baseName);
  }

  const copiedNewRpms = newRpmFilenames.map((name) => path.join(rpmOutDir, name));
  const packageName = detectarNombrePaqueteRpm(copiedNewRpms[0]);

  let manifestRpms = [];
  if (existingManifestPath && fs.existsSync(path.resolve(existingManifestPath))) {
    try {
      const m = JSON.parse(fs.readFileSync(path.resolve(existingManifestPath), "utf8"));
      if (Array.isArray(m?.rpms)) {
        manifestRpms = m.rpms;
      }
    } catch {}
  }

  const preservedFilenames = [];
  if (absExistingDir && fs.existsSync(absExistingDir) && maxPreservedRpms > 0) {
    const prevRpms = ordenarRpmsPreviosRecientes(buscarRpmsRecursivo(absExistingDir), manifestRpms);
    for (const prevSrc of prevRpms) {
      if (preservedFilenames.length >= maxPreservedRpms) break;
      const baseName = normalizarNombreRpm(path.basename(prevSrc));
      if (seenNames.has(baseName)) continue;
      seenNames.add(baseName);
      fs.copyFileSync(prevSrc, path.join(rpmOutDir, baseName));
      preservedFilenames.push(baseName);
    }
  }

  const allRpmFilenames = [...newRpmFilenames, ...preservedFilenames];

  const privateKey = String(process.env.LOKUS_RPM_GPG_PRIVATE_KEY ?? "").trim();
  const passphrase = String(process.env.LOKUS_RPM_GPG_PASSPHRASE ?? "");
  let gpgEnabled = false;

  if (privateKey) {
    const gnupgHome = fs.mkdtempSync(path.join(os.tmpdir(), "lokus-gpg-"));
    fs.chmodSync(gnupgHome, 0o700);
    try {
      const gpgEnv = { ...process.env, GNUPGHOME: gnupgHome };
      execFileSync("gpg", ["--batch", "--import"], {
        input: privateKey,
        env: gpgEnv,
        stdio: ["pipe", "inherit", "inherit"],
      });

      const fpr = extraerFingerprintSecreto(gnupgHome);
      const passFile = prepararArchivoPassphrase(gnupgHome, passphrase);

      const publicKey = execFileSync("gpg", ["--batch", "--armor", "--export", fpr], {
        env: gpgEnv,
      });
      fs.writeFileSync(path.join(absOutputDir, "RPM-GPG-KEY-lokus"), publicKey);

      const signCmd = passFile
        ? `%{__gpg} gpg --batch --no-verbose --no-armor --pinentry-mode loopback --passphrase-file ${passFile} -u %{_gpg_name} -sbo %{__signature_filename} %{__plaintext_filename}`
        : `%{__gpg} gpg --batch --no-verbose --no-armor --pinentry-mode loopback -u %{_gpg_name} -sbo %{__signature_filename} %{__plaintext_filename}`;

      // Firmar únicamente los RPM nuevos; los previos conservados mantienen sus bytes originales intactos.
      for (const rpmPath of copiedNewRpms) {
        execFileSync(
          "rpm",
          [
            "--addsign",
            "--define",
            `_gpg_name ${fpr}`,
            "--define",
            `__gpg_sign_cmd ${signCmd}`,
            rpmPath,
          ],
          { env: gpgEnv, stdio: "inherit" }
        );
      }

      execFileSync("createrepo_c", ["--error-exit-val", rpmOutDir], { stdio: "inherit" });

      const repomdXml = path.join(rpmOutDir, "repodata", "repomd.xml");
      const repomdAsc = path.join(rpmOutDir, "repodata", "repomd.xml.asc");
      const detachArgs = [
        "--batch",
        "--yes",
        "--pinentry-mode",
        "loopback",
        ...(passFile ? ["--passphrase-file", passFile] : []),
        "-u",
        fpr,
        "--detach-sign",
        "--armor",
        "-o",
        repomdAsc,
        repomdXml,
      ];
      execFileSync("gpg", detachArgs, { env: gpgEnv, stdio: "inherit" });
      gpgEnabled = true;
    } finally {
      fs.rmSync(gnupgHome, { recursive: true, force: true });
    }
  } else {
    execFileSync("createrepo_c", ["--error-exit-val", rpmOutDir], { stdio: "inherit" });
  }

  fs.writeFileSync(
    path.join(absOutputDir, "lokus.repo"),
    renderRepoFile({ baseUrl: cleanBaseUrl, gpgEnabled }),
    "utf8"
  );
  fs.writeFileSync(
    path.join(absOutputDir, "index.html"),
    renderIndexHtml({
      baseUrl: cleanBaseUrl,
      version: resolvedVersion,
      packageName,
      gpgEnabled,
      rpmFilenames: allRpmFilenames,
    }),
    "utf8"
  );
  fs.writeFileSync(
    path.join(absOutputDir, "repo-manifest.json"),
    JSON.stringify(
      {
        version: resolvedVersion,
        packageName,
        rpms: allRpmFilenames,
        updatedAt: new Date().toISOString(),
      },
      null,
      2
    ),
    "utf8"
  );
  fs.writeFileSync(path.join(absOutputDir, ".nojekyll"), "", "utf8");

  const requiredFiles = [
    path.join(absOutputDir, "lokus.repo"),
    path.join(absOutputDir, "index.html"),
    path.join(absOutputDir, "repo-manifest.json"),
    path.join(rpmOutDir, "repodata", "repomd.xml"),
  ];
  if (gpgEnabled) {
    requiredFiles.push(
      path.join(absOutputDir, "RPM-GPG-KEY-lokus"),
      path.join(rpmOutDir, "repodata", "repomd.xml.asc")
    );
  }
  for (const filePath of requiredFiles) {
    if (!fs.existsSync(filePath)) {
      throw new Error(`Falta artefacto obligatorio en el repositorio RPM: ${filePath}`);
    }
  }

  return {
    skipped: false,
    outputDir: absOutputDir,
    packageName,
    version: resolvedVersion,
    gpgEnabled,
    rpmFilenames: allRpmFilenames,
  };
}

function runChecks() {
  // 1. Validación y normalización de baseUrl
  assert.equal(
    normalizarBaseUrl("https://trsitamskull.github.io/Lokus/"),
    "https://trsitamskull.github.io/Lokus"
  );
  assert.throws(() => normalizarBaseUrl(""), /vacía/);
  assert.throws(() => normalizarBaseUrl("http://example.com/Lokus"), /https:\/\//);
  assert.throws(() => normalizarBaseUrl("https://example.com/con espacio"), /espacios/);

  // 2. Generación de lokus.repo sin GPG y con GPG
  const repoSinGpg = renderRepoFile({
    baseUrl: "https://trsitamskull.github.io/Lokus/",
    gpgEnabled: false,
  });
  assert.match(repoSinGpg, /^\[lokus\]/m);
  assert.match(repoSinGpg, /^baseurl=https:\/\/trsitamskull\.github\.io\/Lokus\/rpm$/m);
  assert.match(repoSinGpg, /^repo_gpgcheck=0$/m);
  assert.match(repoSinGpg, /^gpgcheck=0$/m);
  assert.equal(repoSinGpg.includes("gpgkey="), false);

  const repoConGpg = renderRepoFile({
    baseUrl: "https://trsitamskull.github.io/Lokus",
    gpgEnabled: true,
  });
  assert.match(repoConGpg, /^repo_gpgcheck=1$/m);
  assert.match(repoConGpg, /^gpgcheck=1$/m);
  assert.match(
    repoConGpg,
    /^gpgkey=https:\/\/trsitamskull\.github\.io\/Lokus\/RPM-GPG-KEY-lokus$/m
  );

  // 3. Generación de index.html y protección contra inyección HTML
  const html = renderIndexHtml({
    baseUrl: "https://trsitamskull.github.io/Lokus",
    version: "6.1.0<script>alert(1)</script>",
    packageName: "lokus-audiencias",
    gpgEnabled: true,
    rpmFilenames: ["Lokus-6.1.0-1.x86_64.rpm"],
  });
  assert.equal(html.includes("<script>alert(1)</script>"), false);
  assert.ok(html.includes("&lt;script&gt;alert(1)&lt;/script&gt;"));
  assert.ok(html.includes("sudo curl -fsSL https://trsitamskull.github.io/Lokus/lokus.repo"));
  assert.ok(html.includes("sudo dnf install -y lokus-audiencias"));
  assert.ok(html.includes("GNOME Software"));
  assert.ok(html.includes("KDE Discover"));
  assert.ok(html.includes("RPM-GPG-KEY-lokus"));

  // 4. Error claro cuando el directorio no existe, no tiene .rpm, o las rutas se solapan
  const tmpEmpty = fs.mkdtempSync(path.join(os.tmpdir(), "lokus-rpm-check-"));
  try {
    assert.throws(
      () =>
        buildFedoraRpmRepo({
          rpmDir: path.join(tmpEmpty, "inexistente"),
          outputDir: path.join(tmpEmpty, "out"),
        }),
      /no existe/
    );
    const dirVacio = path.join(tmpEmpty, "vacio");
    fs.mkdirSync(dirVacio, { recursive: true });
    assert.throws(
      () =>
        buildFedoraRpmRepo({
          rpmDir: dirVacio,
          outputDir: path.join(tmpEmpty, "out"),
        }),
      /No se encontró ningún archivo \.rpm/
    );
    assert.throws(
      () => validarRutasNoSolapadas(tmpEmpty, tmpEmpty, "--rpm-dir", "--output-dir"),
      /no pueden ser iguales ni contenerse mutuamente/
    );
    assert.throws(
      () =>
        validarRutasNoSolapadas(
          path.join(tmpEmpty, "hija"),
          tmpEmpty,
          "--rpm-dir",
          "--output-dir"
        ),
      /no pueden ser iguales ni contenerse mutuamente/
    );
    assert.throws(
      () =>
        validarRutasNoSolapadas(
          tmpEmpty,
          path.join(tmpEmpty, "hija"),
          "--rpm-dir",
          "--output-dir"
        ),
      /no pueden ser iguales ni contenerse mutuamente/
    );
    assert.doesNotThrow(() =>
      validarRutasNoSolapadas(
        path.join(tmpEmpty, "in"),
        path.join(tmpEmpty, "out"),
        "--rpm-dir",
        "--output-dir"
      )
    );

    // 5. Normalización de extensión, semver y bloqueo de retroceso con --skip-if-older
    assert.equal(normalizarNombreRpm("Lokus-6.1.0-1.x86_64.RPM"), "Lokus-6.1.0-1.x86_64.rpm");
    assert.equal(compararSemver("v6.2.0", "6.1.0"), 1);
    assert.equal(compararSemver("6.10.0", "6.2.0"), 1);
    assert.equal(compararSemver("6.1.0", "6.1.0"), 0);
    assert.equal(compararSemver("6.0.9", "6.1.0"), -1);

    const outProtegido = path.join(tmpEmpty, "protegido");
    fs.mkdirSync(outProtegido, { recursive: true });
    fs.writeFileSync(path.join(outProtegido, "marcador.txt"), "intacto", "utf8");
    const skippedRes = buildFedoraRpmRepo({
      rpmDir: path.join(tmpEmpty, "in"),
      outputDir: outProtegido,
      version: "6.1.0",
      existingVersion: "6.2.0",
      skipIfOlder: true,
    });
    assert.equal(skippedRes.skipped, true);
    assert.equal(fs.readFileSync(path.join(outProtegido, "marcador.txt"), "utf8"), "intacto");

    const skippedPrerelease = buildFedoraRpmRepo({
      rpmDir: path.join(tmpEmpty, "in"),
      outputDir: outProtegido,
      version: "6.1.0-beta.1",
      existingVersion: "6.2.0",
      skipIfOlder: true,
    });
    assert.equal(skippedPrerelease.skipped, true);

    const ordenSinManifest = ordenarRpmsPreviosRecientes([
      "/tmp/Lokus-6.1.0-1.x86_64.rpm",
      "/tmp/Lokus-6.10.0-1.x86_64.rpm",
      "/tmp/Lokus-6.2.0-1.x86_64.rpm",
    ]);
    assert.deepEqual(ordenSinManifest, [
      "/tmp/Lokus-6.10.0-1.x86_64.rpm",
      "/tmp/Lokus-6.2.0-1.x86_64.rpm",
      "/tmp/Lokus-6.1.0-1.x86_64.rpm",
    ]);

    const ordenConManifest = ordenarRpmsPreviosRecientes(
      [
        "/tmp/Lokus-6.1.0-1.x86_64.rpm",
        "/tmp/Lokus-6.2.0-1.x86_64.rpm",
      ],
      ["Lokus-6.2.0-1.x86_64.rpm", "Lokus-6.1.0-1.x86_64.rpm"]
    );
    assert.deepEqual(ordenConManifest, [
      "/tmp/Lokus-6.2.0-1.x86_64.rpm",
      "/tmp/Lokus-6.1.0-1.x86_64.rpm",
    ]);
  } finally {
    fs.rmSync(tmpEmpty, { recursive: true, force: true });
  }

  console.log("OK: build-fedora-rpm-repo.mjs checks passed (5 grupos de aserciones).");
}

function parseArgs(argv) {
  const opts = {
    rpmDir: "",
    outputDir: "_site-rpm-repo",
    baseUrl: DEFAULT_BASE_URL,
    version: "",
    existingRpmDir: "",
    existingVersion: "",
    existingManifestPath: "",
    skipIfOlder: false,
    maxPreservedRpms: 3,
    check: false,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--check") {
      opts.check = true;
    } else if (arg === "--skip-if-older") {
      opts.skipIfOlder = true;
    } else if (arg === "--rpm-dir" && argv[i + 1]) {
      opts.rpmDir = argv[++i];
    } else if (arg === "--output-dir" && argv[i + 1]) {
      opts.outputDir = argv[++i];
    } else if (arg === "--base-url" && argv[i + 1]) {
      opts.baseUrl = argv[++i];
    } else if (arg === "--version" && argv[i + 1]) {
      opts.version = argv[++i];
    } else if (arg === "--existing-rpm-dir" && argv[i + 1]) {
      opts.existingRpmDir = argv[++i];
    } else if (arg === "--existing-version" && argv[i + 1]) {
      opts.existingVersion = argv[++i];
    } else if (arg === "--existing-manifest" && argv[i + 1]) {
      opts.existingManifestPath = argv[++i];
    } else if (arg === "--max-preserved-rpms" && argv[i + 1]) {
      const parsed = Number(argv[++i]);
      if (Number.isInteger(parsed) && parsed >= 0) {
        opts.maxPreservedRpms = parsed;
      }
    }
  }
  return opts;
}

const isMain =
  process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href;

if (isMain) {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.check) {
    runChecks();
  } else {
    if (!opts.rpmDir) {
      console.error("Uso: node scripts/build-fedora-rpm-repo.mjs --rpm-dir <dir> [--output-dir <dir>] [--base-url <url>] [--version <v>] [--existing-rpm-dir <dir>] [--existing-version <v>] [--skip-if-older]");
      process.exit(1);
    }
    const baseUrlEfectiva = opts.baseUrl.trim() || DEFAULT_BASE_URL;
    const result = buildFedoraRpmRepo({
      rpmDir: opts.rpmDir,
      outputDir: opts.outputDir,
      baseUrl: baseUrlEfectiva,
      version: opts.version,
      existingRpmDir: opts.existingRpmDir,
      existingVersion: opts.existingVersion,
      existingManifestPath: opts.existingManifestPath,
      skipIfOlder: opts.skipIfOlder,
      maxPreservedRpms: opts.maxPreservedRpms,
    });
    if (process.env.GITHUB_OUTPUT) {
      fs.appendFileSync(process.env.GITHUB_OUTPUT, `skipped=${result.skipped ? "true" : "false"}\n`);
    }
    if (result.skipped) {
      console.log(`Despliegue omitido: ${result.reason}`);
    } else {
      console.log(
        `Repositorio RPM Fedora generado en ${result.outputDir} (paquete=${result.packageName}, version=${result.version}, gpg=${result.gpgEnabled}, rpms=${result.rpmFilenames.join(", ")})`
      );
    }
  }
}
