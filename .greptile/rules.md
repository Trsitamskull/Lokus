# Reglas de Lokus para Greptile

1. **Plantilla Excel oficial inmutable:** `templates/plantilla_audiencias.xlsx` nunca debe modificarse. Coordenadas fijas en `src-tauri/src/excel.rs` y `models.rs`: celda `B8` (`DEFENSOR PÚBLICO`), filas `11..=110` para registros (máximo 100), fila `111` para totales (`G111`, `I111..P111`, `Q111`), columnas `I..P` para motivos en orden exacto.
2. **Privacidad y secretos:** jamás incluir claves API reales (`sk-`, `AIza`), `config/settings.json`, tokens OAuth ni datos reales de usuarios en código, pruebas, memoria o logs.
3. **Seguridad en Rust (`src-tauri/src/`):** evitar `.unwrap()` en rutas de entrada de usuario, lectura de Excel, rutas de archivo (prevención de *path traversal*) o red; devolver `Result<T, String>` con errores claros en español.
4. **Motor IA y Masivo (`aprendizaje.rs`, `estadistica_ia.rs`, `masivo.rs`):** mantener aislamiento estricto por defensor, no inflar calibración ni aciertos al confirmar duplicados, y mantener la invariante `confianza_porcentaje == 100 <=> verificado_100 && banda_confianza == "verificado_100" && posible_duplicado.is_none()`.
5. **Frontend (`src/`):** Svelte 5 Runes solamente (sin `export let` ni `$:`), CSS Variables nativas en `src/app.css` (sin Tailwind ni emojis Unicode), accesibilidad y cero desbordamiento en Android `360x780`.
