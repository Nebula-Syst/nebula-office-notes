# Notes sin navegador (en pruebas)

La misma Notes hecha entera en Rust, sin navegador dentro: abre los mismos cuadernos y conserva lo que
todavía no entiende. La app publicada sigue siendo la de [`src-tauri`](../src-tauri).

- `core`: cuadernos en disco, texto con formato, búsqueda e iconos. Lo usan las dos apps.
- `desktop`: la app de escritorio, con [GPUI](https://www.gpui.rs).
- `mobile`: la app de teléfono, con [Slint](https://slint.dev). En el ordenador se abre en una ventana.
- `tools/icons.mjs`: copia los iconos de la app web a `core`.

```sh
cd native
cargo test --release
cargo run --release -p nebula-notes-desktop -- <carpeta de notas>
cargo run --release -p nebula-notes-mobile -- <carpeta de notas>
```

`NOTES_AT=x,y` elige dónde se abre la ventana. Pruébala con una copia de tus notas.

## Lo que falta

Estos botones salen apagados: editar tablas, dibujar, insertar imágenes y archivos, ecuaciones, grabar,
dictar, enlaces, copiar formato, subíndice y superíndice, buscar etiquetas, notas borradas, versiones,
zoom, importar y exportar. Tampoco hay aún borrar o mover páginas, abrir secciones con contraseña,
instalador ni actualizaciones. El tamaño de letra se aplica a párrafos enteros.
