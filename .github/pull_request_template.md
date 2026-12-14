## ¿Por qué?
<!-- Qué problema resuelve o qué mejora trae este cambio, en palabras sencillas -->

## ¿Qué cambia?
<!-- Lista breve de los cambios concretos. Aclara si toca o no la pantalla (UI) o la plantilla Excel -->
- **Impacto visible en la interfaz:** <!-- ninguno / describe brevemente qué cambia en pantalla -->

## Verificación ejecutada
<!-- Marca o indica solo lo que realmente corriste tras tu último cambio -->
- [ ] `npm run build` y `audit_ui.py` (`<= 18` excepciones base)
- [ ] `cargo test --manifest-path src-tauri/Cargo.toml --offline`
- [ ] `npm run test:ui` y/o `npm run demo:check`

## Lista de control
- [ ] Este Pull Request tiene un único propósito claro (y se dividió si superaba ~400 líneas / ~10 archivos de código).
- [ ] Se añadieron o actualizaron pruebas para el comportamiento nuevo.
- [ ] Se actualizó la memoria del proyecto (`docs/memory/`) si cambió arquitectura, UI o uso.
- [ ] Verificado que no entran claves API, datos reales ni cambios en `templates/plantilla_audiencias.xlsx`.
