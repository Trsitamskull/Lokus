<script>
  import {
    X,
    ArrowUpCircle,
    ArrowRight,
    Copy,
    Download,
    ExternalLink,
    RefreshCw,
  } from "@lucide/svelte";

  const RELEASES_FALLBACK_URL = "https://github.com/Trsitamskull/Lokus/releases/latest";
  const GITHUB_REPO_PREFIX = "https://github.com/Trsitamskull/Lokus/";
  const FEDORA_REPO_SETUP_CMD =
    "sudo curl -fsSL https://trsitamskull.github.io/Lokus/lokus.repo -o /etc/yum.repos.d/lokus.repo";

  let {
    infoActualizacion,
    abriendoTiendaLinux = false,
    descargandoActualizacion = false,
    mensajeEstadoActualizacion = "",
    onAbrirTiendaLinux = () => {},
    onAbrirDescarga = () => {},
    onInstalarAndroid = () => {},
    onCopiarComando = () => {},
    onCerrar = () => {},
  } = $props();

  function urlReleaseSegura(url) {
    const raw = String(url || "").trim();
    return raw.startsWith(GITHUB_REPO_PREFIX) ? raw : RELEASES_FALLBACK_URL;
  }

  let urlDescarga = $derived(urlReleaseSegura(infoActualizacion?.url_release));
  let esLinux = $derived(infoActualizacion?.plataforma === "linux");
  let esAndroid = $derived(infoActualizacion?.plataforma === "android");
  let repoFedoraActivo = $derived(
    esLinux && Boolean(infoActualizacion?.repo_fedora_configurado)
  );
  let puedeAbrirTiendaLinux = $derived(
    repoFedoraActivo && Boolean(infoActualizacion?.tiene_tienda_linux)
  );
  let comandoLinux = $derived(
    String(infoActualizacion?.comando_actualizacion_linux || "sudo dnf upgrade --refresh")
  );
  let puedeInstalarAndroidNativo = $derived(
    esAndroid &&
      Boolean(
        infoActualizacion?.apk_url &&
          infoActualizacion?.apk_nombre &&
          infoActualizacion?.apk_sha256
      ) &&
      typeof window !== "undefined" &&
      typeof window.LokusAndroid?.installUpdateApk === "function"
  );
</script>

<div class="modal-header">
  <h2 id="dialog-heading" class="modal-title modal-title-row">
    <ArrowUpCircle size={17} />
    <span>Nueva versión de Lokus disponible</span>
  </h2>
  <button
    type="button"
    class="mini-icon-btn"
    aria-label="Cerrar"
    onclick={onCerrar}
    disabled={descargandoActualizacion}
  >
    <X size={15} />
  </button>
</div>

<div class="modal-body scroller">
  <div class="update-version-strip">
    <span class="update-version-badge">
      Actual: <strong>v{infoActualizacion.version_actual}</strong>
    </span>
    <ArrowRight size={14} aria-hidden="true" />
    <span class="update-version-badge is-new">
      Disponible: <strong>v{infoActualizacion.version_disponible}</strong>
    </span>
  </div>

  {#if infoActualizacion.notas}
    <div class="field">
      <span class="field-label">Novedades de esta versión</span>
      <div class="update-notes-box">{infoActualizacion.notas}</div>
    </div>
  {/if}

  {#if repoFedoraActivo}
    <p class="update-hint">
      El repositorio oficial de Lokus está configurado en este equipo Fedora. Puedes actualizar desde GNOME Software / KDE Discover o ejecutando este comando:
    </p>
    <div class="update-cmd-row">
      <code class="update-cmd-code">{comandoLinux}</code>
      <button
        type="button"
        class="btn btn-subtle update-copy-btn"
        onclick={() => onCopiarComando(comandoLinux)}
        title="Copiar comando"
        aria-label="Copiar comando de actualización"
      >
        <Copy size={14} />
        <span>Copiar</span>
      </button>
    </div>
  {:else if esLinux}
    <p class="update-hint">
      Parece que esta copia en Linux se instaló manualmente. Descarga la nueva versión desde GitHub o activa una única vez el repositorio de Fedora para que el sistema actualice Lokus automáticamente:
    </p>
    <div class="update-cmd-row">
      <code class="update-cmd-code">{FEDORA_REPO_SETUP_CMD}</code>
      <button
        type="button"
        class="btn btn-subtle update-copy-btn"
        onclick={() => onCopiarComando(FEDORA_REPO_SETUP_CMD)}
        title="Copiar comando"
        aria-label="Copiar comando de configuración de repositorio"
      >
        <Copy size={14} />
        <span>Copiar</span>
      </button>
    </div>
  {:else if puedeInstalarAndroidNativo}
    <p class="update-hint">
      Lokus descargará el instalador oficial, comprobará su firma de seguridad (SHA-256) y abrirá la pantalla de actualización de Android automáticamente.
    </p>
    {#if mensajeEstadoActualizacion}
      <div class="update-status-note" role="status">{mensajeEstadoActualizacion}</div>
    {/if}
  {:else if esAndroid}
    <p class="update-hint">
      Ya está lista la nueva versión de Lokus para tu teléfono Android. Puedes abrir la página oficial de versiones para descargar el instalador.
    </p>
  {:else}
    <p class="update-hint">
      Ya está disponible una versión más reciente de Lokus en la página oficial de descargas.
    </p>
  {/if}
</div>

<div class="modal-footer">
  <button
    type="button"
    class="btn btn-subtle"
    onclick={onCerrar}
    disabled={descargandoActualizacion}
  >
    Más tarde
  </button>

  {#if puedeAbrirTiendaLinux}
    <button
      type="button"
      class="btn btn-subtle"
      onclick={() => onAbrirDescarga(urlDescarga)}
    >
      <ExternalLink size={14} />
      <span>Ver en GitHub</span>
    </button>
    <button
      type="button"
      class="btn btn-solid"
      onclick={onAbrirTiendaLinux}
      disabled={abriendoTiendaLinux}
    >
      <RefreshCw size={14} />
      <span>
        {abriendoTiendaLinux ? "Abriendo tienda..." : "Abrir actualizaciones del sistema"}
      </span>
    </button>
  {:else if puedeInstalarAndroidNativo}
    <button
      type="button"
      class="btn btn-subtle"
      onclick={() => onAbrirDescarga(urlDescarga)}
      disabled={descargandoActualizacion}
    >
      <ExternalLink size={14} />
      <span>Ver en GitHub</span>
    </button>
    <button
      type="button"
      class="btn btn-solid"
      onclick={onInstalarAndroid}
      disabled={descargandoActualizacion}
    >
      <Download size={14} />
      <span>
        {descargandoActualizacion ? "Descargando y verificando..." : "Descargar e instalar"}
      </span>
    </button>
  {:else}
    <button
      type="button"
      class="btn btn-solid"
      onclick={() => onAbrirDescarga(urlDescarga)}
    >
      <ExternalLink size={14} />
      <span>{esAndroid ? "Ver descarga en GitHub" : "Abrir página de descarga"}</span>
    </button>
  {/if}
</div>
