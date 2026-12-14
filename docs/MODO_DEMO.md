# Modo Demo Offline y Capturas Automáticas (Lokus)

El **Modo Demo Offline** permite abrir cualquier vista, modal o bandeja de Lokus con datos **100 % sintéticos y en memoria**, sin tocar planillas reales (`archivos_creados/`), sin usar cuentas de Google Drive y sin consumir créditos de OpenAI o Gemini.

Además, el código del modo demo solo se carga cuando Vite se ejecuta en desarrollo (`import.meta.env.DEV`): **en las compilaciones de producción (`npm run build`) queda excluido por completo del paquete final.**

---

## 1. Comandos rápidos

| Comando | Qué hace |
| :--- | :--- |
| `npm run demo` | Arranca Lokus en modo demo interactivo (`http://localhost:5173/?demo=1`) con barra flotante para cambiar de escenario o tema. |
| `npm run demo -- --page masivo --theme light` | Abre un escenario y tema específico directamente. |
| `npm run demo:shot` | Genera capturas PNG automáticas en `/tmp/lokus_demo_shots` probando tema claro/oscuro y escritorio (`1280×800`) / móvil (`360×780`), fallando si detecta errores de consola o desbordamiento horizontal. |
| `npm run demo:shot -- --pages all` | Saca capturas de los 12 escenarios completos. |
| `npm run demo:check` | Valida que todos los escenarios, cálculos estadísticos y reglas de privacidad (sin claves ni correos reales) estén sanos. |

> Si usas `npm run demo:shot` en un entorno sin navegador instalado, instala primero Chromium con `npx playwright install chromium`.

---

## 2. Escenarios disponibles (`?demo=1&page=<id>`)

| ID (`--page`) | Qué muestra |
| :--- | :--- |
| `formulario` | Formulario principal con planillas sintéticas activas. |
| `onboarding` | Estado inicial sin planillas (guía de primer uso). |
| `formulario-ia` | Extracción simulada de IA + panel de aclaración de criterio. |
| `listado` | Tabla de audiencias poblada con estados `SI` y `NO`. |
| `masivo` | Bandeja `Por revisar` de Procesos Masivos con las 5 bandas de confianza. |
| `masivo-duplicados` | Pestaña `Duplicados` con comparación lado a lado dentro del lote. |
| `masivo-falta-info` | Pestaña `Falta información` con alerta de dato faltante (`hora`). |
| `masivo-editar` | Modal de edición masiva abierto sobre un caso pendiente. |
| `estadisticas` | Tablero global con métricas de efectividad, causales `I..P` y defensores. |
| `config-ia` | Modal de Configuración y Memoria de IA (diagnóstico, reglas y calibración). |
| `portabilidad` | Modal unificado de Exportar / Importar respaldos `.lokus`. |
| `atajos` | Diálogo de atajos de teclado (`F1`). |

---

## 3. Reglas de aislamiento y mantenimiento

1. **Solo datos ficticios:** en [`src/lib/demo/demoFixtures.js`](../src/lib/demo/demoFixtures.js) está prohibido incluir nombres de personas reales, radicados reales, claves API o correos personales.
2. **Actualización continua:** cada vez que cambie un componente Svelte o se agregue una pantalla/estado nuevo, actualizar los fixtures/escenarios en `src/lib/demo/` y verificar con `npm run demo:check` y `npm run test:ui`.
3. **Limpieza:** las capturas generadas por `demo:shot` deben guardarse fuera del repositorio (por defecto `/tmp/lokus_demo_shots`) y eliminarse antes de hacer commit.
