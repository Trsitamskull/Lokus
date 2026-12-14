#!/usr/bin/env node
/**
 * Configura de forma idempotente el proyecto Android generado por `tauri android init`
 * (`src-tauri/gen/android/`) para producción:
 * - MainActivity.kt: edge-to-edge con insets reales (barras del sistema + recorte + teclado IME),
 *   botón Atrás inteligente conectado a Svelte, soporte OAuth2 PKCE por deep link
 *   (`com.josebustamante.gestoraudiencias:/oauth2redirect` -> `window.__lokusOnGoogleAuthCallback`)
 *   y puente nativo `window.LokusAndroid` (Hoja de Compartir directa vía FileProvider sin duplicar
 *   en Descargas + respaldo MediaStore opcional + sincronización de tema + apertura de navegador OAuth).
 * - proguard-lokus.pro: preserva `@JavascriptInterface` bajo optimización R8 en builds release.
 * - AndroidManifest.xml: `windowSoftInputMode="adjustResize"`, `launchMode="singleTask"` e `<intent-filter>` OAuth.
 * - res/xml/file_paths.xml: rutas `cache-path` y `files-path` para FileProvider.
 * - app/build.gradle.kts: firma release automática desde variables de entorno cuando estén presentes.
 */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT_DIR = path.resolve(__dirname, "..");
const ANDROID_DIR = path.join(ROOT_DIR, "src-tauri", "gen", "android");
const APP_DIR = path.join(ANDROID_DIR, "app");

const PACKAGE_NAME = "com.josebustamante.gestoraudiencias";
const PACKAGE_REL_PATH = PACKAGE_NAME.replaceAll(".", path.sep);

const MAIN_ACTIVITY_PATH = path.join(
  APP_DIR,
  "src",
  "main",
  "java",
  PACKAGE_REL_PATH,
  "MainActivity.kt"
);
const MANIFEST_PATH = path.join(APP_DIR, "src", "main", "AndroidManifest.xml");
const FILE_PATHS_XML = path.join(APP_DIR, "src", "main", "res", "xml", "file_paths.xml");
const PROGUARD_LOKUS_PATH = path.join(APP_DIR, "proguard-lokus.pro");
const APP_GRADLE_PATH = path.join(APP_DIR, "build.gradle.kts");

const MAIN_ACTIVITY_KT = `package ${PACKAGE_NAME}

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.MediaStore
import android.provider.Settings
import android.util.Base64
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebSettings
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

class MainActivity : TauriActivity() {
  private var activeWebView: WebView? = null
  private var isLightTheme: Boolean = false
  private var isInBackground: Boolean = false
  private var pendingGoogleAuthPayload: String? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
      navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT)
    )
    super.onCreate(savedInstanceState)

    val rootContent = findViewById<View>(android.R.id.content)
    applySystemBarAppearance(isLightTheme)
    ViewCompat.setOnApplyWindowInsetsListener(rootContent) { view, insets ->
      val bars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or
          WindowInsetsCompat.Type.displayCutout() or
          WindowInsetsCompat.Type.ime()
      )
      view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      WindowInsetsCompat.CONSUMED
    }
    ViewCompat.requestApplyInsets(rootContent)

    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        val wv = activeWebView
        if (wv == null) {
          moveTaskToBack(true)
          return
        }
        wv.evaluateJavascript(
          "(function(){try{return typeof window.__lokusHandleAndroidBack==='function'?window.__lokusHandleAndroidBack():'exit';}catch(e){return 'exit';}})()"
        ) { raw ->
          if (raw != "\\"handled\\"") {
            runOnUiThread { moveTaskToBack(true) }
          }
        }
      }
    })

    handleOAuthRedirectIntent(intent)
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    handleOAuthRedirectIntent(intent)
  }

  @SuppressLint("JavascriptInterface")
  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    activeWebView = webView
    webView.settings.apply {
      allowFileAccess = false
      allowContentAccess = false
      mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
      setGeolocationEnabled(false)
    }
    webView.setBackgroundColor(themeBackgroundColor(isLightTheme))
    webView.addJavascriptInterface(LokusAndroidBridge(), "LokusAndroid")
    val pending = pendingGoogleAuthPayload
    if (pending != null) {
      webView.postDelayed({ dispatchGoogleAuthPayload(pending) }, 500L)
    }
  }

  private fun notifyJsLifecycle(fnName: String) {
    val wv = activeWebView ?: return
    runOnUiThread {
      if (isFinishing || isDestroyed) return@runOnUiThread
      wv.evaluateJavascript(
        "(function(){try{if(typeof window." + fnName + "==='function')window." + fnName + "();}catch(e){}})()",
        null
      )
    }
  }

  override fun onResume() {
    super.onResume()
    isInBackground = false
    notifyJsLifecycle("__lokusOnAppResume")
  }

  override fun onPause() {
    if (!isInBackground) {
      isInBackground = true
      notifyJsLifecycle("__lokusOnAppBackground")
    }
    super.onPause()
  }

  override fun onStop() {
    if (!isInBackground) {
      isInBackground = true
      notifyJsLifecycle("__lokusOnAppBackground")
    }
    super.onStop()
  }

  override fun onDestroy() {
    activeWebView = null
    super.onDestroy()
  }

  private fun handleOAuthRedirectIntent(incoming: Intent?) {
    val uri = incoming?.data ?: return
    if (uri.scheme != "${PACKAGE_NAME}") return
    val path = uri.path ?: ""
    val host = uri.host ?: ""
    if (path != "/oauth2redirect" && host != "oauth2redirect") return

    val payload = JSONObject().apply {
      put("code", uri.getQueryParameter("code") ?: "")
      put("state", uri.getQueryParameter("state") ?: "")
      put("error", uri.getQueryParameter("error") ?: "")
      put("errorDescription", uri.getQueryParameter("error_description") ?: "")
    }.toString()

    // Evitar reprocesar el mismo código tras recreaciones de Activity
    incoming.data = null
    pendingGoogleAuthPayload = payload
    dispatchGoogleAuthPayload(payload)
  }

  private fun dispatchGoogleAuthPayload(payloadJson: String) {
    val wv = activeWebView ?: return
    val quotedPayload = JSONObject.quote(payloadJson)
    val script = "(function(){try{if(typeof window.__lokusOnGoogleAuthCallback==='function'){window.__lokusOnGoogleAuthCallback(JSON.parse(" + quotedPayload + "));return 'delivered';}return 'pending';}catch(e){return 'error';}})()"
    runOnUiThread {
      if (isFinishing || isDestroyed) return@runOnUiThread
      wv.evaluateJavascript(script) { raw ->
        if (raw == "\\"delivered\\"") {
          pendingGoogleAuthPayload = null
        }
      }
    }
  }

  private fun themeBackgroundColor(isLight: Boolean): Int {
    return if (isLight) Color.parseColor("#EEF4FA") else Color.parseColor("#151B26")
  }

  private fun applySystemBarAppearance(isLight: Boolean) {
    isLightTheme = isLight
    val bgColor = themeBackgroundColor(isLight)
    findViewById<View>(android.R.id.content)?.setBackgroundColor(bgColor)
    window.decorView.setBackgroundColor(bgColor)
    activeWebView?.setBackgroundColor(bgColor)
    val controller = WindowCompat.getInsetsController(window, window.decorView)
    controller.isAppearanceLightStatusBars = isLight
    controller.isAppearanceLightNavigationBars = isLight
  }

  private fun sanitizeExportFileName(rawName: String?): String {
    val base = File(rawName ?: "").name
      .trim()
      .replace(Regex("[\\\\\\\\/:*?\\"<>|\\\\p{Cntrl}]"), "_")
      .trim('.')
    return if (base.isEmpty()) "archivo_lokus" else base
  }

  private fun saveBytesToDownloads(bytes: ByteArray, fileName: String, mimeType: String): String {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      val values = ContentValues().apply {
        put(MediaStore.Downloads.DISPLAY_NAME, fileName)
        put(MediaStore.Downloads.MIME_TYPE, mimeType)
        put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS + "/Lokus")
        put(MediaStore.Downloads.IS_PENDING, 1)
      }
      val resolver = contentResolver
      val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
        ?: throw IllegalStateException("No se pudo crear el archivo en Descargas/Lokus")
      try {
        resolver.openOutputStream(uri)?.use { out ->
          out.write(bytes)
          out.flush()
        } ?: throw IllegalStateException("No se pudo abrir el flujo de escritura en Descargas")
        values.clear()
        values.put(MediaStore.Downloads.IS_PENDING, 0)
        resolver.update(uri, values, null, null)
        var actualName = fileName
        try {
          resolver.query(uri, arrayOf(MediaStore.Downloads.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) {
              val queried = cursor.getString(0)?.trim()
              if (!queried.isNullOrEmpty()) actualName = queried
            }
          }
        } catch (_: Exception) {
        }
        return "Descargas/Lokus/$actualName"
      } catch (e: Exception) {
        try {
          resolver.delete(uri, null, null)
        } catch (_: Exception) {
        }
        throw e
      }
    }

    val baseDir = getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: filesDir
    val targetDir = File(baseDir, "Lokus").apply { mkdirs() }
    val targetFile = File(targetDir, fileName)
    FileOutputStream(targetFile).use { out ->
      out.write(bytes)
      out.flush()
    }
    return targetFile.absolutePath
  }

  private fun prepareShareFile(bytes: ByteArray, fileName: String): File {
    val exportsDir = File(cacheDir, "exports").apply { mkdirs() }
    val cutoff = System.currentTimeMillis() - 24L * 60L * 60L * 1000L
    exportsDir.listFiles()?.forEach { old ->
      if (old.isFile && old.lastModified() < cutoff) {
        try {
          old.delete()
        } catch (_: Exception) {
        }
      }
    }
    val shareFile = File(exportsDir, fileName)
    FileOutputStream(shareFile).use { out ->
      out.write(bytes)
      out.flush()
    }
    return shareFile
  }

  inner class LokusAndroidBridge {
    @JavascriptInterface
    fun isAvailable(): Boolean = true

    @JavascriptInterface
    fun moveToBackground() {
      runOnUiThread {
        if (!isFinishing && !isDestroyed) {
          moveTaskToBack(true)
        }
      }
    }

    @JavascriptInterface
    fun setTheme(isLight: Boolean) {
      runOnUiThread { applySystemBarAppearance(isLight) }
    }

    @JavascriptInterface
    fun openExternalAuthUrl(url: String): Boolean {
      if (isFinishing || isDestroyed) return false
      val cleanUrl = url.trim()
      if (!cleanUrl.startsWith("https://")) return false
      val opened = AtomicBoolean(false)
      val latch = CountDownLatch(1)
      runOnUiThread {
        try {
          val viewIntent = Intent(Intent.ACTION_VIEW, Uri.parse(cleanUrl)).apply {
            addCategory(Intent.CATEGORY_BROWSABLE)
          }
          startActivity(viewIntent)
          opened.set(true)
        } catch (_: Exception) {
        } finally {
          latch.countDown()
        }
      }
      return try {
        latch.await(2000, TimeUnit.MILLISECONDS) && opened.get()
      } catch (_: InterruptedException) {
        Thread.currentThread().interrupt()
        false
      }
    }

    @JavascriptInterface
    fun consumePendingGoogleAuthCallback(): String {
      val pending = pendingGoogleAuthPayload
      pendingGoogleAuthPayload = null
      return pending ?: ""
    }

    @JavascriptInterface
    fun copyText(text: String): Boolean {
      if (isFinishing || isDestroyed) return false
      val ok = AtomicBoolean(false)
      val latch = CountDownLatch(1)
      runOnUiThread {
        try {
          val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
          if (clipboard != null) {
            clipboard.setPrimaryClip(ClipData.newPlainText("Lokus", text))
            ok.set(true)
          }
        } catch (_: Exception) {
        } finally {
          latch.countDown()
        }
      }
      return try {
        latch.await(1500, TimeUnit.MILLISECONDS) && ok.get()
      } catch (_: InterruptedException) {
        Thread.currentThread().interrupt()
        false
      }
    }

    @JavascriptInterface
    fun shareFile(
      base64Data: String,
      fileName: String,
      mimeType: String
    ): String {
      val response = JSONObject()
      return try {
        val safeName = sanitizeExportFileName(fileName)
        val safeMime = mimeType.trim().ifEmpty { "application/octet-stream" }
        val bytes = Base64.decode(base64Data, Base64.DEFAULT)

        val shareFile = prepareShareFile(bytes, safeName)
        val contentUri = FileProvider.getUriForFile(
          this@MainActivity,
          "\${packageName}.fileprovider",
          shareFile
        )
        runOnUiThread {
          if (isFinishing || isDestroyed) return@runOnUiThread
          try {
            val sendIntent = Intent(Intent.ACTION_SEND).apply {
              type = safeMime
              putExtra(Intent.EXTRA_STREAM, contentUri)
              putExtra(Intent.EXTRA_SUBJECT, safeName)
              clipData = ClipData.newRawUri(safeName, contentUri)
              addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            val chooser = Intent.createChooser(sendIntent, "Compartir $safeName").apply {
              addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            startActivity(chooser)
          } catch (_: Exception) {
          }
        }

        response.put("ok", true)
        response.put("shared", true)
        response.toString()
      } catch (e: Exception) {
        response.put("ok", false)
        response.put("error", e.message ?: "Error al compartir archivo en Android")
        response.toString()
      }
    }

    @JavascriptInterface
    fun saveToDownloadsAndShare(
      base64Data: String,
      fileName: String,
      mimeType: String,
      openShare: Boolean
    ): String {
      if (openShare) {
        return shareFile(base64Data, fileName, mimeType)
      }
      val response = JSONObject()
      return try {
        val safeName = sanitizeExportFileName(fileName)
        val safeMime = mimeType.trim().ifEmpty { "application/octet-stream" }
        val bytes = Base64.decode(base64Data, Base64.DEFAULT)
        val savedLocation = saveBytesToDownloads(bytes, safeName, safeMime)

        response.put("ok", true)
        response.put("savedLocation", savedLocation)
        response.put("shared", false)
        response.toString()
      } catch (e: Exception) {
        response.put("ok", false)
        response.put("error", e.message ?: "Error al exportar archivo en Android")
        response.toString()
      }
    }

    @JavascriptInterface
    fun installUpdateApk(fileName: String): String {
      val response = JSONObject()
      return try {
        val cleanName = fileName.trim()
        val validName = cleanName.isNotEmpty() &&
          !cleanName.contains("..") &&
          cleanName.lowercase().endsWith(".apk") &&
          cleanName.all { it.isLetterOrDigit() || it == '.' || it == '_' || it == '-' }
        if (!validName) {
          response.put("ok", false)
          response.put("error", "Nombre de instalador APK inválido.")
          return response.toString()
        }

        val updatesDir = File(cacheDir, "updates").canonicalFile
        val apkFile = File(updatesDir, cleanName).canonicalFile
        val updatesPrefix = updatesDir.path + File.separator
        if (!apkFile.path.startsWith(updatesPrefix) || !apkFile.isFile || apkFile.length() <= 0L) {
          response.put("ok", false)
          response.put("error", "No se encontró el archivo descargado para instalar.")
          return response.toString()
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !packageManager.canRequestPackageInstalls()) {
          val openedSettings = AtomicBoolean(false)
          val latch = CountDownLatch(1)
          runOnUiThread {
            if (!isFinishing && !isDestroyed) {
              try {
                val permIntent = Intent(
                  Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                  Uri.parse("package:\$packageName")
                ).apply {
                  addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                }
                startActivity(permIntent)
                openedSettings.set(true)
              } catch (_: Exception) {
              }
            }
            latch.countDown()
          }
          try {
            latch.await(2000, TimeUnit.MILLISECONDS)
          } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
          }
          response.put("ok", false)
          response.put("needsPermission", true)
          response.put(
            "message",
            if (openedSettings.get()) {
              "Activa 'Permitir desde esta fuente' para Lokus y vuelve a pulsar Descargar e instalar."
            } else {
              "Habilita el permiso para instalar aplicaciones en Ajustes para Lokus y vuelve a intentarlo."
            }
          )
          return response.toString()
        }

        val contentUri = FileProvider.getUriForFile(
          this@MainActivity,
          "\${packageName}.fileprovider",
          apkFile
        )
        val launched = AtomicBoolean(false)
        val latch = CountDownLatch(1)
        val launchErr = arrayOfNulls<String>(1)
        runOnUiThread {
          if (!isFinishing && !isDestroyed) {
            try {
              val installIntent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(contentUri, "application/vnd.android.package-archive")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
              }
              startActivity(installIntent)
              launched.set(true)
            } catch (e: Exception) {
              launchErr[0] = e.message
            }
          }
          latch.countDown()
        }
        try {
          latch.await(2000, TimeUnit.MILLISECONDS)
        } catch (_: InterruptedException) {
          Thread.currentThread().interrupt()
        }

        if (launched.get()) {
          response.put("ok", true)
        } else {
          response.put("ok", false)
          response.put(
            "error",
            launchErr[0] ?: "No se pudo abrir el instalador del sistema en Android."
          )
        }
        response.toString()
      } catch (e: Exception) {
        response.put("ok", false)
        response.put("error", e.message ?: "Error al iniciar la instalación en Android")
        response.toString()
      }
    }
  }
}
`;

const PROGUARD_LOKUS = `# Preservar el puente JavaScript nativo de Lokus y anotaciones @JavascriptInterface bajo R8
-keepattributes RuntimeVisibleAnnotations,AnnotationDefault
-keepclassmembers class ${PACKAGE_NAME}.MainActivity$LokusAndroidBridge {
    @android.webkit.JavascriptInterface <methods>;
}
-keep class ${PACKAGE_NAME}.MainActivity$LokusAndroidBridge { *; }
`;

const FILE_PATHS_CONTENT = `<?xml version="1.0" encoding="utf-8"?>
<paths xmlns:android="http://schemas.android.com/apk/res/android">
  <external-path name="my_images" path="." />
  <cache-path name="my_cache_images" path="." />
  <cache-path name="shared_exports" path="exports/" />
  <cache-path name="lokus_updates" path="updates/" />
  <files-path name="app_files" path="." />
</paths>
`;

function ensureAndroidProjectExists() {
  if (!fs.existsSync(APP_GRADLE_PATH)) {
    throw new Error(
      `No se encontró ${APP_GRADLE_PATH}. Ejecuta primero \`npx tauri android init --ci\`.`
    );
  }
}

function readCompileSdk() {
  ensureAndroidProjectExists();
  const content = fs.readFileSync(APP_GRADLE_PATH, "utf8");
  const match = content.match(/compileSdk\s*=\s*(\d+)/);
  return match ? match[1] : "35";
}

function applyManifestPatch(rawXml) {
  let xml = rawXml;
  if (!xml.includes("android.permission.REQUEST_INSTALL_PACKAGES")) {
    if (!xml.includes("<application")) {
      throw new Error("No se encontró `<application` en AndroidManifest.xml");
    }
    xml = xml.replace(
      "<application",
      '<uses-permission android:name="android.permission.REQUEST_INSTALL_PACKAGES" />\n    <application'
    );
  }

  if (!xml.includes("android:windowSoftInputMode=")) {
    xml = xml.replace(
      /(<activity\b[^>]*android:name="\.MainActivity")/,
      '$1\n            android:windowSoftInputMode="adjustResize"'
    );
  } else {
    xml = xml.replace(
      /android:windowSoftInputMode="[^"]*"/,
      'android:windowSoftInputMode="adjustResize"'
    );
  }

  if (!xml.includes("android:launchMode=")) {
    xml = xml.replace(
      /(<activity\b[^>]*android:name="\.MainActivity")/,
      '$1\n            android:launchMode="singleTask"'
    );
  } else {
    xml = xml.replace(
      /android:launchMode="[^"]*"/,
      'android:launchMode="singleTask"'
    );
  }

  // Eliminar bloque OAuth previo si existiera para garantizar idempotencia
  xml = xml.replace(
    /[ \t]*<!-- LOKUS_GOOGLE_OAUTH_INTENT_START -->[\s\S]*?<!-- LOKUS_GOOGLE_OAUTH_INTENT_END -->\r?\n?/g,
    ""
  );

  const oauthIntentBlock =
    `            <!-- LOKUS_GOOGLE_OAUTH_INTENT_START -->\n` +
    `            <intent-filter>\n` +
    `                <action android:name="android.intent.action.VIEW" />\n` +
    `                <category android:name="android.intent.category.DEFAULT" />\n` +
    `                <category android:name="android.intent.category.BROWSABLE" />\n` +
    `                <data android:scheme="${PACKAGE_NAME}" />\n` +
    `            </intent-filter>\n` +
    `            <!-- LOKUS_GOOGLE_OAUTH_INTENT_END -->\n`;

  if (!xml.includes(`android:scheme="${PACKAGE_NAME}"`)) {
    if (!xml.includes("</activity>")) {
      throw new Error("No se encontró cierre `</activity>` en AndroidManifest.xml");
    }
    xml = xml.replace("</activity>", `${oauthIntentBlock}        </activity>`);
  }

  return xml;
}

function patchAndroidManifest() {
  if (!fs.existsSync(MANIFEST_PATH)) {
    throw new Error(`No se encontró ${MANIFEST_PATH}`);
  }
  const xml = applyManifestPatch(fs.readFileSync(MANIFEST_PATH, "utf8"));
  fs.writeFileSync(MANIFEST_PATH, xml, "utf8");
}

function applyBuildGradleSigningPatch(rawGradle) {
  let gradle = rawGradle;

  // Eliminar bloques previos si existieran para garantizar idempotencia
  gradle = gradle.replace(
    /[ \t]*\/\/ LOKUS_SIGNING_CONFIG_START[\s\S]*?\/\/ LOKUS_SIGNING_CONFIG_END\r?\n?/g,
    ""
  );
  gradle = gradle.replace(
    /\r?\n[ \t]*\/\/ LOKUS_SIGNING_ASSIGN_START[\s\S]*?\/\/ LOKUS_SIGNING_ASSIGN_END/g,
    ""
  );

  const signingConfigBlock =
    `    // LOKUS_SIGNING_CONFIG_START\n` +
    `    val lokusKeystorePath = System.getenv("LOKUS_ANDROID_KEYSTORE_PATH")?.takeIf { it.isNotBlank() }\n` +
    `    val lokusKeystoreFile = lokusKeystorePath?.let { file(it) }?.takeIf { it.exists() }\n` +
    `    if (lokusKeystoreFile != null) {\n` +
    `        signingConfigs {\n` +
    `            create("release") {\n` +
    `                storeFile = lokusKeystoreFile\n` +
    `                storePassword = System.getenv("LOKUS_ANDROID_KEYSTORE_PASSWORD") ?: ""\n` +
    `                keyAlias = System.getenv("LOKUS_ANDROID_KEY_ALIAS") ?: ""\n` +
    `                keyPassword = System.getenv("LOKUS_ANDROID_KEY_PASSWORD") ?: ""\n` +
    `            }\n` +
    `        }\n` +
    `    }\n` +
    `    // LOKUS_SIGNING_CONFIG_END\n`;

  if (!gradle.includes("    buildTypes {")) {
    throw new Error("No se encontró el bloque `buildTypes {` en app/build.gradle.kts");
  }
  gradle = gradle.replace("    buildTypes {", `${signingConfigBlock}    buildTypes {`);

  const signingAssignBlock =
    `\n            // LOKUS_SIGNING_ASSIGN_START\n` +
    `            if (lokusKeystoreFile != null) {\n` +
    `                signingConfig = signingConfigs.getByName("release")\n` +
    `            }\n` +
    `            // LOKUS_SIGNING_ASSIGN_END`;

  if (!gradle.includes('        getByName("release") {')) {
    throw new Error('No se encontró `getByName("release") {` en app/build.gradle.kts');
  }
  gradle = gradle.replace(
    '        getByName("release") {',
    `        getByName("release") {${signingAssignBlock}`
  );

  return gradle;
}

function patchBuildGradleSigning() {
  const gradle = applyBuildGradleSigningPatch(fs.readFileSync(APP_GRADLE_PATH, "utf8"));
  fs.writeFileSync(APP_GRADLE_PATH, gradle, "utf8");
}

function checkAndroidConfig() {
  const errors = [];
  const assertContains = (haystack, needle, label) => {
    if (!haystack.includes(needle)) {
      errors.push(`Falta ${label}: ${needle}`);
    }
  };

  // 1. Verificar plantilla MainActivity.kt (seguridad WebView, ciclo de vida e insets)
  assertContains(MAIN_ACTIVITY_KT, "import android.webkit.WebSettings", "import WebSettings");
  assertContains(MAIN_ACTIVITY_KT, "allowFileAccess = false", "WebView allowFileAccess");
  assertContains(MAIN_ACTIVITY_KT, "allowContentAccess = false", "WebView allowContentAccess");
  assertContains(
    MAIN_ACTIVITY_KT,
    "mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW",
    "WebView mixedContentMode"
  );
  assertContains(MAIN_ACTIVITY_KT, "setGeolocationEnabled(false)", "WebView geolocation disabled");
  assertContains(MAIN_ACTIVITY_KT, "private var isInBackground: Boolean = false", "bandera isInBackground");
  assertContains(MAIN_ACTIVITY_KT, "isInBackground = false", "reinicio isInBackground en onResume");
  assertContains(MAIN_ACTIVITY_KT, "if (!isInBackground)", "guarda anti-duplicado de background");
  assertContains(MAIN_ACTIVITY_KT, "WindowInsetsCompat.Type.ime()", "soporte IME en insets");
  assertContains(MAIN_ACTIVITY_KT, "WindowInsetsCompat.CONSUMED", "consumo limpio de insets");
  assertContains(MAIN_ACTIVITY_KT, "import android.provider.Settings", "import Settings");
  assertContains(MAIN_ACTIVITY_KT, "LokusAndroidBridge", "puente JS nativo");
  assertContains(MAIN_ACTIVITY_KT, "fun installUpdateApk", "instalador APK nativo");
  assertContains(
    MAIN_ACTIVITY_KT,
    "ACTION_MANAGE_UNKNOWN_APP_SOURCES",
    "ajuste orígenes desconocidos Android"
  );
  assertContains(PROGUARD_LOKUS, "LokusAndroidBridge", "regla ProGuard");
  assertContains(FILE_PATHS_CONTENT, 'path="exports/"', "ruta FileProvider exports");
  assertContains(FILE_PATHS_CONTENT, 'path="updates/"', "ruta FileProvider updates");

  // 2. Verificar idempotencia de parches sobre AndroidManifest.xml y build.gradle.kts
  const sampleManifest = `<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <application>
        <activity
            android:name=".MainActivity"
            android:exported="true">
        </activity>
    </application>
</manifest>
`;
  const manifestOnce = applyManifestPatch(sampleManifest);
  const manifestTwice = applyManifestPatch(manifestOnce);
  if (manifestOnce !== manifestTwice) {
    errors.push("applyManifestPatch no es idempotente.");
  }
  assertContains(manifestTwice, 'android:windowSoftInputMode="adjustResize"', "windowSoftInputMode");
  assertContains(manifestTwice, 'android:launchMode="singleTask"', "launchMode");
  assertContains(manifestTwice, `android:scheme="${PACKAGE_NAME}"`, "esquema OAuth Android");
  assertContains(
    manifestTwice,
    'android:name="android.permission.REQUEST_INSTALL_PACKAGES"',
    "permiso REQUEST_INSTALL_PACKAGES"
  );

  const sampleGradle = `android {
    compileSdk = 35
    buildTypes {
        getByName("release") {
            isMinifyEnabled = true
        }
    }
}
`;
  const gradleOnce = applyBuildGradleSigningPatch(sampleGradle);
  const gradleTwice = applyBuildGradleSigningPatch(gradleOnce);
  if (gradleOnce !== gradleTwice) {
    errors.push("applyBuildGradleSigningPatch no es idempotente.");
  }
  assertContains(gradleTwice, "LOKUS_SIGNING_CONFIG_START", "bloque signingConfig");
  assertContains(gradleTwice, "LOKUS_SIGNING_ASSIGN_START", "asignación signingConfig release");

  // 3. Si src-tauri/gen/android existe localmente, validar idempotencia sin modificar archivos
  const hasLocalAndroid = fs.existsSync(APP_GRADLE_PATH) && fs.existsSync(MANIFEST_PATH);
  if (hasLocalAndroid) {
    const localManifestOnce = applyManifestPatch(fs.readFileSync(MANIFEST_PATH, "utf8"));
    const localManifestTwice = applyManifestPatch(localManifestOnce);
    if (localManifestOnce !== localManifestTwice) {
      errors.push("El AndroidManifest.xml local falla idempotencia al re-parchear.");
    }
    const localGradleOnce = applyBuildGradleSigningPatch(fs.readFileSync(APP_GRADLE_PATH, "utf8"));
    const localGradleTwice = applyBuildGradleSigningPatch(localGradleOnce);
    if (localGradleOnce !== localGradleTwice) {
      errors.push("El app/build.gradle.kts local falla idempotencia al re-parchear.");
    }
  }

  if (errors.length > 0) {
    for (const err of errors) {
      console.error(`[configure-android --check] ERROR: ${err}`);
    }
    process.exit(1);
  }

  const localNote = hasLocalAndroid
    ? "proyecto local gen/android presente e idempotente"
    : "sin gen/android local (plantillas y parches validados)";
  console.log(`[configure-android --check] OK (${localNote}).`);
}

function configureAndroid() {
  ensureAndroidProjectExists();

  fs.mkdirSync(path.dirname(MAIN_ACTIVITY_PATH), { recursive: true });
  fs.writeFileSync(MAIN_ACTIVITY_PATH, MAIN_ACTIVITY_KT, "utf8");

  fs.mkdirSync(path.dirname(FILE_PATHS_XML), { recursive: true });
  fs.writeFileSync(FILE_PATHS_XML, FILE_PATHS_CONTENT, "utf8");

  fs.writeFileSync(PROGUARD_LOKUS_PATH, PROGUARD_LOKUS, "utf8");

  patchAndroidManifest();
  patchBuildGradleSigning();

  const compileSdk = readCompileSdk();
  console.log(
    `[configure-android] Proyecto Android configurado correctamente (compileSdk=${compileSdk}).`
  );
}

const args = process.argv.slice(2);
if (args.includes("--check")) {
  checkAndroidConfig();
} else if (args.includes("--print-compile-sdk")) {
  process.stdout.write(readCompileSdk());
} else {
  configureAndroid();
}
