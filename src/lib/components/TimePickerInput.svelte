<script>
  import { untrack } from "svelte";
  import {
    HORAS_RAPIDAS,
    convertir24a12,
    convertir12a24,
    validarHora12Partes,
  } from "../constants.js";

  let {
    idHora = "hora",
    idMinuto = "minuto",
    errorId = "hora-error-msg",
    label = "Hora",
    hint = "12h · Opcional",
    hora = $bindable(""),
    minuto = $bindable(""),
    touched = $bindable(false),
    intentoEnviar = false,
    resetTick = 0,
    showPresets = true,
  } = $props();

  let hora12 = $state("");
  let periodo = $state("AM");
  let ultimoHora24Sync = "";
  let ultimoResetTick = untrack(() => resetTick);

  let horaInputEl = $state(null);
  let minutoInputEl = $state(null);
  let amBtnEl = $state(null);
  let pmBtnEl = $state(null);

  function aplicarEstadoDesdeHoraProp(propHora) {
    const limpio = String(propHora || "").trim();
    ultimoHora24Sync = propHora;
    if (!limpio) {
      hora12 = "";
      periodo = "AM";
      return;
    }
    const conv = convertir24a12(limpio);
    if (conv) {
      hora12 = conv.hora12;
      periodo = conv.periodo;
    }
  }

  $effect(() => {
    if (resetTick !== ultimoResetTick) {
      ultimoResetTick = resetTick;
      aplicarEstadoDesdeHoraProp(hora);
      touched = false;
    }
  });

  $effect(() => {
    const propHora = hora;
    if (propHora === ultimoHora24Sync) return;
    aplicarEstadoDesdeHoraProp(propHora);
  });

  let errorHora = $derived.by(() =>
    touched || intentoEnviar ? validarHora12Partes(hora12, minuto) : ""
  );

  export function obtenerError(marcarTouched = false) {
    if (marcarTouched) touched = true;
    return validarHora12Partes(hora12, minuto);
  }

  export function focusHora() {
    horaInputEl?.focus();
  }

  function sincronizarHora24Desde12(h12Str = hora12, per = periodo) {
    const h24 = convertir12a24(h12Str, per);
    ultimoHora24Sync = h24;
    hora = h24;
  }

  function normalizarHoraEnRango(valorStr) {
    const limpio = String(valorStr || "").replace(/\D/g, "").slice(0, 2);
    if (!limpio) return "";
    const num = Number(limpio);
    if (limpio.length === 2) {
      if (num <= 0) return "01";
      if (num > 12) return "12";
    }
    return limpio;
  }

  function normalizarMinutoEnRango(valorStr) {
    const limpio = String(valorStr || "").replace(/\D/g, "").slice(0, 2);
    if (!limpio) return "";
    const num = Number(limpio);
    if (limpio.length === 2 && num > 59) return "59";
    return limpio;
  }

  function manejarHoraInput(e) {
    const finalVal = normalizarHoraEnRango(e.currentTarget.value);
    e.currentTarget.value = finalVal;
    hora12 = finalVal;
    sincronizarHora24Desde12(finalVal, periodo);
    if (
      finalVal.length === 2 &&
      Number(finalVal) >= 1 &&
      Number(finalVal) <= 12 &&
      (e.inputType || "").startsWith("insert")
    ) {
      minutoInputEl?.focus();
      minutoInputEl?.select();
    }
  }

  function manejarMinutoInput(e) {
    const finalVal = normalizarMinutoEnRango(e.currentTarget.value);
    e.currentTarget.value = finalVal;
    minuto = finalVal;
  }

  function manejarTeclaHora(e) {
    const el = e.currentTarget;
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      const actual = Number(hora12);
      let siguiente;
      if (!hora12.trim() || Number.isNaN(actual) || actual < 1 || actual > 12) {
        siguiente = e.key === "ArrowUp" ? 12 : 1;
      } else if (e.key === "ArrowUp") {
        siguiente = actual >= 12 ? 1 : actual + 1;
      } else {
        siguiente = actual <= 1 ? 12 : actual - 1;
      }
      hora12 = String(siguiente).padStart(2, "0");
      sincronizarHora24Desde12(hora12, periodo);
      touched = true;
      return;
    }
    if (
      e.key === "ArrowRight" &&
      el.selectionStart === el.selectionEnd &&
      el.selectionStart === el.value.length
    ) {
      e.preventDefault();
      minutoInputEl?.focus();
      minutoInputEl?.setSelectionRange(0, 0);
    }
  }

  function manejarTeclaMinuto(e) {
    const el = e.currentTarget;
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      const actual = Number(minuto);
      let siguiente;
      if (!minuto.trim() || Number.isNaN(actual) || actual < 0 || actual > 59) {
        siguiente = e.key === "ArrowUp" ? 0 : 59;
      } else if (e.key === "ArrowUp") {
        siguiente = actual >= 59 ? 0 : actual + 1;
      } else {
        siguiente = actual <= 0 ? 59 : actual - 1;
      }
      minuto = String(siguiente).padStart(2, "0");
      touched = true;
      return;
    }
    if (
      e.key === "ArrowLeft" &&
      el.selectionStart === el.selectionEnd &&
      el.selectionStart === 0
    ) {
      e.preventDefault();
      horaInputEl?.focus();
      const len = horaInputEl?.value.length || 0;
      horaInputEl?.setSelectionRange(len, len);
    } else if (
      e.key === "ArrowRight" &&
      el.selectionStart === el.selectionEnd &&
      el.selectionStart === el.value.length
    ) {
      e.preventDefault();
      (periodo === "PM" ? pmBtnEl : amBtnEl)?.focus();
    } else if (e.key === "Backspace" && el.value === "") {
      e.preventDefault();
      horaInputEl?.focus();
      const len = horaInputEl?.value.length || 0;
      horaInputEl?.setSelectionRange(len, len);
    }
  }

  function manejarTeclaMeridiem(e, actual) {
    if (e.key === "ArrowLeft") {
      e.preventDefault();
      if (actual === "PM") {
        amBtnEl?.focus();
      } else {
        minutoInputEl?.focus();
        const len = minutoInputEl?.value.length || 0;
        minutoInputEl?.setSelectionRange(len, len);
      }
    } else if (e.key === "ArrowRight" && actual === "AM") {
      e.preventDefault();
      pmBtnEl?.focus();
    }
  }

  function seleccionarPeriodo(nuevoPeriodo) {
    periodo = nuevoPeriodo;
    sincronizarHora24Desde12(hora12, nuevoPeriodo);
    if (hora12.trim() || minuto.trim()) touched = true;
  }

  function aplicarHoraRapida(preset) {
    hora12 = preset.h12;
    minuto = preset.m;
    periodo = preset.periodo;
    ultimoHora24Sync = preset.h24;
    hora = preset.h24;
    touched = true;
  }

  function manejarBlurCajaHora(e) {
    if (e.currentTarget.contains(e.relatedTarget)) return;
    if (hora12.trim() !== "") {
      const hNum = Math.min(12, Math.max(1, Number(hora12.trim()) || 1));
      hora12 = String(hNum).padStart(2, "0");
    }
    sincronizarHora24Desde12(hora12, periodo);
    if (minuto.trim() !== "") {
      const mNum = Math.min(59, Math.max(0, Number(minuto.trim()) || 0));
      minuto = String(mNum).padStart(2, "0");
    }
    touched = true;
  }
</script>

<div class="field-group time-field-group">
  <div class="field-header">
    <label class="field-label" for={idHora}>{label}</label>
    <span class="shortcut-hint">{hint}</span>
  </div>
  <div class="time-inline-box {errorHora ? 'is-invalid' : ''}" onfocusout={manejarBlurCajaHora}>
    <input
      id={idHora}
      type="text"
      inputmode="numeric"
      maxlength="2"
      class="time-part-input"
      bind:this={horaInputEl}
      value={hora12}
      oninput={manejarHoraInput}
      onkeydown={manejarTeclaHora}
      onclick={(e) => e.currentTarget.select()}
      aria-invalid={errorHora ? "true" : "false"}
      aria-describedby={errorHora ? errorId : undefined}
      placeholder="HH"
      aria-label="Hora (01 a 12)"
    />
    <span class="time-sep">:</span>
    <input
      id={idMinuto}
      type="text"
      inputmode="numeric"
      maxlength="2"
      class="time-part-input"
      bind:this={minutoInputEl}
      value={minuto}
      oninput={manejarMinutoInput}
      onkeydown={manejarTeclaMinuto}
      onclick={(e) => e.currentTarget.select()}
      aria-invalid={errorHora ? "true" : "false"}
      aria-describedby={errorHora ? errorId : undefined}
      placeholder="MM"
      aria-label="Minutos (00 a 59)"
    />
    <div class="time-meridiem-group" role="group" aria-label="Período AM o PM">
      <button
        type="button"
        bind:this={amBtnEl}
        class="time-meridiem-btn {periodo === 'AM' ? 'is-active' : ''}"
        aria-pressed={periodo === "AM"}
        onclick={() => seleccionarPeriodo("AM")}
        onkeydown={(e) => manejarTeclaMeridiem(e, "AM")}
      >
        AM
      </button>
      <button
        type="button"
        bind:this={pmBtnEl}
        class="time-meridiem-btn {periodo === 'PM' ? 'is-active' : ''}"
        aria-pressed={periodo === "PM"}
        onclick={() => seleccionarPeriodo("PM")}
        onkeydown={(e) => manejarTeclaMeridiem(e, "PM")}
      >
        PM
      </button>
    </div>
  </div>
  {#if showPresets}
    <div class="time-presets" role="group" aria-label="Accesos rápidos de hora">
      {#each HORAS_RAPIDAS as preset}
        <button
          type="button"
          class="preset-btn {hora === preset.h24 && minuto === preset.m ? 'active' : ''}"
          aria-pressed={hora === preset.h24 && minuto === preset.m}
          onclick={() => aplicarHoraRapida(preset)}
        >
          {preset.label}
        </button>
      {/each}
    </div>
  {/if}
  {#if errorHora}
    <span id={errorId} class="field-error-msg">{errorHora}</span>
  {/if}
</div>
