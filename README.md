<img src="icon-128.png" alt="" width="72" height="72">

# Nebula Office Notes

Cuaderno digital libre de Nebula Systems, la primera app de **Nebula Office**: cuadernos, secciones y
páginas en las que se escribe en cualquier punto, con etiquetas, dibujo a mano, tablas, imágenes,
ecuaciones, grabaciones y búsqueda.

- **Local.** No hay cuenta ni servidor. En el escritorio las notas son archivos en tu equipo; en la web
  se guardan en el navegador (IndexedDB).
- **Escritorio, móvil y web con el mismo código.** La interfaz es JavaScript sin framework; las apps son Rust
  con [Tauri 2](https://tauri.app).
- **Sin analítica.**

La interfaz está en inglés por ahora.

## Desarrollo

Necesitas Node.js 22.18 o posterior. Para el escritorio, además, Rust y los
[requisitos de Tauri](https://tauri.app/start/prerequisites/).

```sh
npm ci
npm run dev           # web, en http://localhost:5231
npm run tauri dev     # escritorio
npm run tauri build   # instalador
```

Para Android hacen falta también el SDK, el NDK y Java 17, con `ANDROID_HOME`, `NDK_HOME` y `JAVA_HOME`:

```sh
npx tauri android init            # crea src-tauri/gen/android, que no se sube
node scripts/mobile.mjs android   # le añade lo propio de Notes y sus iconos
npx tauri android build --debug --apk
```

Pruebas:

```sh
npm test
npm run build
cargo test --workspace
```

En [`native`](native) hay una versión en pruebas sin navegador dentro, mucho más ligera.

## Publicar una versión

GitHub compila y publica los instaladores de Windows, macOS y Linux y las apps móviles al subir un tag. La versión se sube antes
en `package.json` y en `Cargo.toml`; si el tag no coincide, la publicación se detiene.

```sh
npm version 0.2.0 --no-git-tag-version   # y la misma en [workspace.package] de Cargo.toml
cargo check                              # actualiza Cargo.lock
git commit -am "chore: release 0.2.0" && git push
git tag v0.2.0 && git push origin v0.2.0
```

Para compilar sin publicar: **Actions → Release → Run workflow**. Los instaladores no llevan todavía firma de
pago, así que Windows y macOS avisan al abrirlos la primera vez.

### Actualizaciones automáticas

La app de escritorio busca versiones nuevas al abrirse y cada 6 horas, las descarga y las instala al cerrarse.
Lee `latest.json` de la última release, que genera `scripts/update-manifest.mjs`. El paquete `.deb` no se
actualiza solo; el AppImage sí.

Cada actualización va firmada. La clave privada está en el secreto `TAURI_SIGNING_PRIVATE_KEY` del repositorio y
la pública en `src-tauri/tauri.conf.json`. **Si se pierde la privada, las apps instaladas no podrán volver a
actualizarse**: guarda una copia fuera de GitHub. Las versiones con guion, como `v0.3.0-beta.1`, no llegan a
los usuarios.

### Móvil

GitHub compila las apps móviles en cada cambio (`mobile.yml`) y las deja en los artefactos de **Actions**.

- **Android:** `nebula-office-notes-android.apk`, para móviles de 64 bits. Va firmada con la clave de toda la
  suite, en los secretos `ANDROID_KEYSTORE_BASE64` y `ANDROID_KEYSTORE_PASSWORD`. Sin ellos, el APK lleva una
  firma de prueba y un tag no publica nada. No se actualiza sola: la versión nueva se instala encima.
- **iOS:** solo para el simulador. En un iPhone hace falta una cuenta de desarrollador de Apple.

## Estructura

| Ruta | Contenido |
|---|---|
| `src/` | La interfaz y el modelo de datos |
| `src/data/*-backend.js` | Dónde se guarda: navegador, disco o memoria (pruebas) |
| `crates/nebula-storage/` | Almacén de archivos en Rust, pensado para compartirse con las demás apps |
| `src-tauri/` | Las apps de escritorio y móvil |
| `scripts/android/` | Lo que Notes añade al proyecto de Android que genera Tauri |

El modelo de datos solo habla con la interfaz descrita en `src/data/backend.js`. Una futura nube de Nebula
sería otra implementación de ella.

Las notas del escritorio en Windows están en `%APPDATA%\com.nebulasyst.office.notes\notes`.

## Code signing policy

Consulta [CODE_SIGNING.md](CODE_SIGNING.md) y la [política de privacidad](PRIVACY.md). Los instaladores
actuales no están firmados.

## Licencia y procedencia

[GNU AGPL v3](LICENSE). Es una versión modificada de Notes, de
[The Everything Project](https://github.com/HeyPuter/everything) (Puter Technologies Inc.). Los detalles
están en [NOTICE.md](NOTICE.md).
